use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use bookkeeping_application::{
    purchase_mutations::{
        BatchReviewCommand, BatchReviewImpact, BatchReviewLine, PurchaseMutationHandler,
        ReviewPurchaseCommand, ReviewPurchaseDecision,
    },
    workflow_failure::WorkflowFailure,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    Long, MutationErrorCode,
    node_id::{decode_uuid, encode_uuid},
    purchase_mutations::ReviewPurchaseUserError,
};

#[derive(InputObject)]
pub struct BatchReviewInput {
    household_id: ID,
    request_id: String,
    purchases: Vec<BatchReviewPurchaseInput>,
    expected: Option<BatchReviewExpectedInput>,
}

#[derive(InputObject)]
struct BatchReviewPurchaseInput {
    purchase_id: ID,
    expected_revision: i32,
}

#[derive(InputObject)]
struct BatchReviewExpectedInput {
    count: i32,
    total_yen: Long,
    shared_before_yen: Long,
    shared_after_yen: Long,
    lines: Vec<BatchReviewExpectedLineInput>,
}

#[derive(InputObject)]
struct BatchReviewExpectedLineInput {
    member_id: ID,
    before_yen: Long,
    after_yen: Long,
}

#[derive(SimpleObject)]
pub struct BatchReviewSuccess {
    count: i32,
    total_yen: Long,
    shared_before_yen: Long,
    shared_after_yen: Long,
    lines: Vec<BatchReviewSettlementLine>,
}

#[derive(SimpleObject)]
struct BatchReviewSettlementLine {
    member_id: ID,
    before_yen: Long,
    after_yen: Long,
}

#[derive(Union)]
pub enum BatchReviewResult {
    Success(BatchReviewSuccess),
    UserError(ReviewPurchaseUserError),
}

fn user_error(code: MutationErrorCode, message: &str) -> BatchReviewResult {
    BatchReviewResult::UserError(ReviewPurchaseUserError {
        code,
        message: message.to_string(),
    })
}

pub async fn confirm_batch(
    ctx: &Context<'_>,
    input: BatchReviewInput,
) -> Result<BatchReviewResult> {
    let actor = crate::actor(ctx)?;
    let Ok(household_id) = decode_uuid(input.household_id.as_str(), "Household") else {
        return Ok(user_error(
            MutationErrorCode::NotFound,
            "家計簿が見つかりません。",
        ));
    };
    let invalid = || {
        user_error(
            MutationErrorCode::BadInput,
            "対象の取引を確認してください。",
        )
    };
    let Ok(request_id) = Uuid::parse_str(&input.request_id) else {
        return Ok(invalid());
    };
    if !(2..=100).contains(&input.purchases.len()) {
        return Ok(invalid());
    }
    let mut purchase_versions = Vec::with_capacity(input.purchases.len());
    for row in input.purchases {
        let Ok(id) = decode_uuid(row.purchase_id.as_str(), "Purchase") else {
            return Ok(invalid());
        };
        if !(1..i32::MAX).contains(&row.expected_revision) {
            return Ok(invalid());
        }
        purchase_versions.push((id, row.expected_revision));
    }
    purchase_versions.sort_unstable_by_key(|(id, _)| *id);
    let expected = if let Some(value) = input.expected {
        if usize::try_from(value.count) != Ok(purchase_versions.len()) {
            return Ok(invalid());
        }
        let mut lines = Vec::with_capacity(value.lines.len());
        for line in value.lines {
            let Ok(member_id) = decode_uuid(line.member_id.as_str(), "Member") else {
                return Ok(invalid());
            };
            lines.push(BatchReviewLine {
                member_id: member_id.to_string(),
                before_yen: line.before_yen.0,
                after_yen: line.after_yen.0,
            });
        }
        lines.sort_unstable_by(|left, right| left.member_id.cmp(&right.member_id));
        Some(BatchReviewImpact {
            count: purchase_versions.len(),
            total_yen: value.total_yen.0,
            shared_before_yen: value.shared_before_yen.0,
            shared_after_yen: value.shared_after_yen.0,
            lines,
        })
    } else {
        None
    };
    let fingerprint = Sha256::digest(
        serde_json::to_vec(&(
            actor.0.to_string(),
            household_id.to_string(),
            request_id.to_string(),
            purchase_versions
                .iter()
                .map(|(id, rev)| (id.to_string(), *rev))
                .collect::<Vec<_>>(),
            expected.as_ref().map(|total| {
                (
                    total.total_yen,
                    total.shared_before_yen,
                    total.shared_after_yen,
                    total
                        .lines
                        .iter()
                        .map(|line| (&line.member_id, line.before_yen, line.after_yen))
                        .collect::<Vec<_>>(),
                )
            }),
        ))
        .map_err(crate::internal_error)?,
    )
    .into();
    let purchases = purchase_versions
        .into_iter()
        .map(|(purchase_id, revision)| ReviewPurchaseCommand {
            actor_id: actor.0,
            purchase_id,
            expected_revision: i64::from(revision),
            decision: ReviewPurchaseDecision::Confirm {
                confirm_unknown_payment: false,
            },
            payer: None,
            idempotency_key: format!("batch:{request_id}:{purchase_id}"),
            request_fingerprint: fingerprint,
        })
        .collect();
    let handler = ctx.data::<std::sync::Arc<dyn PurchaseMutationHandler>>()?;
    Ok(
        match handler
            .confirm_purchase_batch(BatchReviewCommand {
                household_id,
                actor_id: actor.0,
                purchases,
                expected,
            })
            .await
        {
            Ok(result) => BatchReviewResult::Success(BatchReviewSuccess {
                count: i32::try_from(result.count).map_err(crate::internal_error)?,
                total_yen: Long(result.total_yen),
                shared_before_yen: Long(result.shared_before_yen),
                shared_after_yen: Long(result.shared_after_yen),
                lines: result
                    .lines
                    .into_iter()
                    .map(|line| {
                        let member_id =
                            Uuid::parse_str(&line.member_id).map_err(crate::internal_error)?;
                        Ok(BatchReviewSettlementLine {
                            member_id: encode_uuid("Member", member_id),
                            before_yen: Long(line.before_yen),
                            after_yen: Long(line.after_yen),
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
            }),
            Err(WorkflowFailure::Conflict) => user_error(
                MutationErrorCode::Conflict,
                "金額または取引が更新されました。もう一度見積もってください。",
            ),
            Err(WorkflowFailure::Decision(_)) => user_error(
                MutationErrorCode::BadInput,
                "確定できない取引が含まれています。1件ずつ確認してください。",
            ),
            Err(WorkflowFailure::NotFound) => {
                user_error(MutationErrorCode::NotFound, "対象の取引が見つかりません。")
            }
            Err(WorkflowFailure::Infrastructure(error)) => {
                return Err(crate::internal_error(error));
            }
        },
    )
}
