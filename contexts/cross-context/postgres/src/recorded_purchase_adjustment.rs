use std::collections::BTreeMap;

use bookkeeping_application::{
    simple_purchase::CorrectRecordedPurchase,
    ui_changes::purchase_updated,
    workflow_failure::{WorkflowFailure, WorkflowRejection},
};
use bookkeeping_domain::{MAX_YEN, purchase_payer::PurchasePayer};
use bookkeeping_postgres::{period_lock::is_period_frozen, purchase_payer::load_purchase_payer};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use diesel::{ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl, insert_into, update};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TOKYO_OFFSET, TransactionError, insert_ui_change, with_transaction,
};
use household_postgres::member_allocation::{MemberAllocation, MemberAllocationWeight};
use uuid::Uuid;

use crate::schema::public::{
    idempotency_records as idem, purchase_item_member_allocations as shares, purchase_items,
    purchase_member_allocation_weights as default_weights, purchases,
    recorded_purchase_adjustment_member_deltas as member_deltas,
    recorded_purchase_adjustments as adjustments,
};

pub(crate) type TxError = TransactionError<WorkflowFailure<WorkflowRejection, String>>;
type MoneyByMember = BTreeMap<Uuid, i64>;
type MoneyByPayer = BTreeMap<Option<Uuid>, i64>;

pub async fn correct_recorded_purchase(
    pool: &PgPool,
    command: CorrectRecordedPurchase,
) -> Result<Uuid, WorkflowFailure<WorkflowRejection, String>> {
    with_transaction(pool, move |conn| Box::pin(correct(conn, command)))
        .await
        .map_err(map_transaction_error)
}

pub struct RecordedPurchaseBaseline {
    pub revision: i64,
    pub payer: PurchasePayer,
    pub total_yen: i64,
    pub member_amounts: BTreeMap<Uuid, i64>,
}

pub async fn read_recorded_purchase_baseline(
    pool: &PgPool,
    actor: Uuid,
    purchase: Uuid,
) -> Result<RecordedPurchaseBaseline, WorkflowFailure<WorkflowRejection, String>> {
    with_transaction(pool, move |conn| {
        Box::pin(async move {
            let household = purchases::table
                .find(purchase)
                .select(purchases::household_id)
                .first::<Uuid>(conn)
                .await
                .optional()?
                .ok_or_else(not_found)?;
            if !household_postgres::household_access::lock_household_for_share(conn, household)
                .await?
            {
                return Err(not_found());
            }
            let role =
                household_postgres::household_access::active_member_role(conn, household, actor)
                    .await?;
            authorize(role.as_deref(), Operation::FinancialData).map_err(|_| not_found())?;
            // 訂正と同じ会計行をロックし、会計の版と精算に反映済みの差額を同じ時点で読む。
            let revision = purchases::table
                .find(purchase)
                .filter(purchases::household_id.eq(household))
                .filter(purchases::status.eq("POSTED"))
                .filter(purchases::review_status.eq("confirmed"))
                .for_share()
                .select(purchases::revision)
                .first::<i64>(conn)
                .await
                .optional()?
                .ok_or_else(not_found)?;
            let original = load_purchase_payer(conn, household, purchase)
                .await?
                .ok_or_else(not_found)?;
            let (payer, member_amounts, total_yen) =
                effective_balances(conn, household, purchase, original).await?;
            Ok(RecordedPurchaseBaseline {
                revision,
                payer,
                total_yen,
                member_amounts,
            })
        })
    })
    .await
    .map_err(map_transaction_error)
}

fn map_transaction_error(error: TxError) -> WorkflowFailure<WorkflowRejection, String> {
    match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error) => WorkflowFailure::Infrastructure(error.to_string()),
        TransactionError::Pool(error) => WorkflowFailure::Infrastructure(error.to_string()),
    }
}

