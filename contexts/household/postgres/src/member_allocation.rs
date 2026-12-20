use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use diesel::{
    ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl, QueryableByName,
    dsl::now,
    result::Error as DieselError,
    sql_query,
    sql_types::{BigInt, Date as SqlDate, Nullable, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use household_domain::member_allocation::allocation_date;
pub use household_domain::member_allocation::{
    MemberAllocation, MemberAllocationIssue, MemberAllocationWeight, PurchaseItemAllocationRequest,
};
use uuid::Uuid;

use crate::{AsyncPgConnection, PgPool, schema::public};

#[derive(Debug)]
pub enum MemberAllocationError {
    Invalid(MemberAllocationIssue),
    NotFound,
    Conflict,
    Started,
    Unchanged,
    Database(DieselError),
    Pool(String),
}

impl From<MemberAllocationIssue> for MemberAllocationError {
    fn from(error: MemberAllocationIssue) -> Self {
        Self::Invalid(error)
    }
}

impl From<DieselError> for MemberAllocationError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

async fn active_members(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
) -> Result<BTreeSet<Uuid>, DieselError> {
    use public::household_members as members;
    let ids = members::table
        .filter(members::household_id.eq(household_id))
        .filter(members::left_at.is_null())
        .select(members::member_id)
        .load::<Uuid>(conn)
        .await?;
    Ok(ids.into_iter().collect())
}

#[derive(Default)]
pub struct SavedPurchaseAllocations {
    purchase: Option<MemberAllocation>,
    items: BTreeMap<Uuid, MemberAllocation>,
}

fn saved_allocation(
    entries: Vec<MemberAllocationWeight>,
) -> Result<Option<MemberAllocation>, MemberAllocationError> {
    if entries.is_empty() {
        return Ok(None);
    }
    // 対象会計の外部キーで保証された履歴には、在籍を終了したメンバーも含まれる。
    let members = entries.iter().map(|entry| entry.member_id).collect();
    Ok(Some(MemberAllocation::new(&entries, &members)?))
}

pub async fn load_saved_purchase_allocations(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    preserve_purchase: bool,
    preserved_items: &[Uuid],
) -> Result<SavedPurchaseAllocations, MemberAllocationError> {
    use public::{
        purchase_item_member_allocations as item_rows,
        purchase_member_allocation_weights as weights,
    };

    let mut saved = SavedPurchaseAllocations::default();
    if preserve_purchase {
        let entries = weights::table
            .filter(weights::household_id.eq(household_id))
            .filter(weights::purchase_id.eq(purchase_id))
            .select((weights::member_id, weights::weight))
            .load::<(Uuid, i32)>(conn)
            .await?;
        saved.purchase = saved_allocation(
            entries
                .into_iter()
                .map(|(member_id, weight)| MemberAllocationWeight { member_id, weight })
                .collect(),
        )?;
    }
    if !preserved_items.is_empty() {
        let entries = item_rows::table
            .filter(item_rows::household_id.eq(household_id))
            .filter(item_rows::purchase_id.eq(purchase_id))
            .filter(item_rows::item_id.eq_any(preserved_items))
            .select((item_rows::item_id, item_rows::member_id, item_rows::weight))
            .load::<(Uuid, Uuid, i32)>(conn)
            .await?;
        let mut grouped = BTreeMap::<Uuid, Vec<MemberAllocationWeight>>::new();
        for (item_id, member_id, weight) in entries {
            grouped
                .entry(item_id)
                .or_default()
                .push(MemberAllocationWeight { member_id, weight });
        }
        for (item_id, entries) in grouped {
            if let Some(allocation) = saved_allocation(entries)? {
                saved.items.insert(item_id, allocation);
            }
        }
    }
    Ok(saved)
}

pub async fn persist_purchase_member_allocations(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    occurred_at: DateTime<Utc>,
    purchase_allocations: &[MemberAllocationWeight],
    items: &[PurchaseItemAllocationRequest],
) -> Result<(), MemberAllocationError> {
    persist_replacement_member_allocations(
        conn,
        household_id,
        purchase_id,
        occurred_at,
        purchase_allocations,
        items,
        SavedPurchaseAllocations::default(),
    )
    .await
}

pub async fn persist_replacement_member_allocations(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    occurred_at: DateTime<Utc>,
    purchase_allocations: &[MemberAllocationWeight],
    items: &[PurchaseItemAllocationRequest],
    saved: SavedPurchaseAllocations,
) -> Result<(), MemberAllocationError> {
    use public::{
        purchase_item_member_allocations as item_rows,
        purchase_member_allocation_weights as weights,
    };
    let members = active_members(conn, household_id).await?;
    let purchase = if let Some(saved) = saved.purchase {
        saved
    } else if purchase_allocations.is_empty() {
        resolve_default(conn, household_id, allocation_date(occurred_at), &members).await?
    } else {
        MemberAllocation::new(purchase_allocations, &members)?
    };

    let fallback_includes_former_members = purchase
        .weights()
        .any(|weight| !members.contains(&weight.member_id));
    let mut item_values = Vec::new();
    for item in items {
        let override_allocation = (!item.allocations.is_empty())
            .then(|| MemberAllocation::new(&item.allocations, &members))
            .transpose()?;
        let item_allocation = override_allocation
            .as_ref()
            .or_else(|| saved.items.get(&item.item_id));
        if item_allocation.is_none() && fallback_includes_former_members {
            return Err(MemberAllocationIssue::FormerMemberFallback.into());
        }
        item_values.extend(
            item_allocation
                .unwrap_or(&purchase)
                .split_yen(item.amount_yen)
                .map(|(weight, amount)| {
                    (
                        item_rows::household_id.eq(household_id),
                        item_rows::purchase_id.eq(purchase_id),
                        item_rows::item_id.eq(item.item_id),
                        item_rows::member_id.eq(weight.member_id),
                        item_rows::weight.eq(weight.weight),
                        item_rows::amount_yen.eq(amount),
                    )
                }),
        );
    }

    let purchase_values = purchase
        .weights()
        .map(|weight| {
            (
                weights::household_id.eq(household_id),
                weights::purchase_id.eq(purchase_id),
                weights::member_id.eq(weight.member_id),
                weights::weight.eq(weight.weight),
            )
        })
        .collect::<Vec<_>>();
    diesel::insert_into(weights::table)
        .values(purchase_values)
        .execute(conn)
        .await?;
    if !item_values.is_empty() {
        diesel::insert_into(item_rows::table)
            .values(item_values)
            .execute(conn)
            .await?;
    }
    Ok(())
}

pub async fn get_member_allocation_defaults(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
    as_of: NaiveDate,
) -> Result<Vec<MemberAllocationWeight>, MemberAllocationError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|e| MemberAllocationError::Pool(e.to_string()))?;
    conn.transaction::<_, MemberAllocationError, _>(async move |conn| {
        if !crate::household_access::lock_household_for_share(conn, household_id).await? {
            return Err(MemberAllocationError::NotFound);
        }
        let members = active_members(conn, household_id).await?;
        if !members.contains(&actor_id) {
            return Err(MemberAllocationError::NotFound);
        }
        Ok(resolve_default(conn, household_id, as_of, &members)
            .await?
            .weights()
            .collect())
    })
    .await
}

