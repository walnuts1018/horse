use async_graphql::{Context, ID, InputObject, Interface, Result, SimpleObject, Union};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bookkeeping_application::{
    settlement_query::{
        GetSettlementQuery, PendingSettlementQueryPreview, SettlementActuals as QueryActuals,
        SettlementEvidence as QueryEvidence, SettlementQueryLine,
    },
    workflow_failure::WorkflowFailure,
};
use bookkeeping_domain::close_period::ClosePeriodError;
use chrono::{DateTime as ChronoDateTime, Utc};
use cross_context_application::settlement_workflow::{
    CloseSettlementCommand, SettlementQueryFailure, SettlementWorkflow,
};
use uuid::Uuid;

use crate::{DateTime, Long, MutationErrorCode, ledger_entry::LoanBalance, pagination::PageInfo};

#[derive(Clone, Debug, InputObject)]
pub struct ClosePeriodInput {
    household_id: ID,
    period: super::policy_mutations::YearMonth,
    expected_revision: i32,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct ClosePeriodSuccess {
    result: Settlement,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct ClosePeriodUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum ClosePeriodResult {
    Success(ClosePeriodSuccess),
    UserError(ClosePeriodUserError),
}

#[derive(Clone, Debug, SimpleObject)]
pub struct OpenSettlement {
    pub(crate) id: ID,
    household_id: ID,
    period: super::policy_mutations::YearMonth,
    revision: i32,
    lines: Vec<SettlementLine>,
    pending_preview: PendingSettlementPreview,
    actuals: SettlementActuals,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct PendingSettlementPreview {
    lines: Vec<SettlementLine>,
    differences: Vec<SettlementDifference>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SettlementDifference {
    member_id: ID,
    amount_due_difference_yen: Long,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct ClosedSettlement {
    pub(crate) id: ID,
    household_id: ID,
    period: super::policy_mutations::YearMonth,
    revision: i32,
    lines: Vec<SettlementLine>,
    created_at: DateTime,
    actuals: SettlementActuals,
}

#[allow(clippy::duplicated_attributes)]
#[derive(Clone, Debug, Interface)]
#[graphql(
    field(name = "id", ty = "&ID"),
    field(name = "household_id", ty = "&ID"),
    field(name = "period", ty = "&super::policy_mutations::YearMonth"),
    field(name = "revision", ty = "&i32"),
    field(name = "lines", ty = "&Vec<SettlementLine>"),
    field(name = "actuals", ty = "&SettlementActuals")
)]
pub enum Settlement {
    OpenSettlement(OpenSettlement),
    ClosedSettlement(ClosedSettlement),
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SettlementLine {
    member_id: ID,
    member_name: String,
    scheduled_yen: Long,
    paid_yen: Long,
    carry_yen: Long,
    prior_balance_yen: Long,
    monthly_adjustment_yen: Long,
    advance_credit_yen: Long,
    amount_due_yen: Long,
    evidence: Vec<SettlementEvidence>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SettlementActuals {
    members: Vec<SettlementMemberActuals>,
    shared_deposits_yen: Long,
    shared_expenses_yen: Long,
    shared_carry_yen: Long,
    unknown_payer_yen: Long,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SettlementMemberActuals {
    member_id: ID,
    member_name: String,
    personal_payments_yen: Long,
    shared_deposits_yen: Long,
    cost_share_yen: Long,
    settled_yen: Long,
    prior_net_yen: Long,
    net_yen: Long,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SettlementEvidence {
    kind: String,
    label: String,
    amount_yen: Long,
    source_id: ID,
    purchase_id: Option<ID>,
    occurred_at: Option<DateTime>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct LoanBalanceEdge {
    cursor: String,
    node: LoanBalance,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct LoanBalanceConnection {
    edges: Vec<LoanBalanceEdge>,
    page_info: PageInfo,
    total_count: i32,
}

pub async fn close_period(ctx: &Context<'_>, input: ClosePeriodInput) -> Result<ClosePeriodResult> {
    let actor = crate::actor(ctx)?;
    let household_id = crate::decode_household_id(&input.household_id)?;
    let expected_revision = match u64::try_from(input.expected_revision) {
        Ok(value) => value,
        Err(_) => return Ok(ClosePeriodResult::UserError(bad_input())),
    };
    let workflow = ctx.data::<std::sync::Arc<dyn SettlementWorkflow>>()?;
    match workflow
        .close(CloseSettlementCommand {
            household_id,
            actor_id: actor.0,
            period: input.period.as_str().to_owned(),
            expected_revision,
        })
        .await
    {
        Ok(result) => {
            let result = map_settlement_result(result)?;
            Ok(ClosePeriodResult::Success(ClosePeriodSuccess { result }))
        }
        Err(WorkflowFailure::Decision(error)) => match error {
            ClosePeriodError::RevisionMismatch { .. } => Ok(ClosePeriodResult::UserError(
                user_error(MutationErrorCode::Conflict),
            )),
            ClosePeriodError::DraftPurchasesExist => {
                Ok(ClosePeriodResult::UserError(ClosePeriodUserError {
                    code: MutationErrorCode::Conflict,
                    message: "未確定の購入があるため締められません。".to_owned(),
                }))
            }
            ClosePeriodError::InvalidPeriod => Ok(ClosePeriodResult::UserError(bad_input())),
            error => Err(crate::internal_error(error)),
        },
        Err(WorkflowFailure::Conflict) => Ok(ClosePeriodResult::UserError(user_error(
            MutationErrorCode::Conflict,
        ))),
        Err(WorkflowFailure::NotFound) => Ok(ClosePeriodResult::UserError(user_error(
            MutationErrorCode::NotFound,
        ))),
        Err(WorkflowFailure::Infrastructure(error)) => Err(crate::internal_error(error)),
    }
}

/// 指定期間の精算を返す。存在しない場合は`Ok(None)`とし、呼び出し元がGraphQLのエラー形を決める。
pub async fn settlement(
    ctx: &Context<'_>,
    household_id: ID,
    period: super::policy_mutations::YearMonth,
) -> Result<Option<Settlement>> {
    let actor = crate::actor(ctx)?;
    let household_id = crate::decode_household_id(&household_id)?;
    let workflow = ctx.data::<std::sync::Arc<dyn SettlementWorkflow>>()?;
    let result = match workflow
        .get(
            actor.0,
            GetSettlementQuery {
                household_id: household_id.to_string(),
                period: period.as_str().to_owned(),
            },
        )
        .await
    {
        Ok(result) => result,
        Err(SettlementQueryFailure::NotFound) => return Ok(None),
        Err(SettlementQueryFailure::Infrastructure(error)) => {
            return Err(crate::internal_error(error));
        }
    };
    map_settlement_result(result).map(Some)
}

pub(crate) async fn load_settlements_for_nodes(
    workflow: &dyn SettlementWorkflow,
    requested: &[(Uuid, String)],
) -> Result<std::collections::HashMap<(Uuid, String), Settlement>> {
    if requested.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let queries = requested
        .iter()
        .map(|(household_id, period)| GetSettlementQuery {
            household_id: household_id.to_string(),
            period: period.clone(),
        })
        .collect::<Vec<_>>();
    let values = workflow
        .get_many(queries)
        .await
        .map_err(crate::internal_error)?;
    values
        .into_iter()
        .map(|result| {
            let household_id =
                Uuid::parse_str(&result.household_id).map_err(crate::internal_error)?;
            let period = result.period.clone();
            let settlement = map_settlement_result(result)?;
            Ok(((household_id, period), settlement))
        })
        .collect()
}

fn map_actuals(actuals: QueryActuals) -> Result<SettlementActuals> {
    let current = actuals.current;
    let cumulative = actuals.cumulative;
    let mut members = actuals.member_names;
    for id in cumulative.members.keys() {
        members.entry(id.clone()).or_default();
    }
    Ok(SettlementActuals {
        members: members
            .into_iter()
            .map(|(member_id, member_name)| {
                let month = current.members.get(&member_id).cloned().unwrap_or_default();
                let cumulative = cumulative
                    .members
                    .get(&member_id)
                    .cloned()
                    .unwrap_or_default();
                let prior_net_yen = cumulative
                    .net_yen
                    .checked_sub(month.net_yen)
                    .ok_or_else(|| crate::internal_error("settlement amount out of range"))?;
                Ok(SettlementMemberActuals {
                    member_id: encode_uuid_node(
                        "Member",
                        Uuid::parse_str(&member_id).map_err(crate::internal_error)?,
                    )?,
                    member_name,
                    personal_payments_yen: Long(month.personal_payments_yen),
                    shared_deposits_yen: Long(month.shared_deposits_yen),
                    cost_share_yen: Long(month.cost_share_yen),
                    settled_yen: Long(month.settled_yen),
                    prior_net_yen: Long(prior_net_yen),
                    net_yen: Long(cumulative.net_yen),
                })
            })
            .collect::<Result<_>>()?,
        shared_deposits_yen: Long(current.shared_deposits_yen),
        shared_expenses_yen: Long(current.shared_expenses_yen),
        shared_carry_yen: Long(cumulative.shared_carry_yen),
        unknown_payer_yen: Long(cumulative.unknown_payer_yen),
    })
}

fn map_settlement_result(
    result: bookkeeping_application::settlement_query::SettlementQueryResult,
) -> Result<Settlement> {
    let household_id = Uuid::parse_str(&result.household_id).map_err(crate::internal_error)?;
    let period_value = result.period.clone();
    let household_node_id = encode_uuid_node("Household", household_id)?;
    let settlement_id = encode_settlement_id(household_id, &period_value);
    let lines = map_settlement_lines(result.lines, &result.evidence)?;
    let actuals = map_actuals(result.actuals)?;
    let revision = i32::try_from(result.revision).map_err(crate::internal_error)?;
    let period = super::policy_mutations::YearMonth::from_naive_date(
        chrono::NaiveDate::parse_from_str(&format!("{}-01", period_value), "%Y-%m-%d")
            .map_err(crate::internal_error)?,
    );
    match result.status.as_str() {
        "OPEN" => {
            Ok(Settlement::OpenSettlement(OpenSettlement {
                id: ID(settlement_id),
                household_id: household_node_id.clone(),
                period,
                revision,
                lines,
                actuals,
                pending_preview: map_pending_preview(result.pending_preview.ok_or_else(|| {
                    crate::internal_error("open settlement has no pending preview")
                })?)?,
            }))
        }
        "CLOSED" => {
            let micros = result
                .created_at_micros
                .ok_or_else(|| crate::internal_error("closed settlement has no creation time"))?;
            Ok(Settlement::ClosedSettlement(ClosedSettlement {
                id: ID(settlement_id),
                household_id: household_node_id,
                period,
                revision,
                lines,
                actuals,
                created_at: datetime_from_micros(micros)?,
            }))
        }
        _ => Err(crate::internal_error("unknown settlement status")),
    }
}

fn map_settlement_lines(
    query_lines: Vec<SettlementQueryLine>,
    all_evidence: &[QueryEvidence],
) -> Result<Vec<SettlementLine>> {
    let mut lines = Vec::with_capacity(query_lines.len());
    for line in query_lines {
        let member_id = Uuid::parse_str(&line.member_id).map_err(crate::internal_error)?;
        let evidence = all_evidence
            .iter()
            .filter(|evidence| evidence.member_id == line.member_id)
            .map(|evidence| {
                Ok(SettlementEvidence {
                    kind: evidence.kind.clone(),
                    label: evidence.label.clone(),
                    amount_yen: Long(evidence.amount_yen),
                    source_id: ID(evidence.source_id.clone()),
                    purchase_id: evidence
                        .purchase_id
                        .as_deref()
                        .map(|id| Uuid::parse_str(id).map_err(crate::internal_error))
                        .transpose()?
                        .map(|id| encode_uuid_node("Purchase", id))
                        .transpose()?,
                    occurred_at: evidence
                        .occurred_at_micros
                        .map(datetime_from_micros)
                        .transpose()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        lines.push(SettlementLine {
            member_id: encode_uuid_node("Member", member_id)?,
            member_name: line.member_name,
            scheduled_yen: Long(line.scheduled_yen),
            paid_yen: Long(line.paid_yen),
            carry_yen: Long(line.carry_yen),
            prior_balance_yen: Long(line.carry_yen),
            monthly_adjustment_yen: Long(line.monthly_adjustment_yen),
            advance_credit_yen: Long(line.advance_credit_yen),
            amount_due_yen: Long(line.amount_due_yen),
            evidence,
        });
    }
    Ok(lines)
}

fn map_pending_preview(preview: PendingSettlementQueryPreview) -> Result<PendingSettlementPreview> {
    let lines = map_settlement_lines(preview.lines, &preview.evidence)?;
    let differences = preview
        .difference_yen_by_member
        .into_iter()
        .map(|(member_id, amount)| {
            let member_id = Uuid::parse_str(&member_id).map_err(crate::internal_error)?;
            Ok(SettlementDifference {
                member_id: encode_uuid_node("Member", member_id)?,
                amount_due_difference_yen: Long(amount),
            })
        })
        .collect::<Result<_>>()?;
    Ok(PendingSettlementPreview { lines, differences })
}

pub async fn loan_balances(
    ctx: &Context<'_>,
    household_id: ID,
    after: Option<String>,
    before: Option<String>,
    first: Option<i32>,
    last: Option<i32>,
) -> Result<LoanBalanceConnection> {
    let actor = crate::actor(ctx)?;
    let household_id = crate::decode_household_id(&household_id)?;
    let workflow = ctx.data::<std::sync::Arc<dyn SettlementWorkflow>>()?;
    let rows = workflow
        .loan_balances(actor.0, household_id)
        .await
        .map_err(map_query_failure)?;
    let (size, backwards) = match (first, last) {
        (Some(size), None) if (1..=100).contains(&size) => (size as usize, false),
        (None, Some(size)) if (1..=100).contains(&size) => (size as usize, true),
        (None, None) => (50, false),
        _ => return Err(async_graphql::Error::new("provide either first or last")),
    };
    let total_count = i32::try_from(rows.len()).map_err(crate::internal_error)?;
    let after_id = decode_loan_cursor(after.as_deref())?;
    let before_id = decode_loan_cursor(before.as_deref())?;
    let after_position = after_id
        .map(|id| {
            rows.iter()
                .position(|row| row.id == id)
                .ok_or_else(|| async_graphql::Error::new("cursor not found"))
        })
        .transpose()?;
    let before_position = before_id
        .map(|id| {
            rows.iter()
                .position(|row| row.id == id)
                .ok_or_else(|| async_graphql::Error::new("cursor not found"))
        })
        .transpose()?;
    let start = after_position.map_or(0, |position| position + 1);
    let end = before_position.unwrap_or(rows.len());
    let page_rows = if start < end {
        &rows[start..end]
    } else {
        &rows[0..0]
    };
    let has_more = page_rows.len() > size;
    let page_rows = if backwards {
        &page_rows[page_rows.len().saturating_sub(size)..]
    } else {
        &page_rows[..page_rows.len().min(size)]
    };
    let has_previous_page = start > 0 || backwards && has_more;
    let has_next_page = end < rows.len() || !backwards && has_more;
    let edges = page_rows
        .iter()
        .map(|row| {
            Ok(LoanBalanceEdge {
                cursor: encode_loan_cursor(row.id),
                node: LoanBalance {
                    id: encode_uuid_node("LoanBalance", row.id)?,
                    lender_member_id: encode_uuid_node("Member", row.lender_member_id)?,
                    borrower_member_id: encode_uuid_node("Member", row.borrower_member_id)?,
                    principal_yen: Long(row.principal_yen),
                    repaid_yen: Long(row.repaid_yen),
                    balance_yen: Long(row.balance_yen),
                    created_at: row.created_at.into(),
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let start_cursor = edges.first().map(|edge| edge.cursor.clone());
    let end_cursor = edges.last().map(|edge| edge.cursor.clone());
    Ok(LoanBalanceConnection {
        edges,
        page_info: PageInfo {
            has_next_page,
            has_previous_page,
            start_cursor,
            end_cursor,
        },
        total_count,
    })
}

fn map_query_failure(error: SettlementQueryFailure) -> async_graphql::Error {
    match error {
        SettlementQueryFailure::NotFound => async_graphql::Error::new("not found"),
        SettlementQueryFailure::Infrastructure(error) => crate::internal_error(error),
    }
}

fn encode_uuid_node(kind: &str, id: Uuid) -> Result<ID> {
    let mut payload = format!("{kind}:").into_bytes();
    payload.extend_from_slice(id.as_bytes());
    Ok(ID(URL_SAFE_NO_PAD.encode(payload)))
}

fn encode_settlement_id(household_id: Uuid, period: &str) -> String {
    URL_SAFE_NO_PAD.encode(format!("Settlement:{household_id}:{period}"))
}

fn encode_loan_cursor(id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(format!("LoanBalance:{id}"))
}

fn decode_loan_cursor(cursor: Option<&str>) -> Result<Option<Uuid>> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    if cursor.is_empty() {
        return Ok(None);
    }
    let decoded = URL_SAFE_NO_PAD
        .decode(cursor)
        .map_err(|_| async_graphql::Error::new("invalid loan cursor"))?;
    let value = std::str::from_utf8(&decoded)
        .map_err(|_| async_graphql::Error::new("invalid loan cursor"))?;
    let Some(id) = value.strip_prefix("LoanBalance:") else {
        return Err(async_graphql::Error::new("invalid loan cursor"));
    };
    Uuid::parse_str(id)
        .map(Some)
        .map_err(|_| async_graphql::Error::new("invalid loan cursor"))
}

fn datetime_from_micros(value: i64) -> Result<DateTime> {
    let instant = ChronoDateTime::<Utc>::from_timestamp_micros(value)
        .ok_or_else(|| crate::internal_error("timestamp out of range"))?;
    Ok(instant.into())
}

fn bad_input() -> ClosePeriodUserError {
    user_error(MutationErrorCode::BadInput)
}

fn user_error(code: MutationErrorCode) -> ClosePeriodUserError {
    let message = match code {
        MutationErrorCode::BadInput => "入力を確認してください。",
        MutationErrorCode::Conflict => "最新の状態を読み込んでから再試行してください。",
        MutationErrorCode::NotFound => "対象が見つかりません。",
    };
    ClosePeriodUserError {
        code,
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
    use bookkeeping_application::settlement_query::SettlementQueryResult;
    use serde_json::json;

    use super::*;

    struct Query {
        open: Settlement,
        closed: Settlement,
    }

    #[Object]
    impl Query {
        async fn open(&self) -> Settlement {
            self.open.clone()
        }

        async fn closed(&self) -> Settlement {
            self.closed.clone()
        }
    }

    #[tokio::test]
    async fn graphql_exposes_only_open_settlement_pending_preview_with_its_own_evidence() {
        let member = Uuid::from_u128(2).to_string();
        let base_line = SettlementQueryLine {
            member_id: member.clone(),
            member_name: "Member".to_owned(),
            scheduled_yen: 0,
            paid_yen: 0,
            carry_yen: 0,
            monthly_adjustment_yen: 100,
            advance_credit_yen: 0,
            amount_due_yen: 100,
        };
        let confirmed_evidence = QueryEvidence {
            member_id: member.clone(),
            kind: "PURCHASE".to_owned(),
            label: "Confirmed purchase".to_owned(),
            amount_yen: 100,
            source_id: "confirmed".to_owned(),
            purchase_id: None,
            occurred_at_micros: None,
        };
        let base = SettlementQueryResult {
            household_id: Uuid::from_u128(1).to_string(),
            period: "2026-12".to_owned(),
            status: "OPEN".to_owned(),
            revision: 0,
            created_at_micros: None,
            lines: vec![base_line.clone()],
            evidence: vec![confirmed_evidence.clone()],
            pending_preview: None,
            actuals: Default::default(),
        };
        let open = map_settlement_result(SettlementQueryResult {
            pending_preview: Some(PendingSettlementQueryPreview {
                lines: vec![SettlementQueryLine {
                    amount_due_yen: 150,
                    ..base_line
                }],
                evidence: vec![
                    confirmed_evidence.clone(),
                    QueryEvidence {
                        amount_yen: 50,
                        source_id: "pending".to_owned(),
                        label: "Pending purchase".to_owned(),
                        ..confirmed_evidence
                    },
                ],
                difference_yen_by_member: BTreeMap::from([(member, 50)]),
            }),
            ..base.clone()
        })
        .unwrap();
        let closed = map_settlement_result(SettlementQueryResult {
            status: "CLOSED".to_owned(),
            revision: 4,
            created_at_micros: Some(1),
            ..base
        })
        .unwrap();
        let schema = Schema::new(Query { open, closed }, EmptyMutation, EmptySubscription);
        let response = schema
            .execute(
                "{
                    open {
                        __typename
                        lines { amountDueYen evidence { label } }
                        ... on OpenSettlement {
                            pendingPreview {
                                lines { amountDueYen evidence { label } }
                                differences { amountDueDifferenceYen }
                            }
                        }
                    }
                    closed {
                        __typename
                        revision
                        lines { amountDueYen }
                        ... on OpenSettlement { pendingPreview { differences { amountDueDifferenceYen } } }
                    }
                }",
            )
            .await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(
            response.data.into_json().unwrap(),
            json!({
                "open": {
                    "__typename": "OpenSettlement",
                    "lines": [{
                        "amountDueYen": 100,
                        "evidence": [{"label": "Confirmed purchase"}]
                    }],
                    "pendingPreview": {
                        "lines": [{
                            "amountDueYen": 150,
                            "evidence": [
                                {"label": "Confirmed purchase"},
                                {"label": "Pending purchase"}
                            ]
                        }],
                        "differences": [{"amountDueDifferenceYen": 50}]
                    }
                },
                "closed": {"__typename": "ClosedSettlement", "revision": 4, "lines": [{"amountDueYen": 100}]}
            })
        );
    }
}