async fn correct(
    conn: &mut AsyncPgConnection,
    input: CorrectRecordedPurchase,
) -> Result<Uuid, TxError> {
    const OPERATION: &str = "correct_recorded_purchase";
    let household = input.household_id;
    let purchase = input.purchase_id;
    let actor = input.actor_id;
    let reason = input.reason.trim();
    if input.expected_revision < 1
        || !(-MAX_YEN..=MAX_YEN).contains(&input.replacement_total_yen)
        || !(1..=500).contains(&reason.chars().count())
        || !(1..=200).contains(&input.idempotency_key.len())
        || input.idempotency_key.trim() != input.idempotency_key
        || input.idempotency_key.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    if !household_postgres::household_access::lock_household_for_share(conn, household).await? {
        return Err(not_found());
    }
    let role =
        household_postgres::household_access::active_member_role(conn, household, actor).await?;
    authorize(role.as_deref(), Operation::FinancialData).map_err(|_| not_found())?;

    let operation_id = Uuid::now_v7();
    let purchase_record = purchases::table
        .find(purchase)
        .filter(purchases::household_id.eq(household))
        .for_update()
        .select((
            purchases::revision,
            purchases::status,
            purchases::review_status,
            purchases::occurred_at,
        ))
        .first::<(i64, String, String, DateTime<Utc>)>(conn)
        .await
        .optional()?
        .ok_or_else(not_found)?;
    let initial_payer = load_purchase_payer(conn, household, purchase)
        .await?
        .ok_or_else(not_found)?;
    let inserted = insert_into(idem::table)
        .values((
            idem::household_id.eq(household),
            idem::operation.eq(OPERATION),
            idem::key.eq(&input.idempotency_key),
            idem::request_fingerprint.eq(input.request_fingerprint.as_slice()),
            idem::resource_kind.eq("recorded_purchase_adjustment"),
            idem::resource_id.eq(operation_id),
        ))
        .on_conflict_do_nothing()
        .execute(conn)
        .await?;
    if inserted == 0 {
        let (fingerprint, prior_operation) = idem::table
            .find((household, OPERATION, &input.idempotency_key))
            .select((idem::request_fingerprint, idem::resource_id))
            .first::<(Vec<u8>, Uuid)>(conn)
            .await?;
        if fingerprint.as_slice() != input.request_fingerprint {
            return Err(conflict());
        }
        return Ok(prior_operation);
    }

    let now = Utc::now();
    let period = adjustment_period(now)?;
    if purchase_record.0 != input.expected_revision
        || purchase_record.1 != "POSTED"
        || purchase_record.2 != "confirmed"
        || purchase_record.3 > now
        || is_period_frozen(conn, household, period).await?
    {
        return Err(conflict());
    }

    let (current_payer, current_members, current_total) =
        effective_balances(conn, household, purchase, initial_payer).await?;
    let selected_payer = input.payer.unwrap_or(current_payer);
    let _ = payer_key(selected_payer)?;
    if let Some(PurchasePayer::Member(member_id)) = input.payer
        && household_postgres::household_access::active_member_role(conn, household, member_id)
            .await?
            .is_none()
    {
        return Err(invalid());
    }
    let corrected_members =
        replacement_shares(conn, &input, current_total, &current_members).await?;
    if current_total == input.replacement_total_yen
        && current_members == corrected_members
        && (current_total == 0 || current_payer == selected_payer)
    {
        return Err(invalid());
    }
    let adjustment = AdjustmentContext {
        household,
        purchase,
        actor,
        operation_id,
        occurred_at: now,
        reason,
    };
    apply_adjustment(
        conn,
        &adjustment,
        purchase_record.0,
        Amounts {
            payer: current_payer,
            total: current_total,
            members: current_members,
        },
        Amounts {
            payer: selected_payer,
            total: input.replacement_total_yen,
            members: corrected_members,
        },
    )
    .await?;
    Ok(operation_id)
}

struct Amounts {
    payer: PurchasePayer,
    total: i64,
    members: MoneyByMember,
}

