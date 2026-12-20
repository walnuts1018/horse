use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use cross_context_postgres::purchase_merge::{
    self, MergeCommand, MergeError, MergeOutcome, MergePreview, PurchaseVersion,
};
use horse_graphql_api::node_id::{NodeKind, decode, encode};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::HouseholdContext;
use crate::{ApiState, SessionPrincipal};

const PREVIEW: &str = "preview_purchase_merge";
const APPLY: &str = "merge_purchases";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct VersionInput {
    purchase_id: String,
    revision: i64,
}

impl From<PurchaseVersion> for VersionInput {
    fn from(value: PurchaseVersion) -> Self {
        Self {
            purchase_id: encode(NodeKind::Purchase, value.purchase_id).0,
            revision: value.revision,
        }
    }
}

impl TryFrom<VersionInput> for PurchaseVersion {
    type Error = MergeError;

    fn try_from(value: VersionInput) -> Result<Self, Self::Error> {
        Ok(Self {
            purchase_id: node_uuid(&value.purchase_id, NodeKind::Purchase)?,
            revision: value.revision,
        })
    }
}

fn node_uuid(value: &str, kind: NodeKind) -> Result<Uuid, MergeError> {
    if value.len() > 128 {
        return Err(MergeError::InvalidSelection);
    }
    decode(value, kind)
        .or_else(|_| Uuid::parse_str(value))
        .map_err(|_| MergeError::InvalidSelection)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    household_id: String,
    destination: VersionInput,
    sources: Vec<VersionInput>,
    occurred_at: Option<DateTime<Utc>>,
}

impl Selection {
    fn household_id(&self) -> Result<Uuid, MergeError> {
        node_uuid(&self.household_id, NodeKind::Household)
    }

