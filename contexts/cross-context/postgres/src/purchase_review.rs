use std::collections::BTreeMap;

use bookkeeping_application::{
    purchase_mutations::{
        ReviewPurchaseCommand, ReviewPurchaseDecision, ReviewPurchaseOutcome,
        ReviewPurchaseRejection,
    },
    ui_changes::purchase_updated,
    workflow_failure::WorkflowFailure,
};
use bookkeeping_domain::{
    MemberId,
    purchase_payer::PurchasePayer,
    review::{HumanReviewDecision, ReviewConfirmation, ReviewState, ReviewStatus, decide_review},
};
use bookkeeping_postgres::purchase_payer::{load_purchase_payer, update_purchase_payer};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, QueryableByName, insert_into, sql_query,
    sql_types::{Array, BigInt, Bool, Uuid as SqlUuid},
    update,
};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TransactionError, insert_ui_change, with_transaction,
};
use serde_json::json;
use uuid::Uuid;

use crate::schema::public::{
    accounting_periods, household_events, idempotency_records, journal_entries, journals,
    purchase_allocations, purchase_items, purchase_payments, purchases,
};

const OPERATION: &str = "review_purchase";
const REJECTION_SOURCE: &str =
    bookkeeping_domain::JournalSourceKind::PurchaseReviewRejection.as_str();
type Failure = WorkflowFailure<ReviewPurchaseRejection, String>;
type TxError = TransactionError<Failure>;

pub async fn review(
    pool: &PgPool,
    command: ReviewPurchaseCommand,
) -> Result<ReviewPurchaseOutcome, Failure> {
    if command.expected_revision < 1
        || command.idempotency_key.trim().is_empty()
        || command.idempotency_key.chars().count() > 200
    {
        return Err(WorkflowFailure::Decision(
            ReviewPurchaseRejection::InvalidInput,
        ));
    }
    with_transaction(pool, move |conn| {
        Box::pin(review_in_transaction(conn, command))
    })
    .await
    .map_err(|error| match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error) => WorkflowFailure::Infrastructure(error.to_string()),
        TransactionError::Pool(error) => WorkflowFailure::Infrastructure(error.to_string()),
    })
}