async fn apply_adjustment(
    conn: &mut AsyncPgConnection,
    context: &AdjustmentContext<'_>,
    revision: i64,
    before: Amounts,
    after: Amounts,
) -> Result<(), TxError> {
    if before.total != 0 || !before.members.is_empty() {
        add_delta(
            conn,
            context,
            payer_key(before.payer)?,
            before.total.checked_neg().ok_or_else(conflict)?,
            before
                .members
                .into_iter()
                .map(|(member, amount)| {
                    amount
                        .checked_neg()
                        .map(|value| (member, value))
                        .ok_or_else(conflict)
                })
                .collect::<Result<Vec<_>, _>>()?,
        )
        .await?;
    }
    if after.total != 0 {
        add_delta(
            conn,
            context,
            payer_key(after.payer)?,
            after.total,
            after.members,
        )
        .await?;
    }

    let next_revision = revision.checked_add(1).ok_or_else(invalid)?;
    let changed = update(
        purchases::table
            .find(context.purchase)
            .filter(purchases::household_id.eq(context.household))
            .filter(purchases::revision.eq(revision)),
    )
    .set((
        purchases::updated_at.eq(context.occurred_at),
        purchases::revision.eq(next_revision),
    ))
    .execute(conn)
    .await?;
    if changed != 1 {
        return Err(conflict());
    }
    insert_ui_change(
        conn,
        context.household,
        context.purchase,
        next_revision,
        context.actor,
        context.occurred_at,
        purchase_updated(["corrections"]),
    )
    .await?;
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BurdenWeight {
    member_id: Uuid,
    weight: i32,
}

pub(crate) fn burden_patch(
    proposed: &serde_json::Value,
) -> Option<Result<Vec<BurdenWeight>, serde_json::Error>> {
    proposed
        .get("mcpBurdenPatch")
        .map(|patch| serde_json::from_value(patch.clone()))
}

pub(crate) struct BurdenAdjustment {
    before: Amounts,
    after: Amounts,
}

impl BurdenAdjustment {
    pub(crate) fn total(&self) -> i64 {
        self.before.total
    }

    pub(crate) fn display(
        &self,
        proposed: &serde_json::Value,
        names: &BTreeMap<String, String>,
    ) -> serde_json::Value {
        let members = self
            .before
            .members
            .keys()
            .chain(self.after.members.keys())
            .collect::<std::collections::BTreeSet<_>>();
        let mut result = proposed.clone();
        result["effectiveBurdenChanges"] = serde_json::json!(
            members
                .into_iter()
                .map(|id| {
                    let member_id = id.to_string();
                    serde_json::json!({
                        "memberId":member_id,
                        "displayName":names.get(&member_id).map_or("Member", String::as_str),
                        "beforeYen":self.before.members.get(id).copied().unwrap_or(0),
                        "afterYen":self.after.members.get(id).copied().unwrap_or(0),
                    })
                })
                .collect::<Vec<_>>()
        );
        result
    }
}

pub(crate) async fn plan_burden_adjustment(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
    purchased_at: DateTime<Utc>,
    now: DateTime<Utc>,
    weights: &[BurdenWeight],
) -> Result<BurdenAdjustment, TxError> {
    if !(1..=100).contains(&weights.len())
        || purchased_at >= now
        || is_period_frozen(conn, household, adjustment_period(now)?).await?
    {
        return Err(conflict());
    }
    let original = load_purchase_payer(conn, household, purchase)
        .await?
        .ok_or_else(not_found)?;
    let (payer, members, total) = effective_balances(conn, household, purchase, original).await?;
    if total == 0 || !(-MAX_YEN..=MAX_YEN).contains(&total) {
        return Err(invalid());
    }
    let corrected = explicit_shares(
        conn,
        household,
        total,
        weights
            .iter()
            .map(|weight| (weight.member_id, weight.weight)),
    )
    .await?;
    if corrected == members {
        return Err(invalid());
    }
    Ok(BurdenAdjustment {
        before: Amounts {
            payer,
            members,
            total,
        },
        after: Amounts {
            payer,
            members: corrected,
            total,
        },
    })
}

pub(crate) async fn apply_burden_adjustment(
    conn: &mut AsyncPgConnection,
    approval: BurdenApproval<'_>,
    planned: BurdenAdjustment,
) -> Result<(), TxError> {
    let context = AdjustmentContext {
        household: approval.household,
        purchase: approval.purchase,
        actor: approval.actor,
        operation_id: approval.proposal,
        occurred_at: approval.now,
        reason: approval.reason,
    };
    apply_adjustment(
        conn,
        &context,
        approval.revision,
        planned.before,
        planned.after,
    )
    .await
}

pub(crate) struct BurdenApproval<'a> {
    pub(crate) household: Uuid,
    pub(crate) purchase: Uuid,
    pub(crate) actor: Uuid,
    pub(crate) proposal: Uuid,
    pub(crate) revision: i64,
    pub(crate) now: DateTime<Utc>,
    pub(crate) reason: &'a str,
}

fn adjustment_period(now: DateTime<Utc>) -> Result<NaiveDate, TxError> {
    now.with_timezone(&TOKYO_OFFSET)
        .date_naive()
        .with_day(1)
        .ok_or_else(invalid)
}