pub async fn set_member_allocation_defaults(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
    effective_from: NaiveDate,
    weights: &[MemberAllocationWeight],
) -> Result<(), MemberAllocationError> {
    modify_schedule(
        pool,
        actor_id,
        household_id,
        ScheduleChange::CompatibleSet {
            date: effective_from,
            weights,
        },
    )
    .await
}

#[derive(QueryableByName)]
pub struct ScheduledRevision {
    #[diesel(sql_type = SqlDate)]
    pub effective_from: NaiveDate,
    #[diesel(sql_type = BigInt)]
    pub version: i64,
}

pub async fn scheduled_revisions(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<Vec<ScheduledRevision>, MemberAllocationError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|e| MemberAllocationError::Pool(e.to_string()))?;
    conn.transaction::<_, MemberAllocationError, _>(async move |conn| {
        if !crate::household_access::lock_household_for_share(conn, household_id).await?
            || !active_members(conn, household_id)
                .await?
                .contains(&actor_id)
        {
            return Err(MemberAllocationError::NotFound);
        }
        let rows = sql_query(
            "SELECT DISTINCT ON (d.effective_from) d.effective_from, d.version
             FROM household_member_allocation_default_history d
             WHERE d.household_id = $1 AND d.effective_from > $2 AND NOT d.retired
             ORDER BY d.effective_from, d.version DESC",
        )
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlDate, _>(allocation_date(Utc::now()))
        .load::<ScheduledRevision>(conn)
        .await?;
        Ok(rows)
    })
    .await
}