pub(crate) async fn review_in_transaction(
    conn: &mut AsyncPgConnection,
    command: ReviewPurchaseCommand,
) -> Result<ReviewPurchaseOutcome, TxError> {
    let (household_id, occurred_at) = purchases::table
        .find(command.purchase_id)
        .select((purchases::household_id, purchases::occurred_at))
        .first::<(Uuid, DateTime<Utc>)>(conn)
        .await
        .optional()?
        .ok_or(TransactionError::Workflow(WorkflowFailure::NotFound))?;
    let role = household_postgres::household_access::active_member_role(
        conn,
        household_id,
        command.actor_id,
    )
    .await?;
    authorize(role.as_deref(), Operation::FinancialData)
        .map_err(|_| TransactionError::Workflow(WorkflowFailure::NotFound))?;

    let outcome = ReviewPurchaseOutcome {
        purchase_id: command.purchase_id,
        revision: command
            .expected_revision
            .checked_add(1)
            .ok_or(TransactionError::Workflow(WorkflowFailure::Conflict))?,
        status: match command.decision {
            ReviewPurchaseDecision::Confirm { .. } => ReviewStatus::Confirmed,
            ReviewPurchaseDecision::Reject => ReviewStatus::Rejected,
            ReviewPurchaseDecision::Delete => ReviewStatus::Deleted,
            ReviewPurchaseDecision::Reopen => ReviewStatus::Pending,
        },
    };
    if is_replay(conn, household_id, &command).await? {
        return Ok(outcome);
    }

    let tokyo = horse_postgres_common::TOKYO_OFFSET;
    let local = occurred_at.with_timezone(&tokyo);
    let period_start = NaiveDate::from_ymd_opt(local.year(), local.month(), 1)
        .ok_or_else(|| decision(ReviewPurchaseRejection::InvalidInput))?;
    // 月締めが家計、期間、購入の順にロックするため、レビューも同じ順序で取得する。
    bookkeeping_postgres::period_lock::lock_period_writes(conn, household_id).await?;
    if bookkeeping_postgres::period_lock::is_period_frozen(conn, household_id, period_start).await?
    {
        return Err(decision(ReviewPurchaseRejection::ClosedPeriod));
    }
    insert_into(accounting_periods::table)
        .values((
            accounting_periods::household_id.eq(household_id),
            accounting_periods::period_start.eq(period_start),
            accounting_periods::status.eq("OPEN"),
            accounting_periods::revision.eq(1_i64),
        ))
        .on_conflict((
            accounting_periods::household_id,
            accounting_periods::period_start,
        ))
        .do_nothing()
        .execute(conn)
        .await?;
    let period_status = accounting_periods::table
        .find((household_id, period_start))
        .for_update()
        .select(accounting_periods::status)
        .first::<String>(conn)
        .await?;
    if period_status != "OPEN" {
        return Err(decision(ReviewPurchaseRejection::ClosedPeriod));
    }

    let (locked_at, revision, status, review_status) = purchases::table
        .find(command.purchase_id)
        .filter(purchases::household_id.eq(household_id))
        .for_update()
        .select((
            purchases::occurred_at,
            purchases::revision,
            purchases::status,
            purchases::review_status,
        ))
        .first::<(DateTime<Utc>, i64, String, String)>(conn)
        .await
        .optional()?
        .ok_or(TransactionError::Workflow(WorkflowFailure::NotFound))?;
    if locked_at != occurred_at || revision != command.expected_revision {
        return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
    }
    if command.decision == ReviewPurchaseDecision::Reopen {
        return reopen_in_transaction(conn, household_id, command, outcome, &review_status).await;
    }
    if review_status != ReviewStatus::Pending.as_str() {
        return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
    }
    let now = Utc::now();
    let registered_payer = load_purchase_payer(conn, household_id, command.purchase_id).await?;
    let human_decision = match command.decision {
        ReviewPurchaseDecision::Confirm {
            confirm_unknown_payment,
        } => {
            if let Some(registered_payer) = registered_payer {
                let payer = command.payer.unwrap_or(registered_payer);
                if payer == PurchasePayer::Unknown {
                    return Err(decision(ReviewPurchaseRejection::UnknownPayment));
                }
                validate_member_allocations(conn, household_id, command.purchase_id).await?;
                if payer != registered_payer {
                    update_purchase_payer(conn, household_id, command.purchase_id, payer)
                        .await
                        .map_err(|error| {
                            if matches!(error, diesel::result::Error::NotFound) {
                                return decision(ReviewPurchaseRejection::InvalidInput);
                            }
                            TransactionError::Database(error)
                        })?;
                }
            } else {
                if command.payer.is_some() {
                    return Err(decision(ReviewPurchaseRejection::InvalidInput));
                }
                validate_amounts(
                    conn,
                    household_id,
                    command.purchase_id,
                    status == "DRAFT" && confirm_unknown_payment,
                )
                .await?;
            }
            HumanReviewDecision::Confirm(ReviewConfirmation {
                reviewer: MemberId::new(command.actor_id.to_string())
                    .map_err(|_| decision(ReviewPurchaseRejection::InvalidInput))?,
                at: now,
            })
        }
        ReviewPurchaseDecision::Reject => HumanReviewDecision::Reject,
        ReviewPurchaseDecision::Delete if status == "DRAFT" && command.payer.is_none() => {
            HumanReviewDecision::Delete
        }
        ReviewPurchaseDecision::Delete => {
            return Err(decision(ReviewPurchaseRejection::InvalidInput));
        }
        ReviewPurchaseDecision::Reopen => {
            return Err(decision(ReviewPurchaseRejection::InvalidInput));
        }
    };
    let checked_state = decide_review(ReviewStatus::Pending, human_decision)
        .map_err(|_| TransactionError::Workflow(WorkflowFailure::Conflict))?;
    let (confirmer, confirmed_at) = match checked_state {
        ReviewState::Confirmed(confirmation) => {
            let reviewer = Uuid::parse_str(confirmation.reviewer.as_str())
                .map_err(|_| decision(ReviewPurchaseRejection::InvalidInput))?;
            (Some(reviewer), Some(confirmation.at))
        }
        _ => (None, None),
    };
    let reversed_journal_id = if outcome.status == ReviewStatus::Rejected
        && status == "POSTED"
        && registered_payer.is_none()
    {
        Some(
            reverse_purchase_journal(
                conn,
                household_id,
                command.purchase_id,
                command.actor_id,
                occurred_at,
                now,
            )
            .await?,
        )
    } else {
        None
    };

    let requires_posting = registered_payer.is_some() && outcome.status == ReviewStatus::Confirmed;
    let new_status = if requires_posting { "POSTED" } else { &status };
    update(purchases::table.find(command.purchase_id))
        .filter(purchases::household_id.eq(household_id))
        .set((
            purchases::status.eq(new_status),
            purchases::review_status.eq(outcome.status.as_str()),
            purchases::confirmed_by_member_id.eq(confirmer),
            purchases::confirmed_at.eq(confirmed_at),
            purchases::revision.eq(outcome.revision),
            purchases::updated_at.eq(now),
        ))
        .execute(conn)
        .await?;

    insert_ui_change(
        conn,
        household_id,
        command.purchase_id,
        outcome.revision,
        command.actor_id,
        now,
        review_change(
            outcome.status,
            status == "DRAFT" && command.payer.is_none(),
            reversed_journal_id,
        ),
    )
    .await?;
    Ok(outcome)
}