async fn effective_balances(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
    initial_payer: PurchasePayer,
) -> Result<(PurchasePayer, MoneyByMember, i64), TxError> {
    let initial_members = shares::table
        .filter(shares::household_id.eq(household))
        .filter(shares::purchase_id.eq(purchase))
        .select((shares::member_id, shares::amount_yen))
        .load::<(Uuid, i64)>(conn)
        .await?;
    let original_total = purchase_items::table
        .filter(purchase_items::household_id.eq(household))
        .filter(purchase_items::purchase_id.eq(purchase))
        .select(purchase_items::amount_yen)
        .load::<i64>(conn)
        .await?
        .into_iter()
        .try_fold(0_i64, |total, amount| {
            total.checked_add(amount).ok_or_else(conflict)
        })?;
    if initial_members
        .iter()
        .try_fold(0_i64, |total, (_, amount)| {
            total.checked_add(*amount).ok_or_else(conflict)
        })?
        != original_total
    {
        return Err(conflict());
    }
    let delta_members = member_deltas::table
        .inner_join(adjustments::table.on(adjustments::id.eq(member_deltas::adjustment_id)))
        .filter(member_deltas::household_id.eq(household))
        .filter(adjustments::purchase_id.eq(purchase))
        .select((member_deltas::member_id, member_deltas::amount_delta_yen))
        .load::<(Uuid, i64)>(conn)
        .await?;
    let mut members = MoneyByMember::new();
    for (member, amount) in initial_members.into_iter().chain(delta_members) {
        add_amount(&mut members, member, amount)?;
    }

    let rows = adjustments::table
        .filter(adjustments::household_id.eq(household))
        .filter(adjustments::purchase_id.eq(purchase))
        .select((adjustments::payer_member_id, adjustments::amount_delta_yen))
        .load::<(Option<Uuid>, i64)>(conn)
        .await?;
    let mut payers = MoneyByPayer::from([(payer_key(initial_payer)?, original_total)]);
    for (member, amount) in rows {
        add_amount(&mut payers, member, amount)?;
    }
    members.retain(|_, amount| *amount != 0);
    payers.retain(|_, amount| *amount != 0);
    let total = members.values().try_fold(0_i64, |total, amount| {
        total.checked_add(*amount).ok_or_else(conflict)
    })?;
    let payer = match payers.into_iter().collect::<Vec<_>>().as_slice() {
        [] if total == 0 => initial_payer,
        [(Some(id), amount)] if *amount == total && total != 0 => PurchasePayer::Member(*id),
        [(None, amount)] if *amount == total && total != 0 => PurchasePayer::Shared,
        _ => return Err(conflict()),
    };
    Ok((payer, members, total))
}

async fn replacement_shares(
    conn: &mut AsyncPgConnection,
    input: &CorrectRecordedPurchase,
    current_total: i64,
    current: &MoneyByMember,
) -> Result<MoneyByMember, TxError> {
    let replacement = input.replacement_total_yen;
    if replacement == 0 {
        return Ok(MoneyByMember::new());
    }
    if !input.member_weights.is_empty() {
        return explicit_shares(
            conn,
            input.household_id,
            replacement,
            input.member_weights.iter().copied(),
        )
        .await;
    }
    if current_total != 0 {
        return scale_signed_shares(current_total, replacement, current).ok_or_else(invalid);
    }

    let weights = default_weights::table
        .filter(default_weights::household_id.eq(input.household_id))
        .filter(default_weights::purchase_id.eq(input.purchase_id))
        .select((default_weights::member_id, default_weights::weight))
        .load::<(Uuid, i32)>(conn)
        .await?;
    allocate_shares(replacement, weights, current.clone())
}

async fn explicit_shares(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    total: i64,
    weights: impl IntoIterator<Item = (Uuid, i32)>,
) -> Result<MoneyByMember, TxError> {
    let weights = weights.into_iter().collect::<Vec<_>>();
    let members = weights.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let active = household_postgres::household_access::member_ids_for_household(
        conn, household, &members, true, false,
    )
    .await?;
    if active.len() != members.len() {
        return Err(invalid());
    }
    allocate_shares(total, weights, MoneyByMember::new())
}

fn allocate_shares(
    total: i64,
    weights: Vec<(Uuid, i32)>,
    mut amounts: MoneyByMember,
) -> Result<MoneyByMember, TxError> {
    let members = weights.iter().map(|(member, _)| *member).collect();
    let weights = weights
        .into_iter()
        .map(|(member_id, weight)| MemberAllocationWeight { member_id, weight })
        .collect::<Vec<_>>();
    let allocation = MemberAllocation::new(&weights, &members).map_err(|_| invalid())?;
    for (member, amount) in allocation.split_yen(total) {
        add_amount(&mut amounts, member.member_id, amount)?;
    }
    amounts.retain(|_, amount| *amount != 0);
    Ok(amounts)
}

