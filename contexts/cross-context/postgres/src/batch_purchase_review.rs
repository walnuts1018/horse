use std::collections::BTreeSet;

use bookkeeping_application::{
    purchase_mutations::{
        BatchReviewCommand, BatchReviewImpact, BatchReviewLine, ReviewPurchaseRejection,
    },
    workflow_failure::WorkflowFailure,
};
use bookkeeping_postgres::settlement_query::live_outstanding;
use chrono::Utc;
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TransactionError, with_serializable_transaction,
};
use uuid::Uuid;

use crate::schema::public::{purchase_items, purchases};

type Failure = WorkflowFailure<ReviewPurchaseRejection, String>;

#[derive(Debug)]
enum BatchExit {
    Invalid(Failure),
    Preview(BatchReviewImpact),
}

type BatchError = TransactionError<BatchExit>;

pub async fn confirm_batch(
    pool: &PgPool,
    command: BatchReviewCommand,
) -> Result<BatchReviewImpact, Failure> {
    let result = with_serializable_transaction(pool, move |conn| {
        Box::pin(confirm_in_transaction(conn, command))
    })
    .await;
    match result {
        Ok(impact) | Err(TransactionError::Workflow(BatchExit::Preview(impact))) => Ok(impact),
        Err(TransactionError::Workflow(BatchExit::Invalid(error))) => Err(error),
        Err(TransactionError::Database(error))
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error) =>
        {
            Err(WorkflowFailure::Conflict)
        }
        Err(TransactionError::Database(error)) => {
            Err(WorkflowFailure::Infrastructure(error.to_string()))
        }
        Err(TransactionError::Pool(error)) => {
            Err(WorkflowFailure::Infrastructure(error.to_string()))
        }
    }
}

fn fail(failure: Failure) -> BatchError {
    TransactionError::Workflow(BatchExit::Invalid(failure))
}

fn review_error(error: TransactionError<Failure>) -> BatchError {
    match error {
        TransactionError::Workflow(error) => fail(error),
        TransactionError::Database(error) => TransactionError::Database(error),
        TransactionError::Pool(error) => TransactionError::Pool(error),
    }
}

async fn confirm_in_transaction(
    conn: &mut AsyncPgConnection,
    BatchReviewCommand {
        household_id,
        actor_id,
        purchases: mut commands,
        expected,
    }: BatchReviewCommand,
) -> Result<BatchReviewImpact, BatchError> {
    let role =
        household_postgres::household_access::active_member_role(conn, household_id, actor_id)
            .await?;
    authorize(role.as_deref(), Operation::FinancialData)
        .map_err(|_| fail(WorkflowFailure::NotFound))?;
    commands.sort_unstable_by_key(|item| item.purchase_id);
    let ids: Vec<_> = commands.iter().map(|item| item.purchase_id).collect();
    if ids.len() < 2 || ids.len() > 100 || ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(fail(WorkflowFailure::Decision(
            ReviewPurchaseRejection::InvalidInput,
        )));
    }
    if commands.iter().any(|item| {
        item.actor_id != actor_id
            || item.payer.is_some()
            || !matches!(
                item.decision,
                bookkeeping_application::purchase_mutations::ReviewPurchaseDecision::Confirm {
                    confirm_unknown_payment: false
                }
            )
    }) {
        return Err(fail(WorkflowFailure::Decision(
            ReviewPurchaseRejection::InvalidInput,
        )));
    }
    bookkeeping_postgres::period_lock::lock_period_writes(conn, household_id).await?;
    let mut replays = 0;
    for item in &commands {
        if super::purchase_review::recorded_review(conn, household_id, item)
            .await
            .map_err(review_error)?
        {
            replays += 1;
        }
    }
    if replays != 0 {
        return if replays == commands.len() {
            expected.ok_or_else(|| fail(WorkflowFailure::Conflict))
        } else {
            Err(fail(WorkflowFailure::Conflict))
        };
    }

    let rows = purchases::table
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::id.eq_any(&ids))
        .select((purchases::id, purchases::revision))
        .order(purchases::id)
        .load::<(Uuid, i64)>(conn)
        .await?;
    if rows.len() != ids.len()
        || rows
            .iter()
            .zip(&commands)
            .any(|((id, rev), item)| *id != item.purchase_id || *rev != item.expected_revision)
    {
        return Err(fail(WorkflowFailure::Conflict));
    }
    let amounts = purchase_items::table
        .filter(purchase_items::household_id.eq(household_id))
        .filter(purchase_items::purchase_id.eq_any(&ids))
        .select(purchase_items::amount_yen)
        .load::<i64>(conn)
        .await?;
    let total_yen = amounts
        .into_iter()
        .try_fold(0_i64, i64::checked_add)
        .ok_or_else(|| {
            fail(WorkflowFailure::Decision(
                ReviewPurchaseRejection::InvalidInput,
            ))
        })?;
    let as_of = Utc::now();
    let before = live_outstanding(conn, household_id, as_of)
        .await
        .map_err(|error| fail(WorkflowFailure::Infrastructure(format!("{error:?}"))))?;
    for item in commands {
        super::purchase_review::review_in_transaction(conn, item)
            .await
            .map_err(review_error)?;
    }
    let after = live_outstanding(conn, household_id, as_of)
        .await
        .map_err(|error| fail(WorkflowFailure::Infrastructure(format!("{error:?}"))))?;
    let members: BTreeSet<_> = before
        .members
        .keys()
        .chain(after.members.keys())
        .cloned()
        .collect();
    let impact = BatchReviewImpact {
        count: ids.len(),
        total_yen,
        shared_before_yen: before.shared_carry_yen,
        shared_after_yen: after.shared_carry_yen,
        lines: members
            .into_iter()
            .map(|member_id| BatchReviewLine {
                before_yen: before
                    .members
                    .get(&member_id)
                    .map_or(0, |line| line.net_yen),
                after_yen: after.members.get(&member_id).map_or(0, |line| line.net_yen),
                member_id,
            })
            .collect(),
    };
    // 見積りと確定で同じ購入・負担・精算の処理を使う。見積りの結果はロールバックを経由して返す。
    match expected {
        None => Err(TransactionError::Workflow(BatchExit::Preview(impact))),
        Some(displayed) if displayed == impact => Ok(impact),
        Some(_) => Err(fail(WorkflowFailure::Conflict)),
    }
}