fn review_change(
    status: ReviewStatus,
    can_reopen: bool,
    reversed_journal_id: Option<Uuid>,
) -> horse_household_change::UiChangeDescriptor {
    purchase_updated(["reviewStatus", "status", "payer"]).with_payload(json!({
        "before": { "reviewStatus": "pending" },
        "canReopen": can_reopen,
        "after": { "reviewStatus": status.as_str() },
        "reversalJournalId": reversed_journal_id,
    }))
}

pub(crate) async fn confirm_member_drafts_in_batch(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
    commands: &[ReviewPurchaseCommand],
) -> Result<bool, TxError> {
    use crate::schema::public::purchase_payers;
    let ids: Vec<_> = commands.iter().map(|command| command.purchase_id).collect();
    let typed_payers = purchase_payers::table
        .filter(purchase_payers::household_id.eq(household_id))
        .filter(purchase_payers::purchase_id.eq_any(&ids))
        .select(purchase_payers::kind)
        .load::<String>(conn)
        .await?;
    if typed_payers.len() != ids.len() {
        return Ok(false);
    }
    if typed_payers.iter().any(|payer| payer == "UNKNOWN") {
        return Err(decision(ReviewPurchaseRejection::UnknownPayment));
    }

    let dates = purchases::table
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::id.eq_any(&ids))
        .select(purchases::occurred_at)
        .load::<DateTime<Utc>>(conn)
        .await?;
    let period_starts: std::collections::BTreeSet<_> = dates
        .into_iter()
        .map(|date| {
            horse_postgres_common::tokyo_period_start(date)
                .with_day(1)
                .ok_or_else(|| decision(ReviewPurchaseRejection::InvalidInput))
        })
        .collect::<Result<_, _>>()?;
    let earliest = period_starts
        .iter()
        .next()
        .copied()
        .ok_or_else(|| decision(ReviewPurchaseRejection::InvalidInput))?;

    // 月締めと単件レビューが同じ期間行をロックするため、期間を昇順で確保してから購入をID順にロックする。
    bookkeeping_postgres::period_lock::lock_period_writes(conn, household_id).await?;
    if bookkeeping_postgres::period_lock::is_period_frozen(conn, household_id, earliest).await? {
        return Err(decision(ReviewPurchaseRejection::ClosedPeriod));
    }
    let periods = period_starts.into_iter().collect::<Vec<_>>();
    insert_into(accounting_periods::table)
        .values(
            periods
                .iter()
                .map(|period| {
                    (
                        accounting_periods::household_id.eq(household_id),
                        accounting_periods::period_start.eq(*period),
                        accounting_periods::status.eq("OPEN"),
                        accounting_periods::revision.eq(1_i64),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .on_conflict_do_nothing()
        .execute(conn)
        .await?;
    let statuses = accounting_periods::table
        .filter(accounting_periods::household_id.eq(household_id))
        .filter(accounting_periods::period_start.eq_any(&periods))
        .order(accounting_periods::period_start)
        .for_update()
        .select(accounting_periods::status)
        .load::<String>(conn)
        .await?;
    if statuses.len() != periods.len() || statuses.iter().any(|status| status != "OPEN") {
        return Err(decision(ReviewPurchaseRejection::ClosedPeriod));
    }

    let locked_purchases = purchases::table
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::id.eq_any(&ids))
        .order(purchases::id)
        .for_update()
        .select((
            purchases::id,
            purchases::revision,
            purchases::status,
            purchases::review_status,
        ))
        .load::<(Uuid, i64, String, String)>(conn)
        .await?;
    let conflict = || TransactionError::Workflow(WorkflowFailure::Conflict);
    if locked_purchases.len() != commands.len() {
        return Err(conflict());
    }
    let revisions = locked_purchases
        .iter()
        .zip(commands)
        .map(|((id, revision, status, review), command)| {
            if *id != command.purchase_id
                || *revision != command.expected_revision
                || status != "DRAFT"
                || review != ReviewStatus::Pending.as_str()
            {
                return Err(conflict());
            }
            revision.checked_add(1).ok_or_else(conflict)
        })
        .collect::<Result<Vec<_>, _>>()?;
    validate_member_allocations_for_purchases(conn, household_id, &ids).await?;
    let now = Utc::now();
    let review = decide_review(
        ReviewStatus::Pending,
        HumanReviewDecision::Confirm(ReviewConfirmation {
            reviewer: MemberId::new(actor_id.to_string())
                .map_err(|_| decision(ReviewPurchaseRejection::InvalidInput))?,
            at: now,
        }),
    )
    .map_err(|_| conflict())?;
    let confirmed = review.status();

    let recorded = insert_into(idempotency_records::table)
        .values(
            commands
                .iter()
                .map(|command| {
                    (
                        idempotency_records::household_id.eq(household_id),
                        idempotency_records::operation.eq(OPERATION),
                        idempotency_records::key.eq(&command.idempotency_key),
                        idempotency_records::request_fingerprint
                            .eq(command.request_fingerprint.to_vec()),
                        idempotency_records::resource_kind.eq("purchase"),
                        idempotency_records::resource_id.eq(command.purchase_id),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .on_conflict_do_nothing()
        .execute(conn)
        .await?;
    if recorded != ids.len() {
        return Err(conflict());
    }

    let updated = update(
        purchases::table
            .filter(purchases::household_id.eq(household_id))
            .filter(purchases::id.eq_any(&ids)),
    )
    .set((
        purchases::status.eq("POSTED"),
        purchases::review_status.eq(confirmed.as_str()),
        purchases::confirmed_by_member_id.eq(Some(actor_id)),
        purchases::confirmed_at.eq(Some(now)),
        purchases::revision.eq(purchases::revision + 1_i64),
        purchases::updated_at.eq(now),
    ))
    .execute(conn)
    .await?;
    if updated != ids.len() {
        return Err(conflict());
    }

    let change = review_change(confirmed, true, None);
    let changed_fields = change
        .changed_fields
        .into_iter()
        .map(Some)
        .collect::<Vec<_>>();
    insert_into(household_events::table)
        .values(
            ids.into_iter()
                .zip(revisions)
                .map(|(id, revision)| {
                    (
                        household_events::household_id.eq(household_id),
                        household_events::event_type.eq(change.event_type),
                        household_events::entity_kind.eq(change.entity_kind),
                        household_events::entity_id.eq(id),
                        household_events::revision.eq(revision),
                        household_events::changed_fields.eq(&changed_fields),
                        household_events::payload.eq(&change.payload),
                        household_events::actor_id.eq(actor_id),
                        household_events::created_at.eq(now),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .execute(conn)
        .await?;
    Ok(true)
}

async fn reopen_in_transaction(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    command: ReviewPurchaseCommand,
    outcome: ReviewPurchaseOutcome,
    review_status: &str,
) -> Result<ReviewPurchaseOutcome, TxError> {
    let conflict = || TransactionError::Workflow(WorkflowFailure::Conflict);
    if command.payer.is_some()
        || ![
            ReviewStatus::Confirmed.as_str(),
            ReviewStatus::Rejected.as_str(),
            ReviewStatus::Deleted.as_str(),
        ]
        .contains(&review_status)
    {
        return Err(conflict());
    }

    // 転記済みの却下は仕訳を反転し、支払元を同時に変えた確定は元の支払元を上書きする。
    // 購入の状態だけで元に戻せる操作を記録し、その操作以降に更新されていない場合に限って取り消す。
    let mut event_query = household_events::table
        .filter(household_events::household_id.eq(household_id))
        .filter(household_events::entity_kind.eq("purchase"))
        .filter(household_events::entity_id.eq(command.purchase_id))
        .filter(household_events::revision.eq(command.expected_revision))
        .into_boxed();
    // 削除は未転記の取引だけに限るため、家計簿の確認権限を持つメンバーが取引を復帰できる。
    if review_status != ReviewStatus::Deleted.as_str() {
        event_query = event_query.filter(household_events::actor_id.eq(command.actor_id));
    }
    let event = event_query
        .order(household_events::cursor.desc())
        .select(household_events::payload)
        .first::<serde_json::Value>(conn)
        .await
        .optional()?
        .ok_or_else(conflict)?;
    if event["canReopen"].as_bool() != Some(true)
        || event["after"]["reviewStatus"].as_str() != Some(review_status)
    {
        return Err(conflict());
    }

    let now = Utc::now();
    update(purchases::table.find(command.purchase_id))
        .filter(purchases::household_id.eq(household_id))
        .set((
            purchases::status.eq("DRAFT"),
            purchases::review_status.eq(ReviewStatus::Pending.as_str()),
            purchases::confirmed_by_member_id.eq(None::<Uuid>),
            purchases::confirmed_at.eq(None::<DateTime<Utc>>),
            purchases::revision.eq(outcome.revision),
            purchases::updated_at.eq(now),
        ))
        .execute(conn)
        .await?;
    insert_ui_change(
        conn,
        household_id,
        command.purchase_id,
        outcome.revision,
        command.actor_id,
        now,
        purchase_updated(["reviewStatus", "status"]).with_payload(json!({
            "before": { "reviewStatus": review_status },
            "after": { "reviewStatus": ReviewStatus::Pending.as_str() },
        })),
    )
    .await?;
    Ok(outcome)
}

fn decision(rejection: ReviewPurchaseRejection) -> TxError {
    TransactionError::Workflow(WorkflowFailure::Decision(rejection))
}

async fn is_replay(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    command: &ReviewPurchaseCommand,
) -> Result<bool, TxError> {
    let inserted = insert_into(idempotency_records::table)
        .values((
            idempotency_records::household_id.eq(household_id),
            idempotency_records::operation.eq(OPERATION),
            idempotency_records::key.eq(&command.idempotency_key),
            idempotency_records::request_fingerprint.eq(command.request_fingerprint.to_vec()),
            idempotency_records::resource_kind.eq("purchase"),
            idempotency_records::resource_id.eq(command.purchase_id),
        ))
        .on_conflict_do_nothing()
        .execute(conn)
        .await?;
    if inserted == 1 {
        return Ok(false);
    }
    recorded_review(conn, household_id, command).await
}

pub(crate) async fn recorded_review(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    command: &ReviewPurchaseCommand,
) -> Result<bool, TxError> {
    let Some((fingerprint, purchase_id)) = idempotency_records::table
        .find((household_id, OPERATION, &command.idempotency_key))
        .select((
            idempotency_records::request_fingerprint,
            idempotency_records::resource_id,
        ))
        .first::<(Vec<u8>, Uuid)>(conn)
        .await
        .optional()?
    else {
        return Ok(false);
    };
    if fingerprint.as_slice() != command.request_fingerprint || purchase_id != command.purchase_id {
        return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
    }
    Ok(true)
}

async fn validate_member_allocations(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
) -> Result<(), TxError> {
    validate_member_allocations_for_purchases(conn, household_id, &[purchase_id]).await
}

#[derive(QueryableByName)]
struct AllocationCoverage {
    #[diesel(sql_type = BigInt)]
    with_items: i64,
    #[diesel(sql_type = Bool)]
    mismatch: bool,
}

async fn validate_member_allocations_for_purchases(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    ids: &[Uuid],
) -> Result<(), TxError> {
    let coverage = sql_query(
        "WITH allocations AS (
            SELECT purchase_id, item_id, sum(amount_yen) AS amount_yen
            FROM purchase_item_member_allocations
            WHERE household_id = $1 AND purchase_id = ANY($2)
            GROUP BY purchase_id, item_id
         )
         SELECT count(DISTINCT i.purchase_id) AS with_items,
                coalesce(bool_or(i.amount_yen IS DISTINCT FROM a.amount_yen), false) AS mismatch
         FROM purchase_items i LEFT JOIN allocations a ON a.purchase_id = i.purchase_id AND a.item_id = i.id
         WHERE i.household_id = $1 AND i.purchase_id = ANY($2)",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Array<SqlUuid>, _>(ids)
    .get_result::<AllocationCoverage>(conn)
    .await?;
    if usize::try_from(coverage.with_items).ok() != Some(ids.len()) {
        return Err(decision(ReviewPurchaseRejection::MissingItems));
    }
    if coverage.mismatch {
        return Err(decision(ReviewPurchaseRejection::AllocationMismatch));
    }
    Ok(())
}

async fn validate_amounts(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    allow_unknown_payment: bool,
) -> Result<(), TxError> {
    let items = purchase_items::table
        .filter(purchase_items::household_id.eq(household_id))
        .filter(purchase_items::purchase_id.eq(purchase_id))
        .select((purchase_items::id, purchase_items::amount_yen))
        .load::<(Uuid, i64)>(conn)
        .await?;
    if items.is_empty() {
        return Err(decision(ReviewPurchaseRejection::MissingItems));
    }
    let allocations = purchase_allocations::table
        .filter(purchase_allocations::household_id.eq(household_id))
        .filter(purchase_allocations::purchase_id.eq(purchase_id))
        .select((
            purchase_allocations::item_id,
            purchase_allocations::amount_yen,
        ))
        .load::<(Uuid, i64)>(conn)
        .await?;
    let mut allocated = BTreeMap::<Uuid, i128>::new();
    for (item_id, amount) in allocations {
        *allocated.entry(item_id).or_default() += i128::from(amount);
    }
    if items
        .iter()
        .any(|(item_id, amount)| allocated.remove(item_id) != Some(i128::from(*amount)))
        || !allocated.is_empty()
    {
        return Err(decision(ReviewPurchaseRejection::AllocationMismatch));
    }

    let payments = purchase_payments::table
        .filter(purchase_payments::household_id.eq(household_id))
        .filter(purchase_payments::purchase_id.eq(purchase_id))
        .select(purchase_payments::amount_yen)
        .load::<i64>(conn)
        .await?;
    if payments.is_empty() && !allow_unknown_payment {
        return Err(decision(ReviewPurchaseRejection::UnknownPayment));
    }
    if !payments.is_empty()
        && payments.into_iter().map(i128::from).sum::<i128>()
            != items
                .into_iter()
                .map(|(_, amount)| i128::from(amount))
                .sum::<i128>()
    {
        return Err(decision(ReviewPurchaseRejection::PaymentMismatch));
    }
    Ok(())
}

async fn reverse_purchase_journal(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    actor_id: Uuid,
    occurred_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<Uuid, TxError> {
    let original_ids = journals::table
        .filter(journals::household_id.eq(household_id))
        .filter(journals::source_kind.eq(bookkeeping_domain::JournalSourceKind::Purchase.as_str()))
        .filter(journals::source_id.eq(purchase_id))
        .for_update()
        .select(journals::id)
        .load::<Uuid>(conn)
        .await?;
    let [original_id] = original_ids.as_slice() else {
        return Err(TransactionError::Workflow(WorkflowFailure::Infrastructure(
            "posted purchase must have exactly one purchase journal".to_owned(),
        )));
    };
    let lines = journal_entries::table
        .filter(journal_entries::household_id.eq(household_id))
        .filter(journal_entries::journal_id.eq(*original_id))
        .order(journal_entries::line_no)
        .select((
            journal_entries::line_no,
            journal_entries::account_id,
            journal_entries::pool_id,
            journal_entries::member_id,
            journal_entries::debit_yen,
            journal_entries::credit_yen,
            journal_entries::memo,
        ))
        .load::<(
            i32,
            Option<Uuid>,
            Option<Uuid>,
            Option<Uuid>,
            i64,
            i64,
            String,
        )>(conn)
        .await?;
    if lines.len() < 2
        || lines
            .iter()
            .map(|line| i128::from(line.4) - i128::from(line.5))
            .sum::<i128>()
            != 0
    {
        return Err(TransactionError::Workflow(WorkflowFailure::Infrastructure(
            "posted purchase must have a balanced purchase journal".to_owned(),
        )));
    }

    // 元の仕訳を変更すると転記時の履歴が失われる。同じ期間へ借方と貸方を逆転した別の仕訳を記録する。
    let reversal_id = Uuid::now_v7();
    insert_into(journals::table)
        .values((
            journals::id.eq(reversal_id),
            journals::household_id.eq(household_id),
            journals::source_kind.eq(REJECTION_SOURCE),
            journals::source_id.eq(purchase_id),
            journals::occurred_at.eq(occurred_at),
            journals::created_by.eq(actor_id),
            journals::created_at.eq(now),
            journals::idempotency_key.eq(format!("{REJECTION_SOURCE}:{purchase_id}")),
        ))
        .execute(conn)
        .await?;
    insert_into(journal_entries::table)
        .values(
            lines
                .into_iter()
                .map(|(line_no, account, pool, member, debit, credit, memo)| {
                    (
                        journal_entries::household_id.eq(household_id),
                        journal_entries::journal_id.eq(reversal_id),
                        journal_entries::line_no.eq(line_no),
                        journal_entries::account_id.eq(account),
                        journal_entries::pool_id.eq(pool),
                        journal_entries::member_id.eq(member),
                        journal_entries::debit_yen.eq(credit),
                        journal_entries::credit_yen.eq(debit),
                        journal_entries::memo.eq(memo),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .execute(conn)
        .await?;
    Ok(reversal_id)
}