fn scale_signed_shares(
    previous_total: i64,
    replacement: i64,
    shares: &MoneyByMember,
) -> Option<MoneyByMember> {
    let denominator = i128::from(previous_total).abs();
    if denominator == 0 {
        return None;
    }
    let scale = i128::from(replacement) * i128::from(previous_total.signum());
    let mut portions = shares
        .iter()
        .map(|(&member, &amount)| {
            let numerator = i128::from(amount) * scale;
            (
                member,
                numerator.div_euclid(denominator),
                numerator.rem_euclid(denominator),
            )
        })
        .collect::<Vec<_>>();
    let remaining = i128::from(replacement) - portions.iter().map(|(_, yen, _)| yen).sum::<i128>();
    let remaining = usize::try_from(remaining).ok()?;
    if remaining > portions.len() {
        return None;
    }
    portions
        .sort_unstable_by_key(|(member, _, remainder)| (std::cmp::Reverse(*remainder), *member));
    let mut corrected = MoneyByMember::new();
    for (index, (member, yen, _)) in portions.into_iter().enumerate() {
        let yen = i64::try_from(yen + i128::from(index < remaining)).ok()?;
        if yen != 0 {
            corrected.insert(member, yen);
        }
    }
    Some(corrected)
}

struct AdjustmentContext<'a> {
    household: Uuid,
    purchase: Uuid,
    actor: Uuid,
    operation_id: Uuid,
    occurred_at: DateTime<Utc>,
    reason: &'a str,
}

async fn add_delta(
    conn: &mut AsyncPgConnection,
    context: &AdjustmentContext<'_>,
    payer: Option<Uuid>,
    amount: i64,
    members: impl IntoIterator<Item = (Uuid, i64)>,
) -> Result<(), TxError> {
    let id = Uuid::now_v7();
    insert_into(adjustments::table)
        .values((
            adjustments::id.eq(id),
            adjustments::operation_id.eq(context.operation_id),
            adjustments::household_id.eq(context.household),
            adjustments::purchase_id.eq(context.purchase),
            adjustments::occurred_at.eq(context.occurred_at),
            adjustments::payer_kind.eq(if payer.is_some() { "MEMBER" } else { "SHARED" }),
            adjustments::payer_member_id.eq(payer),
            adjustments::amount_delta_yen.eq(amount),
            adjustments::reason.eq(context.reason),
            adjustments::created_by.eq(context.actor),
        ))
        .execute(conn)
        .await?;

    let rows: Vec<_> = members
        .into_iter()
        .filter(|(_, amount)| *amount != 0)
        .map(|(member, amount)| {
            (
                member_deltas::household_id.eq(context.household),
                member_deltas::adjustment_id.eq(id),
                member_deltas::member_id.eq(member),
                member_deltas::amount_delta_yen.eq(amount),
            )
        })
        .collect();
    insert_into(member_deltas::table)
        .values(rows)
        .execute(conn)
        .await?;
    Ok(())
}

fn payer_key(payer: PurchasePayer) -> Result<Option<Uuid>, TxError> {
    match payer {
        PurchasePayer::Member(member) => Ok(Some(member)),
        PurchasePayer::Shared => Ok(None),
        PurchasePayer::Unknown => Err(invalid()),
    }
}

fn add_amount<K: Ord>(totals: &mut BTreeMap<K, i64>, id: K, amount: i64) -> Result<(), TxError> {
    let value = totals.entry(id).or_default();
    *value = value.checked_add(amount).ok_or_else(conflict)?;
    Ok(())
}
fn invalid() -> TxError {
    TransactionError::Workflow(WorkflowFailure::Decision(WorkflowRejection::InvalidInput))
}
fn conflict() -> TxError {
    TransactionError::Workflow(WorkflowFailure::Conflict)
}
fn not_found() -> TxError {
    TransactionError::Workflow(WorkflowFailure::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_a_refund_without_reassigning_the_signed_item_shares() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let original = MoneyByMember::from([(a, -101), (b, 21)]);
        assert_eq!(
            scale_signed_shares(-80, -80, &original),
            Some(original.clone()),
        );
        assert_eq!(
            scale_signed_shares(-80, -120, &original),
            Some(MoneyByMember::from([(a, -151), (b, 31)])),
        );
        assert_eq!(
            scale_signed_shares(-80, 80, &original),
            Some(MoneyByMember::from([(a, 101), (b, -21)])),
        );
    }
}
