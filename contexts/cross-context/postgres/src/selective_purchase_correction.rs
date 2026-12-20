use std::collections::{BTreeMap, BTreeSet};

use bookkeeping_application::{
    purchase_search_query::MemberAllocationProjection, ui_changes::purchase_updated,
};
use bookkeeping_domain::{MAX_YEN, purchase_payer::PurchasePayer, review::ReviewStatus};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, delete,
    dsl::sql,
    insert_into,
    sql_types::{Bool, Jsonb, Uuid as SqlUuid},
    update,
};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TOKYO_OFFSET, TransactionError, insert_ui_change, with_transaction,
};
use household_postgres::member_allocation::{MemberAllocation, MemberAllocationWeight};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    purchase_command_result::{
        PurchaseCommandResult, PurchaseCommandResultError, load_purchase_command_results_on,
    },
    purchase_correction_approvals::{CorrectionBlock, eligible},
    schema::public::{categories, purchase_item_member_allocations, purchase_items, purchases},
};

#[derive(Debug)]
pub enum Error {
    NotFound,
    Conflict,
    Invalid,
    CancellationUnavailable,
    Blocked(CorrectionBlock),
    Persistence,
}

pub(crate) type TxError = TransactionError<Error>;

fn reject(error: Error) -> TxError {
    TransactionError::Workflow(error)
}