pub enum ScheduleChange<'a> {
    CompatibleSet {
        date: NaiveDate,
        weights: &'a [MemberAllocationWeight],
    },
    Create {
        date: NaiveDate,
        weights: &'a [MemberAllocationWeight],
    },
    Revise {
        original: ScheduledRevision,
        replacement: Option<(NaiveDate, &'a [MemberAllocationWeight])>,
    },
}

pub async fn modify_schedule(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
    change: ScheduleChange<'_>,
) -> Result<(), MemberAllocationError> {
    use public::{
        household_member_allocation_defaults as defaults, household_members as members, households,
    };
    let mut conn = pool
        .get()
        .await
        .map_err(|e| MemberAllocationError::Pool(e.to_string()))?;
    conn.transaction::<_, MemberAllocationError, _>(async move |conn| {
        let revision = households::table
            .filter(households::id.eq(household_id))
            .for_update()
            .select(households::revision)
            .first::<i64>(conn)
            .await
            .optional()?
            .ok_or(MemberAllocationError::NotFound)?;
        let role = members::table
            .filter(members::household_id.eq(household_id))
            .filter(members::member_id.eq(actor_id))
            .filter(members::left_at.is_null())
            .select(members::role)
            .first::<String>(conn)
            .await
            .optional()?;
        authorize(role.as_deref(), Operation::ManageHousehold)
            .map_err(|_| MemberAllocationError::NotFound)?;
        let today = allocation_date(Utc::now());
        let (original, replacement, compatible) = match change {
            ScheduleChange::CompatibleSet { date, weights } => (None, Some((date, weights)), true),
            ScheduleChange::Create { date, weights } => {
                if date < today {
                    return Err(MemberAllocationError::Started);
                }
                (None, Some((date, weights)), false)
            }
            ScheduleChange::Revise {
                original,
                replacement,
            } => {
                if original.effective_from <= today
                    || replacement.is_some_and(|(date, _)| date <= today)
                {
                    return Err(MemberAllocationError::Started);
                }
                let current =
                    latest_revision(conn, household_id, original.effective_from, true).await?;
                if current.map(|row| row.version) != Some(original.version) {
                    return Err(MemberAllocationError::Conflict);
                }
                (Some(original), replacement, false)
            }
        };

        let version = revision
            .checked_add(1)
            .ok_or(MemberAllocationError::Database(
                DieselError::RollbackTransaction,
            ))?;
        if let Some((date, weights)) = replacement {
            let same_date = original
                .as_ref()
                .is_some_and(|row| row.effective_from == date);
            if !compatible
                && !same_date
                && latest_revision(conn, household_id, date, true)
                    .await?
                    .is_some()
            {
                return Err(MemberAllocationError::Conflict);
            }
            let members = active_members(conn, household_id).await?;
            let allocation = MemberAllocation::new(weights, &members)?;
            let unchanged = (original.is_none() || same_date)
                && same_ratio(
                    &allocation,
                    &resolve_default(conn, household_id, date, &members).await?,
                );
            if unchanged {
                return if compatible {
                    Ok(())
                } else {
                    Err(MemberAllocationError::Unchanged)
                };
            }
            let values = allocation
                .weights()
                .map(|weight| {
                    (
                        defaults::household_id.eq(household_id),
                        defaults::effective_from.eq(date),
                        defaults::version.eq(version),
                        defaults::member_id.eq(weight.member_id),
                        defaults::weight.eq(weight.weight),
                    )
                })
                .collect::<Vec<_>>();
            diesel::insert_into(defaults::table)
                .values(values)
                .execute(conn)
                .await?;
        }
        if let Some(original) = original {
            let next_date = replacement.map(|(date, _)| date);
            if next_date != Some(original.effective_from) {
                sql_query(
                    "INSERT INTO household_member_allocation_retirements
                     (household_id, effective_from, retired_through_version, version,
                      actor_id, replacement_effective_from) VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind::<SqlUuid, _>(household_id)
                .bind::<SqlDate, _>(original.effective_from)
                .bind::<BigInt, _>(original.version)
                .bind::<BigInt, _>(version)
                .bind::<SqlUuid, _>(actor_id)
                .bind::<Nullable<SqlDate>, _>(next_date)
                .execute(conn)
                .await?;
            }
        }
        diesel::update(households::table.filter(households::id.eq(household_id)))
            .set((
                households::revision.eq(version),
                households::updated_at.eq(now),
            ))
            .execute(conn)
            .await?;
        Ok(())
    })
    .await
}

fn same_ratio(left: &MemberAllocation, right: &MemberAllocation) -> bool {
    let left_weight: i64 = left.weights().map(|entry| i64::from(entry.weight)).sum();
    let right_weight: i64 = right.weights().map(|entry| i64::from(entry.weight)).sum();
    left.weights().count() == right.weights().count()
        && left.weights().zip(right.weights()).all(|(a, b)| {
            a.member_id == b.member_id
                && i128::from(a.weight) * i128::from(right_weight)
                    == i128::from(b.weight) * i128::from(left_weight)
        })
}

async fn latest_revision(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    as_of: NaiveDate,
    exact: bool,
) -> Result<Option<ScheduledRevision>, DieselError> {
    sql_query(
        "SELECT d.effective_from, d.version
         FROM household_member_allocation_default_history d
         WHERE d.household_id = $1 AND d.effective_from <= $2
           AND (NOT $3 OR d.effective_from = $2) AND NOT d.retired
         ORDER BY d.effective_from DESC, d.version DESC LIMIT 1",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlDate, _>(as_of)
    .bind::<diesel::sql_types::Bool, _>(exact)
    .get_result(conn)
    .await
    .optional()
}

async fn resolve_default(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    as_of: NaiveDate,
    members: &BTreeSet<Uuid>,
) -> Result<MemberAllocation, MemberAllocationError> {
    use public::household_member_allocation_defaults as defaults;
    let latest = latest_revision(conn, household_id, as_of, false).await?;
    let mut entries = match latest {
        Some(ScheduledRevision {
            effective_from: date,
            version,
        }) => defaults::table
            .filter(defaults::household_id.eq(household_id))
            .filter(defaults::effective_from.eq(date))
            .filter(defaults::version.eq(version))
            .filter(defaults::member_id.eq_any(members.iter().copied().collect::<Vec<_>>()))
            .select((defaults::member_id, defaults::weight))
            .load::<(Uuid, i32)>(conn)
            .await?
            .into_iter()
            .map(|(member_id, weight)| MemberAllocationWeight { member_id, weight })
            .collect(),
        None => legacy_weights(conn, household_id, members)
            .await?
            .unwrap_or_default(),
    };
    if entries.is_empty() {
        entries.extend(members.iter().map(|&member_id| MemberAllocationWeight {
            member_id,
            weight: 1,
        }));
    }
    Ok(MemberAllocation::new(&entries, members)?)
}

#[derive(QueryableByName)]
struct LegacyPoolShare {
    #[diesel(sql_type = SqlUuid)]
    pool_id: Uuid,
    #[diesel(sql_type = BigInt)]
    pool_weight: i64,
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    member_weight: i64,
}

async fn legacy_weights(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    members: &BTreeSet<Uuid>,
) -> Result<Option<Vec<MemberAllocationWeight>>, DieselError> {
    let shares = sql_query(
        "SELECT p.id AS pool_id, d.weight AS pool_weight,
                COALESCE(r.owner_member_id, s.member_id) AS member_id,
                CASE WHEN r.owner_member_id IS NULL THEN s.weight ELSE 1 END AS member_weight
         FROM households h JOIN allocation_defaults d
           ON (d.household_id, d.version) = (h.id, h.default_allocation_version)
         JOIN pools p ON (p.household_id, p.id) = (h.id, d.pool_id)
         JOIN pool_funding_rules r ON (r.household_id, r.pool_id, r.version) =
           (h.id, p.id, p.current_funding_version)
         LEFT JOIN pool_funding_shares s ON r.owner_member_id IS NULL
           AND (s.household_id, s.pool_id, s.version) = (r.household_id, r.pool_id, r.version)
         WHERE h.id = $1 AND COALESCE(r.owner_member_id, s.member_id) IS NOT NULL",
    )
    .bind::<SqlUuid, _>(household_id)
    .load::<LegacyPoolShare>(conn)
    .await?;
    Ok(convert_legacy_weights(&shares, members))
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn convert_legacy_weights(
    shares: &[LegacyPoolShare],
    members: &BTreeSet<Uuid>,
) -> Option<Vec<MemberAllocationWeight>> {
    let mut denominators = BTreeMap::<Uuid, i128>::new();
    for share in shares {
        *denominators.entry(share.pool_id).or_default() += i128::from(share.member_weight);
    }
    let denominator = denominators
        .values()
        .copied()
        .try_fold(1_i128, |lcm, value| {
            (lcm / gcd(lcm, value)).checked_mul(value)
        })?;
    let mut weights = BTreeMap::<Uuid, i128>::new();
    for share in shares
        .iter()
        .filter(|share| members.contains(&share.member_id))
    {
        let weight = i128::from(share.pool_weight)
            .checked_mul(i128::from(share.member_weight))?
            .checked_mul(denominator / denominators[&share.pool_id])?;
        let total = weights.entry(share.member_id).or_default();
        *total = total.checked_add(weight)?;
    }
    let factor = weights.values().copied().reduce(gcd)?;
    weights
        .into_iter()
        .map(|(member_id, weight)| {
            Some(MemberAllocationWeight {
                member_id,
                weight: i32::try_from(weight / factor).ok()?,
            })
        })
        .collect()
}

#[derive(Clone)]
pub struct PostgresMemberAllocationDefaults(PgPool);

impl PostgresMemberAllocationDefaults {
    pub const fn new(pool: PgPool) -> Self {
        Self(pool)
    }
}

use household_application::member_allocation::{
    DefaultsFuture, MemberAllocationDefaultRevision, MemberAllocationDefaults,
    MemberAllocationDefaultsFailure,
};
use std::{future::Future, pin::Pin};

impl MemberAllocationDefaults for PostgresMemberAllocationDefaults {
    fn effective_at(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
        date: NaiveDate,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<Vec<MemberAllocationWeight>, MemberAllocationDefaultsFailure>,
                > + Send
                + '_,
        >,
    > {
        Box::pin(async move {
            get_member_allocation_defaults(&self.0, actor_id, household_id, date)
                .await
                .map_err(map_failure)
        })
    }

    fn history(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> DefaultsFuture<'_, Vec<MemberAllocationDefaultRevision>> {
        Box::pin(async move {
            use public::{household_member_allocation_defaults as defaults, members};
            let mut conn = self.0.get().await.map_err(|error| {
                MemberAllocationDefaultsFailure::Infrastructure(error.to_string())
            })?;
            conn.transaction::<_, MemberAllocationError, _>(async |conn| {
                if !crate::household_access::lock_household_for_share(conn, household_id).await?
                    || !active_members(conn, household_id)
                        .await?
                        .contains(&actor_id)
                {
                    return Err(MemberAllocationError::NotFound);
                }
                let rows = defaults::table
                    .inner_join(members::table.on(defaults::member_id.eq(members::id)))
                    .filter(defaults::household_id.eq(household_id))
                    .order((
                        defaults::effective_from.desc(),
                        defaults::version.desc(),
                        defaults::member_id,
                    ))
                    .select((
                        defaults::effective_from,
                        defaults::version,
                        defaults::member_id,
                        defaults::weight,
                        members::display_name,
                    ))
                    .load::<(NaiveDate, i64, Uuid, i32, String)>(conn)
                    .await?;
                let mut result: Vec<MemberAllocationDefaultRevision> = Vec::new();
                for (effective_from, version, member_id, weight, member_name) in rows {
                    if result.last().is_none_or(|recent| recent.version != version) {
                        result.push(MemberAllocationDefaultRevision {
                            effective_from,
                            version,
                            allocations: Vec::new(),
                        });
                    }
                    if let Some(recent) = result.last_mut() {
                        recent
                            .allocations
                            .push((MemberAllocationWeight { member_id, weight }, member_name));
                    }
                }
                Ok(result)
            })
            .await
            .map_err(map_failure)
        })
    }

    fn set(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
        date: NaiveDate,
        weights: Vec<MemberAllocationWeight>,
    ) -> Pin<Box<dyn Future<Output = Result<(), MemberAllocationDefaultsFailure>> + Send + '_>>
    {
        Box::pin(async move {
            set_member_allocation_defaults(&self.0, actor_id, household_id, date, &weights)
                .await
                .map_err(map_failure)
        })
    }
}

fn map_failure(error: MemberAllocationError) -> MemberAllocationDefaultsFailure {
    match error {
        MemberAllocationError::Invalid(_)
        | MemberAllocationError::Conflict
        | MemberAllocationError::Started
        | MemberAllocationError::Unchanged => MemberAllocationDefaultsFailure::Invalid,
        MemberAllocationError::NotFound => MemberAllocationDefaultsFailure::NotFound,
        error => MemberAllocationDefaultsFailure::Infrastructure(format!("{error:?}")),
    }
}