    fn command(self, actor_id: Uuid) -> Result<MergeCommand, MergeError> {
        if !(1..=49).contains(&self.sources.len()) {
            return Err(MergeError::InvalidSelection);
        }
        let mut sources = self
            .sources
            .into_iter()
            .map(PurchaseVersion::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        sources.sort_unstable_by_key(|value| value.purchase_id);
        Ok(MergeCommand {
            household_id: node_uuid(&self.household_id, NodeKind::Household)?,
            actor_id,
            destination: self.destination.try_into()?,
            sources,
            occurred_at: self.occurred_at,
        })
    }
}

impl From<MergeCommand> for Selection {
    fn from(command: MergeCommand) -> Self {
        Self {
            household_id: command.household_id.to_string(),
            destination: command.destination.into(),
            sources: command.sources.into_iter().map(Into::into).collect(),
            occurred_at: command.occurred_at,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PreviewProof {
    occurred_at: DateTime<Utc>,
    date_precision: String,
    total_yen: i64,
    member_amounts: BTreeMap<String, i64>,
    item_count: i64,
    affected_proposal_ids: Vec<Uuid>,
    evidence_count: usize,
    evidence_fingerprint: String,
}

impl From<MergePreview> for PreviewProof {
    fn from(value: MergePreview) -> Self {
        Self {
            occurred_at: value.occurred_at,
            date_precision: value.date_precision,
            total_yen: value.total_yen,
            member_amounts: value
                .member_amounts
                .into_iter()
                .map(|(id, amount)| (encode(NodeKind::Member, id).0, amount))
                .collect(),
            item_count: value.item_count,
            affected_proposal_ids: value.affected_proposal_ids,
            evidence_count: value.evidence_count,
            evidence_fingerprint: value.evidence_fingerprint,
        }
    }
}

impl PreviewProof {
    fn expected(self, command: &MergeCommand) -> Result<MergePreview, MergeError> {
        let mut member_amounts = BTreeMap::new();
        for (id, amount) in self.member_amounts {
            if member_amounts
                .insert(node_uuid(&id, NodeKind::Member)?, amount)
                .is_some()
            {
                return Err(MergeError::InvalidSelection);
            }
        }
        Ok(MergePreview {
            destination: command.destination,
            sources: command.sources.clone(),
            occurred_at: self.occurred_at,
            date_precision: self.date_precision,
            total_yen: self.total_yen,
            member_amounts,
            item_count: self.item_count,
            affected_proposal_ids: self.affected_proposal_ids,
            evidence_count: self.evidence_count,
            evidence_fingerprint: self.evidence_fingerprint,
        })
    }

    fn summary(&self, selection: &Selection) -> String {
        format!(
            "Merge {} confirmed purchases into {} (revision {}). Total: JPY {}. Items: {}. Allocation and settlement amounts do not change. {} existing correction suggestions will no longer apply.",
            selection.sources.len() + 1,
            selection.destination.purchase_id,
            selection.destination.revision,
            self.total_yen,
            self.item_count,
            self.affected_proposal_ids.len()
        )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Execution {
    selection: Selection,
    expected: PreviewProof,
    idempotency_key: String,
    summary: String,
}

#[derive(Serialize)]
struct PreviewTotals {
    purchase_count: usize,
    item_count: i64,
    total_yen: i64,
}

#[derive(Serialize)]
struct PreviewResult {
    settlement_changes: bool,
    affected_proposal_count: usize,
    before: PreviewTotals,
    after: PreviewTotals,
    execution_arguments: Execution,
}

impl From<Execution> for PreviewResult {
    fn from(execution: Execution) -> Self {
        let totals = |purchase_count| PreviewTotals {
            purchase_count,
            item_count: execution.expected.item_count,
            total_yen: execution.expected.total_yen,
        };
        Self {
            settlement_changes: false,
            affected_proposal_count: execution.expected.affected_proposal_ids.len(),
            before: totals(execution.selection.sources.len() + 1),
            after: totals(1),
            execution_arguments: execution,
        }
    }
}

async fn preview(
    pool: &PgPool,
    actor_id: Uuid,
    selection: Selection,
) -> Result<PreviewResult, MergeError> {
    let command = selection.command(actor_id)?;
    let expected = PreviewProof::from(purchase_merge::preview(pool, command.clone()).await?);
    let selection = Selection::from(command);
    let summary = expected.summary(&selection);
    let execution = Execution {
        selection,
        expected,
        idempotency_key: Uuid::now_v7().to_string(),
        summary,
    };
    Ok(execution.into())
}

async fn apply(
    pool: &PgPool,
    actor_id: Uuid,
    execution: Execution,
) -> Result<MergeOutcome, MergeError> {
    if execution.summary != execution.expected.summary(&execution.selection) {
        return Err(MergeError::Changed);
    }
    let command = execution.selection.command(actor_id)?;
    let expected = execution.expected.expected(&command)?;
    purchase_merge::apply(pool, command, expected, execution.idempotency_key).await
}

fn result_json(result: MergeOutcome) -> Value {
    json!({
        "operation_id": result.operation_id,
        "purchase_id": encode(NodeKind::Purchase, result.destination_id).0,
        "revision": result.revision,
    })
}

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    let target = json!({
        "type":"object", "additionalProperties":false, "required":["purchase_id","revision"],
        "properties":{"purchase_id":{"type":"string","maxLength":128},"revision":{"type":"integer","minimum":1}}
    });
    let selection = json!({
        "type":"object", "additionalProperties":false, "required":["household_id","destination","sources"],
        "properties":{
            "household_id":{"type":"string","maxLength":128},
            "destination":target.clone(),
            "sources":{"type":"array","minItems":1,"maxItems":49,"items":target},
            "occurred_at":{"type":["string","null"],"format":"date-time"}
        }
    });
    [PREVIEW, APPLY].into_iter().map(move |name| {
        let is_preview = name == PREVIEW;
        let (description, schema) = if is_preview {
            (
                "Preview a merge of 2 to 50 confirmed purchases representing one checkout. Same household, merchant, Tokyo calendar date, and known payer are required. Existing financial adjustments and conflicting evidence links are not merged. The preview shows purchase count, item count and total before and after, whether settlement changes, and how many correction suggestions will leave the review queue. Show the preview to the user before applying.",
                selection.clone(),
            )
        } else {
            (
                "Merge confirmed purchases without changing settlement or member allocations. Require explicit approval in the MCP client, then copy execution_arguments from preview_purchase_merge exactly. The server compares all purchase revisions, amounts, evidence and affected correction suggestions again before applying.",
                json!({
                    "type":"object","additionalProperties":false,
                    "required":["selection","expected","idempotency_key","summary"],
                    "properties":{
                        "selection":selection.clone(),
                        "expected":{"type":"object","description":"Copy the complete expected object from execution_arguments."},
                        "idempotency_key":{"type":"string","maxLength":200},
                        "summary":{"type":"string","description":"Show and copy the summary from execution_arguments."}
                    }
                }),
            )
        };
        Tool::new(name, description, Arc::new(schema.as_object().expect("object schema").clone()))
            .with_annotations(ToolAnnotations::new().read_only(is_preview).destructive(!is_preview).idempotent(!is_preview).open_world(false))
            .with_meta(MetaObject(Map::from_iter([("securitySchemes".into(), json!([{"type":"oauth2","scopes":[]}]))])))
    })
}

pub(super) fn contains(name: &str) -> bool {
    [PREVIEW, APPLY].contains(&name)
}

fn member(households: &[HouseholdContext], household_id: Uuid) -> Result<Uuid, ErrorData> {
    households
        .iter()
        .find(|entry| entry.household_id == household_id)
        .map(|entry| entry.actor_id)
        .ok_or_else(|| tool_error(MergeError::NotFound))
}

#[derive(Serialize)]
struct McpPreviewResult {
    operation: &'static str,
    #[serde(flatten)]
    preview: PreviewResult,
}

pub(super) async fn execute(
    pool: &PgPool,
    households: &[HouseholdContext],
    name: &str,
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input = Value::Object(args.unwrap_or_default());
    let output = if name == PREVIEW {
        let input: Selection =
            serde_json::from_value(input).map_err(|_| tool_error(MergeError::InvalidSelection))?;
        let actor_id = member(households, input.household_id().map_err(tool_error)?)?;
        let view = preview(pool, actor_id, input).await.map_err(tool_error)?;
        json!(McpPreviewResult {
            operation: APPLY,
            preview: view,
        })
    } else {
        let input: Execution =
            serde_json::from_value(input).map_err(|_| tool_error(MergeError::InvalidSelection))?;
        let actor_id = member(
            households,
            input.selection.household_id().map_err(tool_error)?,
        )?;
        result_json(apply(pool, actor_id, input).await.map_err(tool_error)?)
    };
    Ok(CallToolResult::structured(output))
}

pub(crate) async fn http_preview(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Json(selection): Json<Selection>,
) -> Response {
    match preview(&state.pool, actor.member_id, selection).await {
        Ok(value) => ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response(),
        Err(error) => http_error(error),
    }
}

pub(crate) async fn http_apply(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Json(execution): Json<Execution>,
) -> Response {
    match apply(&state.pool, actor.member_id, execution).await {
        Ok(value) => (
            [(header::CACHE_CONTROL, "no-store")],
            Json(result_json(value)),
        )
            .into_response(),
        Err(error) => http_error(error),
    }
}

fn error_details(error: MergeError) -> (&'static str, &'static str, &'static str) {
    match error {
        MergeError::InvalidSelection => (
            "INVALID_SELECTION",
            "Select 2 to 50 distinct confirmed purchases.",
            "統合する確定済みの会計を2〜50件選んでください。",
        ),
        MergeError::NotFound => (
            "PURCHASE_UNAVAILABLE",
            "The selected purchases are unavailable in this household.",
            "この家計簿で対象の会計を確認できません。",
        ),
        MergeError::Changed => (
            "STALE_MERGE",
            "A purchase or its preview has changed. Refresh and preview again.",
            "会計または統合内容が更新されました。閉じて、最新の会計で確認し直してください。",
        ),
        MergeError::LegacyAccounting => (
            "LEGACY_ACCOUNTING",
            "A selected purchase has existing bookkeeping records or adjustments that cannot be merged safely.",
            "決済記録や確定済みの訂正が付いた会計は統合できません。",
        ),
        MergeError::DifferentPurchase => (
            "DIFFERENT_PURCHASE",
            "Choose purchases with the same merchant, Tokyo calendar date, and known payer. All selected purchases and the merged purchase must have occurred before now.",
            "店舗・日付・支払元が同じ会計を選んでください。選択した会計と統合後の会計は、どちらも同じ日付で現在より前の時刻が必要です。",
        ),
        MergeError::UnsupportedEvidence => (
            "CONFLICTING_EVIDENCE",
            "The selected purchases have conflicting or too many evidence links. Their original links and revision history were left unchanged.",
            "根拠の紐付けが重複しているか、件数が上限を超えています。元の根拠と履歴は変更していません。",
        ),
        MergeError::InvalidAmounts => (
            "INVALID_AMOUNTS",
            "The item count, amount, or member allocation cannot be preserved.",
            "品目数・金額・負担のいずれかを維持できないため統合できません。",
        ),
        MergeError::Persistence => (
            "MERGE_UNAVAILABLE",
            "The purchases could not be merged.",
            "会計を統合できませんでした。時間をおいてもう一度試してください。",
        ),
    }
}

pub(super) fn tool_error(error: MergeError) -> ErrorData {
    let (code, message, _) = error_details(error);
    if error == MergeError::Persistence {
        return ErrorData::internal_error(message, Some(json!({"code": code})));
    }
    ErrorData::invalid_params(message, Some(json!({"code": code})))
}

fn http_error(error: MergeError) -> Response {
    let (code, _, message) = error_details(error);
    let status = match error {
        MergeError::NotFound => StatusCode::NOT_FOUND,
        MergeError::Changed => StatusCode::CONFLICT,
        MergeError::Persistence => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"code": code, "message": message})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_the_same_purchase_and_member_ids_in_preview_and_apply() {
        let first = Uuid::from_u128(1);
        let second = Uuid::from_u128(2);
        let member = Uuid::from_u128(3);
        let command = Selection {
            household_id: Uuid::from_u128(4).to_string(),
            destination: VersionInput {
                purchase_id: first.to_string(),
                revision: 5,
            },
            sources: vec![VersionInput {
                purchase_id: encode(NodeKind::Purchase, second).0,
                revision: 6,
            }],
            occurred_at: None,
        }
        .command(member)
        .unwrap();
        let expected = MergePreview {
            destination: command.destination,
            sources: command.sources.clone(),
            occurred_at: "2026-12-01T00:00:00Z".parse().unwrap(),
            date_precision: "DATE_ONLY".into(),
            total_yen: 300,
            member_amounts: BTreeMap::from([(member, 300)]),
            item_count: 2,
            affected_proposal_ids: vec![Uuid::from_u128(5)],
            evidence_count: 0,
            evidence_fingerprint: "0".repeat(64),
        };
        let selection = Selection::from(command.clone());
        assert_eq!(selection.clone().command(member).unwrap(), command);
        assert_ne!(selection.destination.purchase_id, first.to_string());
        let proof = PreviewProof::from(expected.clone());
        assert!(proof.summary(&selection).contains("1 existing correction"));
        let summary = proof.summary(&selection);
        let preview = json!(McpPreviewResult {
            operation: APPLY,
            preview: Execution {
                selection,
                expected: proof,
                idempotency_key: "same-key".into(),
                summary,
            }
            .into(),
        });
        assert_eq!(preview["operation"], APPLY);
        assert_eq!(preview["settlement_changes"], false);
        assert_eq!(preview["affected_proposal_count"], 1);
        assert_eq!(
            preview["before"],
            json!({"purchase_count": 2, "item_count": 2, "total_yen": 300})
        );
        assert_eq!(
            preview["after"],
            json!({"purchase_count": 1, "item_count": 2, "total_yen": 300})
        );
        let arguments: Execution =
            serde_json::from_value(preview["execution_arguments"].clone()).unwrap();
        assert_eq!(arguments.expected.expected(&command).unwrap(), expected);
    }
}
