use std::{collections::HashSet, sync::Arc};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use cross_context_postgres::statement_reconciliation::{self, LinkedTarget, Target};
use evidence_postgres::observation_ingestion::{
    self as storage, Action, Error, EvidenceLinkOrigin, ExternalObservation, ObservationBatch,
    ObservationChange, Principal, RegisterEvidence,
};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor};
use crate::{ApiState, SessionPrincipal, parse_household_id, with_no_store};

#[derive(Clone, Copy)]
enum Operation {
    RegisterEvidence,
    AttachPurchaseEvidence,
    RegisterObservations,
    List,
    Link,
    Unlink,
    Ignore,
    Restore,
}

pub(super) const LIST_NAME: &str = "list_unmatched_observations";
pub(crate) const MAX_BATCH_ROWS: usize = 100;

const OPERATIONS: [Operation; 8] = [
    Operation::RegisterEvidence,
    Operation::AttachPurchaseEvidence,
    Operation::RegisterObservations,
    Operation::List,
    Operation::Link,
    Operation::Unlink,
    Operation::Ignore,
    Operation::Restore,
];

impl Operation {
    const fn name(self) -> &'static str {
        match self {
            Self::RegisterEvidence => "register_evidence",
            Self::AttachPurchaseEvidence => "attach_purchase_evidence",
            Self::RegisterObservations => "register_observations",
            Self::List => LIST_NAME,
            Self::Link => "link_observation",
            Self::Unlink => "unlink_observation",
            Self::Ignore => "ignore_observation",
            Self::Restore => "restore_observation",
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::RegisterEvidence => {
                "Record text, a URL reference, an external reference or a personal statement, or reuse an uploaded file. URLs are stored, not visited. Returns the saved title, source_kind and metadata_revision. For changes to existing details, use update_document_metadata. Use attach_purchase_evidence to link the document to an existing purchase."
            }
            Self::AttachPurchaseEvidence => {
                "Attach an existing document to a pending or confirmed purchase in the same household. Use the document_id from register_evidence or a successful receipt upload. Repeating the link returns the existing attachment. Purchase amounts, items, payer, and review status remain unchanged."
            }
            Self::RegisterObservations => {
                "Register statement lines from one stable source namespace. An original document is optional; without one, Horse records the declared source. The same external line ID and data returns its existing association. This does not create or confirm a purchase."
            }
            Self::List => {
                "List unmatched statement lines by default. Use state:linked for current matches and state:ignored for excluded lines, including the version needed to restore them. Use limit to obtain IDs and versions, or first for the legacy unmatched pagination."
            }
            Self::Link => {
                "Link an observed line to an existing purchase, refund correction, loan, or repayment in the same household. Supply its current version. Discover refund or loan/repayment targets with list_observation_link_targets. A loan or repayment needs the selected bank account. The tool only records an association; it does not create or confirm a purchase, change an amount, or move money."
            }
            Self::Unlink => {
                "Remove a purchase or loan/repayment match without deleting or changing the financial record. Supply the current observation version and matching purchase_id or transfer_id from list_unmatched_observations with state:linked."
            }
            Self::Ignore => {
                "Move an unmatched line out of the review list, with a reason. The line remains stored."
            }
            Self::Restore => {
                "Return an excluded statement line to the unmatched list. Use its observation_id and current version from list_unmatched_observations with state:ignored. The previous exclusion stays in the audit history."
            }
        }
    }

    fn schema(self) -> Map<String, Value> {
        let mut properties = Map::from_iter([("household_id".to_owned(), uuid_schema())]);
        let mut required = vec!["household_id"];
        match self {
            Self::RegisterEvidence => {
                properties.insert("source_kind".into(), source_kind_schema());
                properties.insert("agent_name".into(), bounded_text(120));
                properties.insert("title".into(), bounded_text(240));
                properties.insert(
                    "evidence".into(),
                    json!({"oneOf": [
                        evidence_variant("file", &["document_id"], json!({"document_id": uuid_schema()})),
                        evidence_variant("text", &["text"], json!({"text": bounded_text(16000)})),
                        evidence_variant("url", &["url"], json!({"url": {"type": "string", "format": "uri", "maxLength": 2048}})),
                        evidence_variant("external_reference", &["source", "reference"], json!({"source": bounded_text(120), "reference": bounded_text(500)})),
                        evidence_variant("personal_statement", &["text"], json!({"text": bounded_text(4000)}))
                    ]}),
                );
                required.push("evidence");
            }
            Self::AttachPurchaseEvidence => {
                properties.insert("purchase_id".into(), bounded_text(128));
                properties.insert("document_id".into(), uuid_schema());
                properties.insert("rationale".into(), bounded_text(2000));
                required.extend(["purchase_id", "document_id"]);
            }
            Self::RegisterObservations => {
                properties.insert("source_kind".into(), source_kind_schema());
                properties.insert("agent_name".into(), bounded_text(120));
                properties.insert(
                    "document_id".into(),
                    json!({"type": "string", "format": "uuid", "description": "Existing original in this household, if available."}),
                );
                properties.insert(
                    "external_source".into(),
                    json!({"type": "string", "minLength": 1, "maxLength": 120, "description": "Stable provider and account namespace. Do not include a full account or card number."}),
                );
                properties.insert(
                    "rows".into(),
                    json!({
                        "type": "array", "minItems": 1, "maxItems": MAX_BATCH_ROWS,
                        "items": {
                            "type": "object", "additionalProperties": false,
                            "required": ["external_line_id", "transaction_kind"],
                            "properties": {
                                "external_line_id": bounded_text(200),
                                "transaction_kind": {
                                    "type": "string", "minLength": 1, "maxLength": 128,
                                    "description": "Use RECEIPT_PURCHASE, CARD_PURCHASE, PURCHASE_PAYMENT, or REFUND for recognized purchase and refund lines."
                                },
                                "merchant": {"type": "string", "maxLength": 240},
                                "occurred_at": {"type": "string", "format": "date-time"},
                                "occurred_on": {"type": "string", "format": "date", "description": "Use this instead of occurred_at when the source shows a date without a time."},
                                "source_period": {
                                    "type": "object", "additionalProperties": false, "required": ["start", "end"],
                                    "properties": {
                                        "start": {"type": "string", "format": "date"},
                                        "end": {"type": "string", "format": "date"}
                                    },
                                    "description": "Inclusive period stated by the source. This is not the transaction date."
                                },
                                "amount_yen": {
                                    "type": "integer", "minimum": -bookkeeping_domain::MAX_YEN,
                                    "maximum": bookkeeping_domain::MAX_YEN
                                },
                                "external_transaction_id": bounded_text(200),
                                "external_order_id": bounded_text(200),
                                "card_last4": {"type": "string", "pattern": "^[0-9]{4}$"},
                                "description": bounded_text(1500)
                            }
                        }
                    }),
                );
                required.extend(["source_kind", "external_source", "rows"]);
            }
            Self::List => {
                properties.insert("state".into(), json!({
                    "type":"string","enum":["unmatched","linked","ignored"],
                    "description":"Use linked to read current reconciliations or ignored for excluded lines. Do not combine with first."
                }));
                properties.insert(
                    "after".into(),
                    json!({"type": "string", "maxLength": 2048, "description":"Cursor returned by the prior response."}),
                );
                properties.insert(
                    "first".into(),
                    json!({"type": "integer", "minimum": 1, "maximum": 25, "description":"Use only with the existing pagination format (default 10)."}),
                );
                properties.insert(
                    "limit".into(),
                    json!({"type": "integer", "minimum": 1, "maximum": 100, "description": "Select the association-editing format. Do not combine with first."}),
                );
            }
            Self::Link | Self::Unlink | Self::Ignore | Self::Restore => {
                properties.insert("observation_id".into(), uuid_schema());
                properties.insert("expected_version".into(), bounded_text(73));
                properties.insert("agent_name".into(), bounded_text(120));
                required.extend(["observation_id", "expected_version"]);
                if matches!(self, Self::Ignore) {
                    properties.insert("reason".into(), bounded_text(1000));
                    required.push("reason");
                } else if !matches!(self, Self::Restore) {
                    properties.insert("purchase_id".into(), bounded_text(100));
                    if matches!(self, Self::Unlink) {
                        properties.insert("transfer_id".into(), uuid_schema());
                    } else {
                        properties.insert("target".into(), statement_target_schema());
                    }
                }
            }
        }
        let mut schema = schema_object(properties, &required);
        if matches!(self, Self::Link) {
            schema.insert(
                "oneOf".into(),
                json!([{"required":["purchase_id"]},{"required":["target"],"not":{"required":["agent_name"]}}]),
            );
        } else if matches!(self, Self::Unlink) {
            schema.insert(
                "oneOf".into(),
                json!([{"required":["purchase_id"]},{"required":["transfer_id"]}]),
            );
        }
        schema
    }

    fn tool(self) -> Tool {
        Tool::new(self.name(), self.description(), Arc::new(self.schema()))
            .with_annotations(
                ToolAnnotations::new()
                    .read_only(matches!(self, Self::List))
                    .destructive(matches!(self, Self::Unlink | Self::Ignore))
                    .idempotent(true)
                    .open_world(false),
            )
            .with_meta(MetaObject(Map::from_iter([(
                "securitySchemes".to_owned(),
                json!([{ "type": "oauth2", "scopes": [] }]),
            )])))
    }
}