fn public_error(error: TxError) -> Error {
    match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error)
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error) =>
        {
            Error::Conflict
        }
        _ => Error::Persistence,
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorrectionPatch {
    #[serde(skip)]
    metadata_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    merchant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cancel: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    occurred_on: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    occurred_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payer: Option<PayerPatch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    items: Vec<ItemPatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    all_member_allocations: Option<Vec<Weight>>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
enum PayerPatch {
    Shared,
    Member {
        #[serde(rename = "memberId")]
        member_id: Uuid,
    },
}

impl From<PayerPatch> for PurchasePayer {
    fn from(payer: PayerPatch) -> Self {
        match payer {
            PayerPatch::Shared => Self::Shared,
            PayerPatch::Member { member_id } => Self::Member(member_id),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ItemPatch {
    id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(
        default,
        deserialize_with = "explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    category_id: Option<Option<Uuid>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    amount_yen: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    member_allocations: Option<Vec<Weight>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemMetadataPatch {
    items: Vec<ItemMetadataEdit>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ItemMetadataEdit {
    id: Uuid,
    #[serde(
        default,
        deserialize_with = "present_name",
        skip_serializing_if = "Option::is_none"
    )]
    name: Option<String>,
    #[serde(
        default,
        deserialize_with = "explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    category_id: Option<Option<Uuid>>,
}

fn present_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

impl ItemMetadataPatch {
    pub fn item_ids(&self) -> Vec<Uuid> {
        self.items.iter().map(|item| item.id).collect()
    }
    pub fn category_ids(&self) -> Vec<Uuid> {
        self.items
            .iter()
            .filter_map(|item| item.category_id.flatten())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

impl From<ItemMetadataPatch> for CorrectionPatch {
    fn from(patch: ItemMetadataPatch) -> Self {
        Self {
            metadata_only: true,
            merchant: None,
            cancel: None,
            occurred_on: None,
            occurred_at: None,
            payer: None,
            all_member_allocations: None,
            items: patch
                .items
                .into_iter()
                .map(|item| ItemPatch {
                    id: item.id,
                    name: item.name,
                    category_id: item.category_id,
                    amount_yen: None,
                    member_allocations: None,
                })
                .collect(),
        }
    }
}

fn explicit_null<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::<Uuid>::deserialize(deserializer).map(Some)
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Weight {
    member_id: Uuid,
    weight: i32,
}

impl From<Weight> for MemberAllocationWeight {
    fn from(value: Weight) -> Self {
        Self {
            member_id: value.member_id,
            weight: value.weight,
        }
    }
}

impl CorrectionPatch {
    pub(crate) fn preserves_recorded_adjustments(&self, previous: DateTime<Utc>) -> bool {
        if self.metadata_only {
            return true;
        }
        let day = previous.with_timezone(&TOKYO_OFFSET).date_naive();
        let same_day = match (self.occurred_on, self.occurred_at) {
            (Some(date), None) => date == day,
            (None, Some(time)) => pg_timestamp(time)
                .is_some_and(|time| time.with_timezone(&TOKYO_OFFSET).date_naive() == day),
            _ => false,
        };
        same_day
            && self.merchant.is_none()
            && self.cancel.is_none()
            && self.payer.is_none()
            && self.items.is_empty()
            && self.all_member_allocations.is_none()
    }

    pub fn member_ids(&self) -> Vec<Uuid> {
        self.all_member_allocations
            .iter()
            .flatten()
            .chain(
                self.items
                    .iter()
                    .flat_map(|item| item.member_allocations.iter().flatten()),
            )
            .map(|weight| weight.member_id)
            .chain(match self.payer {
                Some(PayerPatch::Member { member_id }) => Some(member_id),
                _ => None,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn category_ids(&self) -> Vec<Uuid> {
        self.items
            .iter()
            .filter_map(|item| item.category_id.flatten())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn item_ids(&self) -> Vec<Uuid> {
        self.items.iter().map(|item| item.id).collect()
    }
}

#[derive(Clone)]
struct ItemPlan {
    id: Uuid,
    name: String,
    category: Option<Uuid>,
    amount: i64,
    revision: i64,
    fields: Value,
    shares: Option<Vec<MemberAllocationProjection>>,
}

pub(crate) struct PatchPlan {
    household: Uuid,
    purchase: Uuid,
    revision: i64,
    fields: Value,
    merchant: String,
    precision: String,
    cancelled: bool,
    pub(crate) occurred_at: DateTime<Utc>,
    pub(crate) total: i64,
    payer: Option<PurchasePayer>,
    items: Vec<ItemPlan>,
    pub(crate) display: Value,
}

fn normalize_error(error: PurchaseCommandResultError) -> TxError {
    match error {
        PurchaseCommandResultError::Database(error) => TransactionError::Database(error),
        PurchaseCommandResultError::PurchaseNotFound => reject(Error::NotFound),
        _ => reject(Error::Persistence),
    }
}

async fn current(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
) -> Result<PurchaseCommandResult, TxError> {
    load_purchase_command_results_on(conn, &[household], &[purchase])
        .await
        .map_err(normalize_error)?
        .into_iter()
        .next()
        .ok_or_else(|| reject(Error::NotFound))
}

async fn authorize_purchase(
    conn: &mut AsyncPgConnection,
    actor: Uuid,
    purchase: Uuid,
) -> Result<Uuid, TxError> {
    let not_found = || reject(Error::NotFound);
    let household = purchases::table
        .find(purchase)
        .select(purchases::household_id)
        .first::<Uuid>(conn)
        .await
        .optional()?
        .ok_or_else(not_found)?;
    if !household_postgres::household_access::lock_household_for_share(conn, household).await? {
        return Err(not_found());
    }
    let (role, _) =
        household_postgres::household_access::active_membership_for_share(conn, household, actor)
            .await?
            .ok_or_else(not_found)?;
    authorize(Some(&role), Operation::FinancialData).map_err(|_| not_found())?;
    // 会計の版と品目を別クエリで読むため、編集の間に異なる版を組み合わせない。
    purchases::table
        .find(purchase)
        .filter(purchases::household_id.eq(household))
        .for_share()
        .select(purchases::id)
        .first::<Uuid>(conn)
        .await
        .optional()?
        .ok_or_else(not_found)?;
    Ok(household)
}

pub struct EditablePurchase {
    pub record: PurchaseCommandResult,
    pub time_only: bool,
}

pub async fn editable_purchase(
    pool: &PgPool,
    actor: Uuid,
    purchase: Uuid,
) -> Result<Option<EditablePurchase>, Error> {
    with_transaction(pool, move |conn| {
        Box::pin(async move {
            let household = authorize_purchase(conn, actor, purchase).await?;
            let record = current(conn, household, purchase).await?;
            let eligibility = eligible(conn, household, purchase).await?;
            Ok((record.status == "POSTED"
                && record.review_status == ReviewStatus::Confirmed
                && eligibility.block_for_selective(true).is_none())
            .then_some(EditablePurchase {
                time_only: eligibility.block().is_some(),
                record,
            }))
        })
    })
    .await
    .map_err(public_error)
}

pub async fn inspect(
    pool: &PgPool,
    actor: Uuid,
    purchase: Uuid,
    revision: i64,
    patch: CorrectionPatch,
) -> Result<(Uuid, Value), Error> {
    with_transaction(pool, move |conn| {
        Box::pin(async move {
            let household = authorize_purchase(conn, actor, purchase).await?;
            let occurred_at = purchases::table
                .find(purchase)
                .select(purchases::occurred_at)
                .first::<DateTime<Utc>>(conn)
                .await?;
            if let Some(reason) = eligible(conn, household, purchase)
                .await?
                .block_for_selective(patch.preserves_recorded_adjustments(occurred_at))
            {
                return Err(reject(if patch.cancel == Some(true) {
                    Error::CancellationUnavailable
                } else {
                    Error::Blocked(reason)
                }));
            }
            let planned = plan(conn, household, purchase, revision, &patch, Utc::now()).await?;
            Ok((household, planned.display))
        })
    })
    .await
    .map_err(public_error)
}

fn pg_timestamp(time: DateTime<Utc>) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_micros(time.timestamp_micros())
}

fn clean_text(value: &str, maximum: usize, allow_empty: bool) -> bool {
    value.trim() == value
        && (allow_empty || !value.is_empty())
        && value.chars().count() <= maximum
        && !value.chars().any(char::is_control)
}

fn payer_view(payer: PurchasePayer) -> Value {
    match payer {
        PurchasePayer::Member(member_id) => json!({"kind":"MEMBER","memberId": member_id}),
        PurchasePayer::Shared => json!({"kind":"SHARED"}),
        PurchasePayer::Unknown => json!({"kind":"UNKNOWN"}),
    }
}

pub(crate) async fn plan(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
    revision: i64,
    patch: &CorrectionPatch,
    now: DateTime<Utc>,
) -> Result<PatchPlan, TxError> {
    let invalid = || reject(Error::Invalid);
    let current = current(conn, household, purchase).await?;
    // 会計読取は締めた月の計上済み会計をCLOSEDと返すため、締め済みかどうかは後続の期間検証で判定する。
    if revision < 1
        || current.revision != revision
        || !matches!(current.status.as_str(), "POSTED" | "CLOSED")
        || current.review_status != ReviewStatus::Confirmed
    {
        return Err(reject(Error::Conflict));
    }
    if let Some(cancel) = patch.cancel {
        if !cancel
            || patch.merchant.is_some()
            || patch.occurred_on.is_some()
            || patch.occurred_at.is_some()
            || patch.payer.is_some()
            || !patch.items.is_empty()
            || patch.all_member_allocations.is_some()
        {
            return Err(invalid());
        }
        let month = current
            .occurred_at
            .with_timezone(&TOKYO_OFFSET)
            .date_naive()
            .with_day(1)
            .ok_or_else(invalid)?;
        if bookkeeping_postgres::period_lock::is_period_frozen(conn, household, month).await? {
            return Err(reject(Error::CancellationUnavailable));
        }
        let destination = diesel::select(
            sql::<Bool>("EXISTS (SELECT 1 FROM purchase_merges WHERE household_id = ")
                .bind::<SqlUuid, _>(household)
                .sql(" AND destination_id = ")
                .bind::<SqlUuid, _>(purchase)
                .sql(")"),
        )
        .get_result::<bool>(conn)
        .await?;
        if destination {
            return Err(reject(Error::CancellationUnavailable));
        }
        let next = revision.checked_add(1).ok_or_else(invalid)?;
        return Ok(PatchPlan {
            household,
            purchase,
            revision,
            fields: json!({"reviewStatus":next}),
            cancelled: true,
            merchant: current.merchant.clone(),
            precision: current.date_precision.clone(),
            occurred_at: current.occurred_at,
            total: 0,
            payer: None,
            items: Vec::new(),
            display: json!({
                "cancelled":true, "merchant":current.merchant,
                "occurredAt":current.occurred_at, "datePrecision":current.date_precision
            }),
        });
    }
    let original_payer = current.payer.ok_or_else(invalid)?;
    let payer = patch
        .payer
        .map(PurchasePayer::from)
        .unwrap_or(original_payer);
    if payer == PurchasePayer::Unknown
        || patch.items.len() > 100
        || patch.items.len() > current.items.len()
        || patch
            .merchant
            .as_ref()
            .is_some_and(|merchant| !clean_text(merchant, 240, true))
        || patch.items.iter().any(|item| {
            item.id.is_nil()
                || item
                    .name
                    .as_ref()
                    .is_some_and(|name| !clean_text(name, 240, false))
                || item
                    .amount_yen
                    .is_some_and(|amount| !(-MAX_YEN..=MAX_YEN).contains(&amount))
                || (patch.all_member_allocations.is_some() && item.member_allocations.is_some())
        })
    {
        return Err(invalid());
    }
    let mut updates = patch
        .items
        .iter()
        .map(|item| (item.id, item))
        .collect::<BTreeMap<_, _>>();
    if updates.len() != patch.items.len() {
        return Err(invalid());
    }
    let (occurred_at, precision) = match (patch.occurred_on, patch.occurred_at) {
        (None, None) => (current.occurred_at, current.date_precision.clone()),
        (Some(day), None) => (
            TOKYO_OFFSET
                .from_local_datetime(&day.and_hms_opt(0, 0, 0).ok_or_else(invalid)?)
                .single()
                .ok_or_else(invalid)?
                .to_utc(),
            "DATE_ONLY".into(),
        ),
        (None, Some(time)) => (time, "DATE_TIME".into()),
        _ => return Err(invalid()),
    };
    let occurred_at = pg_timestamp(occurred_at).ok_or_else(invalid)?;
    if occurred_at >= now || current.occurred_at >= now {
        return Err(reject(Error::Blocked(CorrectionBlock::FutureTime)));
    }
    for date in [current.occurred_at, occurred_at] {
        let month = date
            .with_timezone(&TOKYO_OFFSET)
            .date_naive()
            .with_day(1)
            .ok_or_else(invalid)?;
        if bookkeeping_postgres::period_lock::is_period_frozen(conn, household, month).await? {
            return Err(reject(Error::Blocked(CorrectionBlock::ClosedPeriod)));
        }
    }
    if patch.metadata_only {
        validate_item_metadata(conn, household, purchase, patch).await?;
    }
    let categories = patch.category_ids();
    let found = categories::table
        .filter(categories::household_id.eq(household))
        .filter(categories::id.eq_any(&categories))
        .count()
        .get_result::<i64>(conn)
        .await?;
    if usize::try_from(found).ok() != Some(categories.len()) {
        return Err(invalid());
    }
    let mut required_members = patch.member_ids().into_iter().collect::<BTreeSet<_>>();
    for item in &current.items {
        if let Some(update) = updates.get(&item.id)
            && update
                .amount_yen
                .is_some_and(|amount| amount != item.amount_yen)
            && update.member_allocations.is_none()
            && patch.all_member_allocations.is_none()
        {
            required_members.extend(item.member_allocations.iter().map(|share| share.member_id));
        }
    }
    let allowed = household_postgres::household_access::member_ids_for_household(
        conn,
        household,
        &required_members.iter().copied().collect::<Vec<_>>(),
        true,
        false,
    )
    .await?
    .into_iter()
    .collect::<BTreeSet<_>>();
    if allowed != required_members {
        return Err(invalid());
    }
    let all = patch
        .all_member_allocations
        .as_ref()
        .map(|weights| make_allocation(weights, &allowed))
        .transpose()?;
    let mut total = 0_i64;
    let mut items = Vec::new();
    let mut display = Vec::new();
    for item in &current.items {
        let edit = updates.remove(&item.id);
        let name = edit
            .and_then(|value| value.name.clone())
            .unwrap_or_else(|| item.name.clone());
        let category = edit
            .and_then(|value| value.category_id)
            .unwrap_or(item.category_id);
        let amount = edit
            .and_then(|value| value.amount_yen)
            .unwrap_or(item.amount_yen);
        total = total.checked_add(amount).ok_or_else(invalid)?;
        let own = edit
            .and_then(|value| value.member_allocations.as_ref())
            .map(|weights| make_allocation(weights, &allowed))
            .transpose()?;
        let allocation = match (own.or_else(|| all.clone()), amount != item.amount_yen) {
            (Some(allocation), _) => Some(allocation),
            (None, true) => {
                // 金額だけを変える場合は登録時の比率を使い、現在の既定値で負担を再計算しない。
                if item
                    .member_allocations
                    .iter()
                    .map(|share| share.amount_yen)
                    .sum::<i64>()
                    != item.amount_yen
                {
                    return Err(invalid());
                }
                Some(
                    MemberAllocation::new(
                        &item
                            .member_allocations
                            .iter()
                            .map(|share| MemberAllocationWeight {
                                member_id: share.member_id,
                                weight: share.weight,
                            })
                            .collect::<Vec<_>>(),
                        &allowed,
                    )
                    .map_err(|_| invalid())?,
                )
            }
            (None, false) => None,
        };
        let shares = allocation
            .map(|allocation| {
                let mut shares = allocation
                    .split_yen(amount)
                    .map(|(weight, amount_yen)| MemberAllocationProjection {
                        member_id: weight.member_id,
                        weight: weight.weight,
                        amount_yen,
                    })
                    .collect::<Vec<_>>();
                shares.sort_unstable_by_key(|share| share.member_id);
                shares
            })
            .filter(|next| {
                let mut original = item.member_allocations.clone();
                original.sort_unstable_by_key(|share| share.member_id);
                &original != next
            });
        let visible = shares.as_ref().unwrap_or(&item.member_allocations);
        display.push(json!({"id":item.id,"value":{
            "name":name,"categoryId":category,"amountYen":amount,
            "memberAllocations":visible.iter().map(|share|json!({
                "memberId":share.member_id,"weight":share.weight,"amountYen":share.amount_yen
            })).collect::<Vec<_>>()
        }}));
        if name != item.name
            || category != item.category_id
            || amount != item.amount_yen
            || shares.is_some()
        {
            let next = item.revision.checked_add(1).ok_or_else(invalid)?;
            let mut fields = serde_json::Map::new();
            for (key, changed) in [
                ("name", name != item.name),
                ("categoryId", category != item.category_id),
                ("amountYen", amount != item.amount_yen),
                ("allocations", shares.is_some()),
            ] {
                if changed {
                    fields.insert(key.into(), json!(next));
                }
            }
            items.push(ItemPlan {
                id: item.id,
                name,
                category,
                amount,
                revision: item.revision,
                fields: Value::Object(fields),
                shares,
            });
        }
    }
    if !updates.is_empty() || !(-MAX_YEN..=MAX_YEN).contains(&total) {
        return Err(invalid());
    }
    let merchant = patch.merchant.clone().unwrap_or(current.merchant.clone());
    let updated_payer = (payer != original_payer).then_some(payer);
    if items.is_empty()
        && merchant == current.merchant
        && occurred_at == current.occurred_at
        && precision == current.date_precision
        && updated_payer.is_none()
    {
        return Err(invalid());
    }
    let next = revision.checked_add(1).ok_or_else(invalid)?;
    let mut fields = serde_json::Map::new();
    for (key, changed) in [
        ("merchant", merchant != current.merchant),
        (
            "occurredAt",
            occurred_at != current.occurred_at || precision != current.date_precision,
        ),
        ("payer", updated_payer.is_some()),
        ("items", !items.is_empty()),
    ] {
        if changed {
            fields.insert(key.into(), json!(next));
        }
    }
    Ok(PatchPlan {
        household,
        purchase,
        revision,
        fields: Value::Object(fields),
        precision: precision.clone(),
        cancelled: false,
        occurred_at,
        total,
        merchant: merchant.clone(),
        payer: updated_payer,
        items,
        display: json!({
            "merchant":merchant,"occurredAt":occurred_at,"datePrecision":precision,
            "recording":{"payer":payer_view(payer)},"items":display,
        }),
    })
}

async fn validate_item_metadata(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
    patch: &CorrectionPatch,
) -> Result<(), TxError> {
    if patch.items.is_empty()
        || patch
            .items
            .iter()
            .any(|item| item.name.is_none() && item.category_id.is_none())
    {
        return Err(reject(Error::Invalid));
    }
    use crate::schema::public::recorded_purchase_adjustments as a;
    let has_category = patch.items.iter().any(|item| item.category_id.is_some());
    // 会計全体の調整額は有効な品目からカテゴリを推定するため、カテゴリを変更すると調整額の分類まで変わり得る。
    if has_category
        && diesel::select(diesel::dsl::exists(
            a::table
                .filter(a::household_id.eq(household))
                .filter(a::purchase_id.eq(purchase))
                .filter(a::cancelled_item_id.is_null()),
        ))
        .get_result::<bool>(conn)
        .await?
    {
        return Err(reject(Error::Blocked(
            CorrectionBlock::ItemMetadataCategoryUnavailable,
        )));
    }
    let ids = patch.item_ids();
    let active = purchase_items::table
        .filter(purchase_items::household_id.eq(household))
        .filter(purchase_items::purchase_id.eq(purchase))
        .filter(purchase_items::id.eq_any(&ids))
        .filter(sql::<Bool>(
            "EXISTS (SELECT 1 FROM active_purchase_items a WHERE a.id = purchase_items.id)",
        ))
        .count()
        .get_result::<i64>(conn)
        .await?;
    if usize::try_from(active).ok() != Some(ids.len()) {
        return Err(reject(Error::Blocked(
            CorrectionBlock::ItemMetadataCancelled,
        )));
    }
    Ok(())
}

fn make_allocation(
    weights: &[Weight],
    allowed: &BTreeSet<Uuid>,
) -> Result<MemberAllocation, TxError> {
    if !(1..=100).contains(&weights.len()) {
        return Err(reject(Error::Invalid));
    }
    MemberAllocation::new(
        &weights
            .iter()
            .copied()
            .map(MemberAllocationWeight::from)
            .collect::<Vec<_>>(),
        allowed,
    )
    .map_err(|_| reject(Error::Invalid))
}

pub(crate) async fn apply(
    conn: &mut AsyncPgConnection,
    plan: PatchPlan,
    actor: Uuid,
    now: DateTime<Utc>,
) -> Result<(), TxError> {
    let revision = plan
        .revision
        .checked_add(1)
        .ok_or_else(|| reject(Error::Conflict))?;
    if plan.cancelled {
        let changed = update(
            purchases::table
                .find(plan.purchase)
                .filter(purchases::household_id.eq(plan.household))
                .filter(purchases::revision.eq(plan.revision))
                .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str())),
        )
        .set((
            purchases::review_status.eq(ReviewStatus::Deleted.as_str()),
            purchases::confirmed_by_member_id.eq(None::<Uuid>),
            purchases::confirmed_at.eq(None::<DateTime<Utc>>),
            purchases::revision.eq(revision),
            purchases::updated_at.eq(now),
            purchases::field_revisions
                .eq(sql::<Jsonb>("field_revisions || ").bind::<Jsonb, _>(&plan.fields)),
        ))
        .execute(conn)
        .await?;
        if changed != 1 {
            return Err(reject(Error::Conflict));
        }
        insert_ui_change(
            conn,
            plan.household,
            plan.purchase,
            revision,
            actor,
            now,
            purchase_updated(["reviewStatus", "corrections"]).with_payload(json!({
                "before":{"reviewStatus":"confirmed"},
                "after":{"reviewStatus":"deleted"},
                "cancellation":true
            })),
        )
        .await?;
        return Ok(());
    }
    let changed = update(
        purchases::table
            .find(plan.purchase)
            .filter(purchases::household_id.eq(plan.household))
            .filter(purchases::revision.eq(plan.revision)),
    )
    .set((
        purchases::merchant.eq(&plan.merchant),
        purchases::occurred_at.eq(plan.occurred_at),
        purchases::date_precision.eq(&plan.precision),
        purchases::revision.eq(revision),
        purchases::updated_at.eq(now),
        purchases::field_revisions
            .eq(sql::<Jsonb>("field_revisions || ").bind::<Jsonb, _>(&plan.fields)),
    ))
    .execute(conn)
    .await?;
    if changed != 1 {
        return Err(reject(Error::Conflict));
    }
    if let Some(payer) = plan.payer {
        bookkeeping_postgres::purchase_payer::update_purchase_payer(
            conn,
            plan.household,
            plan.purchase,
            payer,
        )
        .await?;
    }
    for item in plan.items {
        let updated = update(
            purchase_items::table
                .find(item.id)
                .filter(purchase_items::household_id.eq(plan.household))
                .filter(purchase_items::purchase_id.eq(plan.purchase))
                .filter(purchase_items::revision.eq(item.revision)),
        )
        .set((
            purchase_items::name.eq(&item.name),
            purchase_items::category_id.eq(item.category),
            purchase_items::amount_yen.eq(item.amount),
            purchase_items::revision.eq(purchase_items::revision + 1_i64),
            purchase_items::updated_at.eq(now),
            purchase_items::field_revisions
                .eq(sql::<Jsonb>("field_revisions || ").bind::<Jsonb, _>(&item.fields)),
        ))
        .execute(conn)
        .await?;
        if updated != 1 {
            return Err(reject(Error::Conflict));
        }
        if let Some(shares) = item.shares {
            use purchase_item_member_allocations as a;
            delete(
                a::table
                    .filter(a::household_id.eq(plan.household))
                    .filter(a::purchase_id.eq(plan.purchase))
                    .filter(a::item_id.eq(item.id)),
            )
            .execute(conn)
            .await?;
            insert_into(a::table)
                .values(
                    shares
                        .iter()
                        .map(|share| {
                            (
                                a::household_id.eq(plan.household),
                                a::purchase_id.eq(plan.purchase),
                                a::item_id.eq(item.id),
                                a::member_id.eq(share.member_id),
                                a::weight.eq(share.weight),
                                a::amount_yen.eq(share.amount_yen),
                            )
                        })
                        .collect::<Vec<_>>(),
                )
                .execute(conn)
                .await?;
        }
    }
    insert_ui_change(
        conn,
        plan.household,
        plan.purchase,
        revision,
        actor,
        now,
        purchase_updated(["occurredAt", "merchant", "payer", "items", "corrections"]),
    )
    .await?;
    Ok(())
}