fn uuid_schema() -> Value {
    json!({"type": "string", "format": "uuid"})
}

fn bounded_text(max: u16) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": max})
}

fn source_kind_schema() -> Value {
    json!({"type": "string", "enum": ["receipt", "order", "email", "card", "bank"]})
}

fn schema_object(properties: Map<String, Value>, required: &[&str]) -> Map<String, Value> {
    Map::from_iter([
        ("type".into(), json!("object")),
        ("additionalProperties".into(), json!(false)),
        ("properties".into(), Value::Object(properties)),
        ("required".into(), json!(required)),
    ])
}

fn evidence_variant(kind: &str, fields: &[&str], properties: Value) -> Value {
    let mut properties = properties.as_object().cloned().expect("object schema");
    properties.insert("kind".into(), json!({"const": kind}));
    let mut required = vec!["kind"];
    required.extend(fields);
    Value::Object(schema_object(properties, &required))
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SourceKind {
    #[default]
    Receipt,
    Order,
    Email,
    Card,
    Bank,
}

impl SourceKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Receipt => "receipt",
            Self::Order => "order",
            Self::Email => "email",
            Self::Card => "card",
            Self::Bank => "bank",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceArgs {
    household_id: Uuid,
    source_kind: Option<SourceKind>,
    title: Option<String>,
    agent_name: Option<String>,
    evidence: EvidenceInput,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum EvidenceInput {
    File { document_id: Uuid },
    Text { text: String },
    Url { url: String },
    ExternalReference { source: String, reference: String },
    PersonalStatement { text: String },
}

impl EvidenceArgs {
    fn storage(self, actor_id: Uuid) -> Result<RegisterEvidence, ErrorData> {
        optional_text(self.title.as_deref(), 240)?;
        optional_text(self.agent_name.as_deref(), 120)?;
        let (label, contents) = match &self.evidence {
            EvidenceInput::File { document_id } => {
                return Ok(RegisterEvidence::Uploaded {
                    document_id: *document_id,
                    title: self.title,
                    source_kind: self.source_kind.map(|kind| kind.as_str().to_owned()),
                });
            }
            EvidenceInput::Text { text } => {
                text_block(text, 16_000)?;
                ("メモ", text.clone())
            }
            EvidenceInput::Url { url } => {
                validate_reference_url(url)?;
                ("URL", url.clone())
            }
            EvidenceInput::ExternalReference { source, reference } => {
                text_field(source, 120)?;
                text_field(reference, 500)?;
                ("外部参照", format!("{source}\n{reference}"))
            }
            EvidenceInput::PersonalStatement { text } => {
                text_block(text, 4_000)?;
                ("申告メモ", text.clone())
            }
        };
        // 同じ文面でも申告した利用者が異なれば別の根拠なので、申告だけ登録者を重複判定に含める。
        let claimant =
            matches!(self.evidence, EvidenceInput::PersonalStatement { .. }).then_some(actor_id);
        let source_kind = self.source_kind.unwrap_or_default();
        let canonical = json!([source_kind, self.evidence, claimant]);
        let hash = fingerprint(&canonical, b"horse:inline-evidence:v1\0")?;
        Ok(RegisterEvidence::Inline {
            source_kind: source_kind.as_str().to_owned(),
            title: self.title.unwrap_or_else(|| label.to_owned()),
            hash,
            content: json!({
                "inlineText": contents,
                "source": canonical[1],
                "agentName": self.agent_name,
            }),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct InlineEvidenceRequest {
    household_id: String,
    source_kind: Option<SourceKind>,
    title: Option<String>,
    evidence: EvidenceInput,
}

pub(crate) async fn register_inline_evidence(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Json(input): Json<InlineEvidenceRequest>,
) -> Response {
    with_no_store(register_inline(&state.pool, actor.member_id, &actor.subject, input).await)
}

async fn register_inline(
    pool: &PgPool,
    member_id: Uuid,
    subject: &str,
    input: InlineEvidenceRequest,
) -> Response {
    let Ok(household_id) = parse_household_id(Some(&input.household_id)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if matches!(input.evidence, EvidenceInput::File { .. }) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Ok(evidence) = (EvidenceArgs {
        household_id,
        source_kind: input.source_kind,
        title: input.title,
        agent_name: None,
        evidence: input.evidence,
    })
    .storage(member_id) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let actor = Principal {
        household_id,
        member_id,
        subject,
    };
    match storage::register_evidence(pool, actor, evidence).await {
        Ok((stored, created)) => Json(json!({
            "id": stored.document_id,
            "duplicate": !created,
        }))
        .into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AttachEvidenceRequest {
    household_id: String,
    document_id: Uuid,
    rationale: Option<String>,
}

pub(crate) async fn attach_evidence(
    State(state): State<ApiState>,
    Path(raw_purchase_id): Path<String>,
    SessionPrincipal(actor): SessionPrincipal,
    Json(input): Json<AttachEvidenceRequest>,
) -> Response {
    with_no_store(
        attach_web(
            &state.pool,
            actor.member_id,
            &actor.subject,
            &raw_purchase_id,
            input,
        )
        .await,
    )
}

async fn attach_web(
    pool: &PgPool,
    member_id: Uuid,
    subject: &str,
    raw_purchase_id: &str,
    input: AttachEvidenceRequest,
) -> Response {
    let Ok(household_id) = parse_household_id(Some(&input.household_id)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(purchase_id) = crate::decode_relay_uuid(raw_purchase_id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if optional_text(input.rationale.as_deref(), 2000).is_err() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let actor = Principal {
        household_id,
        member_id,
        subject,
    };
    match storage::attach_purchase_evidence(
        pool,
        actor,
        purchase_id,
        input.document_id,
        input.rationale,
        EvidenceLinkOrigin::Web,
    )
    .await
    {
        Ok((link_id, created)) => {
            Json(json!({"id": link_id, "duplicate": !created})).into_response()
        }
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachPurchaseEvidenceArgs {
    household_id: Uuid,
    purchase_id: String,
    document_id: Uuid,
    rationale: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BatchArgs {
    pub(crate) household_id: Uuid,
    pub(crate) document_id: Option<Uuid>,
    pub(crate) source_kind: SourceKind,
    pub(crate) external_source: String,
    pub(crate) agent_name: Option<String>,
    pub(crate) rows: Vec<RowArgs>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SourcePeriod {
    pub(crate) start: NaiveDate,
    pub(crate) end: NaiveDate,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RowArgs {
    pub(crate) external_line_id: String,
    pub(crate) transaction_kind: String,
    #[serde(default)]
    pub(crate) merchant: String,
    pub(crate) occurred_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) occurred_on: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source_period: Option<SourcePeriod>,
    pub(crate) amount_yen: Option<i64>,
    pub(crate) external_order_id: Option<String>,
    pub(crate) external_transaction_id: Option<String>,
    pub(crate) card_last4: Option<String>,
    pub(crate) description: Option<String>,
}

impl BatchArgs {
    pub(crate) fn storage(self) -> Result<ObservationBatch, ErrorData> {
        text_field(&self.external_source, 120)?;
        optional_text(self.agent_name.as_deref(), 120)?;
        if self.document_id.is_some_and(|id| id.is_nil())
            || !(1..=MAX_BATCH_ROWS).contains(&self.rows.len())
        {
            return Err(invalid(
                "Supply one to 100 lines and, if available, a valid document ID.",
            ));
        }
        let mut distinct = HashSet::with_capacity(self.rows.len());
        let mut rows = Vec::with_capacity(self.rows.len());
        for row in self.rows {
            text_field(&row.external_line_id, 200)?;
            if !distinct.insert(row.external_line_id.clone()) {
                return Err(invalid(
                    "Each external line ID must be unique within the batch.",
                ));
            }
            text_field(&row.transaction_kind, 128)?;
            if row.occurred_at.is_some() && row.occurred_on.is_some() {
                return Err(invalid("Use either occurred_at or occurred_on, not both."));
            }
            if row
                .source_period
                .as_ref()
                .is_some_and(|period| period.start > period.end)
            {
                return Err(invalid(
                    "source_period.start must not follow source_period.end.",
                ));
            }
            if row.amount_yen.is_some_and(|amount| {
                !(-bookkeeping_domain::MAX_YEN..=bookkeeping_domain::MAX_YEN).contains(&amount)
            }) {
                return Err(invalid(
                    "amount_yen is outside Horse's supported signed range.",
                ));
            }
            optional_text(
                (!row.merchant.is_empty()).then_some(row.merchant.as_str()),
                240,
            )?;
            optional_text(row.external_order_id.as_deref(), 200)?;
            optional_text(row.external_transaction_id.as_deref(), 200)?;
            if let Some(description) = row.description.as_deref() {
                text_block(description, 1_500)?;
            }
            if let Some(last4) = &row.card_last4
                && (last4.len() != 4 || !last4.bytes().all(|digit| digit.is_ascii_digit()))
            {
                return Err(invalid("card_last4 must be exactly four digits."));
            }
            let data = serde_json::to_value(&row).map_err(|_| invalid("Invalid line."))?;
            let hash = fingerprint(&data, b"horse:observation:v1\0")?;
            rows.push(ExternalObservation {
                external_line_id: row.external_line_id,
                transaction_kind: row.transaction_kind,
                merchant: row.merchant,
                occurred_at: row.occurred_at,
                amount_yen: row.amount_yen,
                external_order_id: row.external_order_id.unwrap_or_default(),
                external_transaction_id: row.external_transaction_id.unwrap_or_default(),
                card_last4: row.card_last4.unwrap_or_default(),
                hash,
                source_data: data,
            });
        }
        let document = if let Some(id) = self.document_id {
            storage::ObservationDocument::Existing(id)
        } else {
            let digest = fingerprint(
                &json!([self.source_kind, self.external_source]),
                b"horse:observation-source:v1\0",
            )?;
            storage::ObservationDocument::ExternalReference { digest }
        };
        Ok(ObservationBatch {
            document,
            source_kind: self.source_kind.as_str().to_owned(),
            external_source: self.external_source,
            agent_name: self.agent_name,
            rows,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    household_id: Uuid,
    after: Option<Uuid>,
    limit: Option<i64>,
    state: Option<ObservationState>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ObservationState {
    Unmatched,
    Linked,
    Ignored,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkArgs {
    household_id: Uuid,
    observation_id: Uuid,
    purchase_id: Option<String>,
    target: Option<StatementTargetArgs>,
    transfer_id: Option<Uuid>,
    expected_version: String,
    agent_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum StatementTargetArgs {
    RefundCorrection {
        correction_id: String,
    },
    LoanOrRepayment {
        ledger_entry_id: String,
        source_account_id: String,
    },
}

fn statement_target_schema() -> Value {
    json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["kind","correction_id"],
         "properties":{"kind":{"const":"refund_correction"},"correction_id":bounded_text(100)}},
        {"type":"object","additionalProperties":false,"required":["kind","ledger_entry_id","source_account_id"],
         "properties":{"kind":{"const":"loan_or_repayment"},"ledger_entry_id":bounded_text(100),"source_account_id":bounded_text(100)}}
    ]})
}

impl StatementTargetArgs {
    fn target(self) -> Result<Target, ErrorData> {
        use horse_graphql_api::node_id::NodeKind;
        let id = |raw: &str, kind| {
            text_field(raw, 100)?;
            horse_graphql_api::node_id::decode(raw, kind)
                .ok()
                .or_else(|| Uuid::parse_str(raw).ok())
                .filter(|value| !value.is_nil())
                .ok_or_else(|| invalid("Use the target and account IDs returned by Horse."))
        };
        Ok(match self {
            Self::RefundCorrection { correction_id } => {
                Target::RefundCorrection(id(&correction_id, NodeKind::PurchaseCorrection)?)
            }
            Self::LoanOrRepayment {
                ledger_entry_id,
                source_account_id,
            } => Target::LoanOrRepayment {
                ledger_entry_id: id(&ledger_entry_id, NodeKind::LedgerEntry)?,
                source_account_id: id(&source_account_id, NodeKind::Account)?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IgnoreArgs {
    household_id: Uuid,
    observation_id: Uuid,
    expected_version: String,
    agent_name: Option<String>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreArgs {
    household_id: Uuid,
    observation_id: Uuid,
    expected_version: String,
    agent_name: Option<String>,
}

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    OPERATIONS.into_iter().map(Operation::tool)
}

pub(super) fn uses_legacy_pagination(name: &str, arguments: Option<&Map<String, Value>>) -> bool {
    if name != LIST_NAME {
        return false;
    }
    arguments.is_none_or(|args| {
        !args.contains_key("limit")
            && !args.contains_key("state")
            && args
                .get("after")
                .and_then(Value::as_str)
                .is_none_or(|cursor| Uuid::parse_str(cursor).is_err())
    })
}

pub(super) fn contains(name: &str) -> bool {
    find(name).is_some()
}

fn find(name: &str) -> Option<Operation> {
    OPERATIONS
        .into_iter()
        .find(|operation| operation.name() == name)
}

pub(super) fn principal<'a>(
    caller: &'a VerifiedMcpActor,
    households: &[HouseholdContext],
    household_id: Uuid,
) -> Result<Principal<'a>, ErrorData> {
    let member_id = households
        .iter()
        .find(|entry| entry.household_id == household_id)
        .map(|entry| entry.actor_id)
        .ok_or_else(unavailable)?;
    Ok(Principal {
        household_id,
        member_id,
        subject: &caller.0,
    })
}

pub(super) async fn execute(
    pool: &PgPool,
    caller: &VerifiedMcpActor,
    households: &[HouseholdContext],
    name: &str,
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let operation = find(name).ok_or_else(|| invalid("Unknown tool."))?;
    let args = Value::Object(args.unwrap_or_default());
    let result = match operation {
        Operation::RegisterEvidence => {
            let args: EvidenceArgs = decode(args)?;
            let principal = principal(caller, households, args.household_id)?;
            let evidence = args.storage(principal.member_id)?;
            let (stored, created) = storage::register_evidence(pool, principal, evidence)
                .await
                .map_err(storage_error)?;
            json!({
                "document_id": stored.document_id,
                "source_reference": "evidence",
                "title": stored.title,
                "source_kind": stored.source_kind,
                "metadata_revision": stored.metadata_revision,
                "created": created,
            })
        }
        Operation::AttachPurchaseEvidence => {
            let args: AttachPurchaseEvidenceArgs = decode(args)?;
            let principal = principal(caller, households, args.household_id)?;
            let purchase_id = parse_purchase_id(&args.purchase_id)?;
            optional_text(args.rationale.as_deref(), 2000)?;
            let (link_id, created) = storage::attach_purchase_evidence(
                pool,
                principal,
                purchase_id,
                args.document_id,
                args.rationale,
                EvidenceLinkOrigin::Mcp,
            )
            .await
            .map_err(storage_error)?;
            json!({
                "purchase_id": horse_graphql_api::node_id::encode(horse_graphql_api::node_id::NodeKind::Purchase, purchase_id).as_str(),
                "document_id": args.document_id,
                "link_id": link_id,
                "created": created,
            })
        }
        Operation::RegisterObservations => {
            let args: BatchArgs = decode(args)?;
            let principal = principal(caller, households, args.household_id)?;
            let observations = storage::register_observations(pool, principal, args.storage()?)
                .await
                .map_err(storage_error)?;
            json!({"observations": observations})
        }
        Operation::List => {
            let args: ListArgs = decode(args)?;
            let principal = principal(caller, households, args.household_id)?;
            let limit = args.limit.unwrap_or(25);
            if !(1..=100).contains(&limit) {
                return Err(invalid("limit must be between 1 and 100."));
            }
            let state = match args.state.unwrap_or(ObservationState::Unmatched) {
                ObservationState::Unmatched => storage::ObservationListState::Unmatched,
                ObservationState::Linked => storage::ObservationListState::Linked,
                ObservationState::Ignored => storage::ObservationListState::Ignored,
            };
            storage::list_by_state(pool, principal, state, args.after, limit)
                .await
                .map_err(storage_error)?
        }
        Operation::Link | Operation::Unlink => {
            let args: LinkArgs = decode(args)?;
            let principal = principal(caller, households, args.household_id)?;
            if let Some(target) = args.target {
                if !matches!(operation, Operation::Link)
                    || args.purchase_id.is_some()
                    || args.transfer_id.is_some()
                {
                    return Err(invalid("Supply only one compatible reconciliation target."));
                }
                if args.agent_name.is_some() {
                    return Err(invalid(
                        "agent_name is supported only when linking to a purchase.",
                    ));
                }
                validate_observation_version(args.observation_id, &args.expected_version)?;
                use horse_graphql_api::node_id::{NodeKind, encode};
                let linked = statement_reconciliation::reconcile(
                    pool,
                    principal,
                    args.observation_id,
                    &args.expected_version,
                    target.target()?,
                )
                .await
                .map_err(reconciliation_error)?;
                let target = match linked {
                    LinkedTarget::RefundCorrection {
                        correction_id,
                        purchase_id,
                    } => json!({
                        "kind":"refund_correction",
                        "correction_id":encode(NodeKind::PurchaseCorrection, correction_id).as_str(),
                        "purchase_id":encode(NodeKind::Purchase, purchase_id).as_str(),
                    }),
                    LinkedTarget::LoanOrRepayment { ledger_entry_id } => json!({
                        "kind":"loan_or_repayment",
                        "ledger_entry_id":encode(NodeKind::LedgerEntry, ledger_entry_id).as_str(),
                    }),
                };
                return Ok(CallToolResult::structured(json!({
                    "observation_id":args.observation_id, "state":"linked", "target":target,
                })));
            }
            let action = match (operation, args.purchase_id.as_deref(), args.transfer_id) {
                (Operation::Link, Some(purchase), None) => {
                    Action::Link(parse_purchase_id(purchase)?)
                }
                (Operation::Unlink, Some(purchase), None) => {
                    Action::Unlink(parse_purchase_id(purchase)?)
                }
                (Operation::Unlink, None, Some(transfer)) if !transfer.is_nil() => {
                    Action::UnlinkTransfer(transfer)
                }
                _ => {
                    return Err(invalid(
                        "Supply exactly one compatible purchase or transfer ID.",
                    ));
                }
            };
            storage::change_observation(
                pool,
                principal,
                observation_change(
                    args.observation_id,
                    args.expected_version,
                    args.agent_name,
                    action,
                )?,
            )
            .await
            .map_err(storage_error)?
        }
        Operation::Ignore => {
            let args: IgnoreArgs = decode(args)?;
            let principal = principal(caller, households, args.household_id)?;
            storage::change_observation(
                pool,
                principal,
                observation_change(
                    args.observation_id,
                    args.expected_version,
                    args.agent_name,
                    Action::Ignore(args.reason),
                )?,
            )
            .await
            .map_err(storage_error)?
        }
        Operation::Restore => {
            let args: RestoreArgs = decode(args)?;
            let principal = principal(caller, households, args.household_id)?;
            storage::change_observation(
                pool,
                principal,
                observation_change(
                    args.observation_id,
                    args.expected_version,
                    args.agent_name,
                    Action::Restore,
                )?,
            )
            .await
            .map_err(storage_error)?
        }
    };
    Ok(CallToolResult::structured(result))
}

fn parse_purchase_id(id: &str) -> Result<Uuid, ErrorData> {
    text_field(id, 128)?;
    Uuid::parse_str(id)
        .ok()
        .or_else(|| {
            horse_graphql_api::node_id::decode(id, horse_graphql_api::node_id::NodeKind::Purchase)
                .ok()
        })
        .filter(|id| !id.is_nil())
        .ok_or_else(|| invalid("Use a purchase ID returned by Horse."))
}

pub(crate) fn observation_change(
    observation_id: Uuid,
    expected_version: String,
    agent_name: Option<String>,
    action: Action,
) -> Result<ObservationChange, ErrorData> {
    if let Action::Ignore(reason) = &action {
        text_field(reason, 1_000)?;
    }
    optional_text(agent_name.as_deref(), 120)?;
    validate_observation_version(observation_id, &expected_version)?;
    Ok(ObservationChange {
        observation_id,
        expected_version,
        agent_name,
        action,
    })
}

pub(super) fn validate_observation_version(
    observation_id: Uuid,
    expected_version: &str,
) -> Result<(), ErrorData> {
    let valid_version = expected_version.split_once(':').is_some_and(|(a, b)| {
        [a, b]
            .iter()
            .all(|id| id.len() == 36 && Uuid::parse_str(id).is_ok())
    });
    if observation_id.is_nil() || !valid_version {
        return Err(invalid(
            "An observation ID and its returned version are required.",
        ));
    }
    Ok(())
}

fn reconciliation_error(error: statement_reconciliation::Error) -> ErrorData {
    match error {
        statement_reconciliation::Error::NotFound => unavailable(),
        statement_reconciliation::Error::Conflict => invalid(
            "The observation changed, is no longer current for this statement reference, or is already linked. Reload the statement lines before trying again.",
        ),
        statement_reconciliation::Error::InvalidTarget => invalid(
            "This statement does not match the selected refund or the existing transfer's type, amount, time, and bank account.",
        ),
        statement_reconciliation::Error::Persistence => {
            ErrorData::internal_error("The statement link could not be recorded.", None)
        }
    }
}

fn decode<T: DeserializeOwned>(args: Value) -> Result<T, ErrorData> {
    serde_json::from_value(args).map_err(|_| invalid("Invalid tool arguments."))
}

fn fingerprint(payload: &Value, domain: &[u8]) -> Result<String, ErrorData> {
    let mut hasher = Sha256::new();
    hasher.update(domain);
    hasher.update(serde_json::to_vec(payload).map_err(|_| invalid("Invalid content."))?);
    Ok(hex::encode(hasher.finalize()))
}

fn text_field(text: &str, limit: usize) -> Result<(), ErrorData> {
    if text.is_empty()
        || text.len() > limit
        || text.trim() != text
        || text.chars().any(char::is_control)
    {
        return Err(invalid(
            "Text is empty, too long, or contains control characters.",
        ));
    }
    Ok(())
}

fn optional_text(text: Option<&str>, limit: usize) -> Result<(), ErrorData> {
    text.map_or(Ok(()), |text| text_field(text, limit))
}

fn text_block(text: &str, limit: usize) -> Result<(), ErrorData> {
    if text.trim().is_empty()
        || text.len() > limit
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err(invalid(
            "Text is empty, too long, or contains control characters.",
        ));
    }
    Ok(())
}

fn validate_reference_url(value: &str) -> Result<(), ErrorData> {
    let error = || invalid("Provide an HTTP or HTTPS reference without credentials.");
    text_field(value, 2_048)?;
    let url = url::Url::parse(value).map_err(|_| error())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(error());
    }
    Ok(())
}

fn invalid(message: &'static str) -> ErrorData {
    ErrorData::invalid_params(message, None)
}

fn unavailable() -> ErrorData {
    invalid("Household or record unavailable.")
}

pub(super) fn storage_error(error: Error) -> ErrorData {
    match error {
        Error::NotFound => unavailable(),
        Error::Conflict => invalid(
            "The source data or association changed. Refresh the observation before retrying.",
        ),
        Error::Pool => ErrorData::internal_error("Database unavailable.", None),
        Error::Metadata(error) => super::document_tools::metadata_error(error),
        // DB errors may contain the source text or external identifier; only their category is logged.
        Error::Database(_) | Error::Document(_) => {
            tracing::warn!("MCP observation database operation failed");
            ErrorData::internal_error("The observation operation could not be completed.", None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploaded_references_and_literal_inline_values_have_separate_contracts() {
        assert!(validate_reference_url("https://example.org/receipt?id=1").is_ok());
        assert!(validate_reference_url("javascript:alert(1)").is_err());
        assert!(validate_reference_url("https://name:secret@example.org/").is_err());
        let base = json!({
            "household_id": Uuid::now_v7(),
            "evidence": {"kind": "text", "text": "行1\n行2"},
        });
        let one: EvidenceArgs = decode(base.clone()).unwrap();
        let mut other = base;
        other["agent_name"] = json!("推定したアプリ");
        let other: EvidenceArgs = decode(other).unwrap();
        let RegisterEvidence::Inline { hash: first, .. } = one.storage(Uuid::nil()).unwrap() else {
            panic!("expected inline");
        };
        let RegisterEvidence::Inline { hash: second, .. } = other.storage(Uuid::nil()).unwrap()
        else {
            panic!("expected inline");
        };
        assert_eq!(first, second);
    }

    #[test]
    fn batches_reject_ambiguous_duplicate_line_ids() {
        let args: BatchArgs = decode(json!({
            "household_id": Uuid::now_v7(),
            "document_id": Uuid::now_v7(),
            "source_kind": "card",
            "external_source": "wallet#1234",
            "rows": [
                {"external_line_id": "line-1", "transaction_kind": "refund", "amount_yen": -120},
                {"external_line_id": "line-1", "transaction_kind": "purchase", "amount_yen": 120},
            ]
        }))
        .unwrap();
        assert!(args.storage().is_err());
    }
}

#[cfg(test)]
#[path = "mcp_observation_tools_db_test.rs"]
mod database_test;
