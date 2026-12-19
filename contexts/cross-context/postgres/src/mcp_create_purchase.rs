use bookkeeping_application::create_and_post_purchase::{
    CreatePurchasePersistence, CreatedPurchase,
};
use bookkeeping_application::create_purchase_workflow::{
    CreatePurchaseWorkflowCommand, CreatePurchaseWorkflowError, create_purchase,
};
use bookkeeping_application::{
    simple_purchase::{RecordSimplePurchase, SimplePurchaseDetails, SimplePurchaseMode},
    workflow_failure::WorkflowFailure,
};
use bookkeeping_domain::purchase_commands::{CreatePurchaseCommand, PurchaseOrigin};
use bookkeeping_domain::{MemberId, purchase_payer::PurchasePayer};
use chrono::Utc;
use diesel::{BoolExpressionMethods, ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl};
use diesel_async::{AsyncConnection, RunQueryDsl};
use evidence_application::EvidenceLink;
use horse_authorization::{Operation, authorize};
use household_postgres::household_access;
use serde_json::json;
use uuid::Uuid;

use super::{CreatePurchaseWorkflowAdapterError, PgCreatePurchaseOperations, PurchaseCreationMode};
use crate::{
    PgPool, schema::public::source_documents,
    simple_purchase::record_simple_purchase_in_transaction,
};
use bookkeeping_postgres::{
    create_purchase::CreatePurchasePersistenceError,
    purchase_payer::{PaymentIdentifierSnapshot, find_payment_identifier_snapshot},
};
use horse_postgres_common::TransactionError;

#[derive(Debug, Clone, Copy)]
pub enum McpPurchaseConfidence {
    Low,
    Medium,
    High,
}

impl McpPurchaseConfidence {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

pub struct McpPendingPurchase {
    pub household_id: Uuid,
    pub purchase: CreatePurchaseCommand,
    pub recording: Option<SimplePurchaseDetails>,
    pub evidence: Option<McpPurchaseEvidence>,
    pub idempotency_key: String,
    pub request_fingerprint: [u8; 32],
}

pub struct McpPurchaseEvidence {
    pub document_id: Uuid,
    pub source_reference: Option<String>,
    pub rationale: Option<String>,
    pub agent_display_name: Option<String>,
    pub confidence: Option<McpPurchaseConfidence>,
}

#[derive(Debug)]
pub enum McpPurchaseError {
    Forbidden,
    InvalidEvidence,
    RecordingInvalid,
    RecordingConflict,
    Database(diesel::result::Error),
    Pool,
    Workflow(CreatePurchaseWorkflowError<CreatePurchaseWorkflowAdapterError>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpPurchaseRequestError {
    InvalidPurchase,
    IdempotencyConflict,
    ClosedPeriod,
}

impl McpPurchaseError {
    pub fn request_error(&self) -> Option<McpPurchaseRequestError> {
        use CreatePurchasePersistenceError as Storage;
        use CreatePurchaseWorkflowAdapterError::Persistence;
        use CreatePurchaseWorkflowError::{Decision, Operations};
        match self {
            Self::Workflow(Decision(_)) => Some(McpPurchaseRequestError::InvalidPurchase),
            Self::Workflow(Operations(Persistence(Storage::IdempotencyConflict))) => {
                Some(McpPurchaseRequestError::IdempotencyConflict)
            }
            Self::Workflow(Operations(Persistence(Storage::AccountingPeriodClosed))) => {
                Some(McpPurchaseRequestError::ClosedPeriod)
            }
            _ => None,
        }
    }
}

impl From<diesel::result::Error> for McpPurchaseError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn find_mcp_purchase_registration(
    pool: &PgPool,
    household_id: Uuid,
    actor: Uuid,
    key: &str,
) -> Result<Option<Uuid>, McpPurchaseError> {
    use crate::schema::public::{household_members, idempotency_records, purchases};

    let mut conn = pool.get().await.map_err(|_| McpPurchaseError::Pool)?;
    idempotency_records::table
        .inner_join(
            purchases::table.on(purchases::household_id
                .eq(idempotency_records::household_id)
                .and(purchases::id.eq(idempotency_records::resource_id))),
        )
        .inner_join(
            household_members::table
                .on(household_members::household_id.eq(idempotency_records::household_id)),
        )
        .filter(idempotency_records::household_id.eq(household_id))
        .filter(idempotency_records::operation.eq(PurchaseCreationMode::McpPending.operation()))
        .filter(idempotency_records::key.eq(key))
        .filter(idempotency_records::resource_kind.eq("purchase"))
        .filter(purchases::created_by.eq(actor))
        .filter(household_members::member_id.eq(actor))
        .filter(household_members::left_at.is_null())
        .select(purchases::id)
        .first(&mut *conn)
        .await
        .optional()
        .map_err(McpPurchaseError::from)
}

pub async fn create_mcp_pending_purchase(
    pool: &PgPool,
    actor: Uuid,
    verified_subject: &str,
    mut input: McpPendingPurchase,
) -> Result<CreatedPurchase, McpPurchaseError> {
    if input.evidence.as_ref().is_some_and(|evidence| {
        evidence.document_id.is_nil()
            || evidence
                .source_reference
                .as_deref()
                .is_some_and(|value| !evidence_text(value, 256))
            || evidence
                .rationale
                .as_deref()
                .is_some_and(|value| !evidence_text(value, 2_000))
            || evidence
                .agent_display_name
                .as_deref()
                .is_some_and(|value| !evidence_text(value, 120))
    }) || (input.evidence.is_none()
        && input
            .recording
            .as_ref()
            .is_some_and(|details| details.payer.is_none() && details.payment_identifier.is_some()))
        || input.purchase.source_document_id.is_some()
        || input.purchase.source_reference.is_some()
        || input.purchase.receipt_candidate_id.is_some()
        || input.purchase.manual_amount_override_reason.is_some()
    {
        return Err(McpPurchaseError::InvalidEvidence);
    }
    input.purchase.origin = PurchaseOrigin::AiAssisted;
    let mut connection = pool.get().await.map_err(|_| McpPurchaseError::Pool)?;

    (*connection)
        .transaction::<_, McpPurchaseError, _>(async move |conn| {
            if !household_access::lock_household_for_share(conn, input.household_id).await?
                || household_access::member_id_for_oidc_subject(conn, verified_subject).await?
                    != Some(actor)
            {
                return Err(McpPurchaseError::Forbidden);
            }
            let role =
                household_access::active_member_role(conn, input.household_id, actor).await?;
            authorize(role.as_deref(), Operation::FinancialData)
                .map_err(|_| McpPurchaseError::Forbidden)?;
            let mut payment_evidence = None;
            let created = if let Some(mut details) = input.recording {
                if let Some(label) = details.payment_identifier.take()
                    && details.payer.is_none()
                {
                    let snapshot =
                        find_payment_identifier_snapshot(conn, input.household_id, &label).await?;
                    if let Some(snapshot) = snapshot {
                        details.payer = Some(snapshot.owner.payer);
                        payment_evidence = Some(payment_evidence_value(snapshot));
                    }
                }

                record_simple_purchase_in_transaction(
                    conn,
                    RecordSimplePurchase {
                        actor_id: actor,
                        household_id: input.household_id,
                        idempotency_key: input.idempotency_key,
                        request_fingerprint: input.request_fingerprint,
                        purchase: input.purchase,
                        details,
                    },
                    SimplePurchaseMode::AwaitingReview,
                )
                .await
                .map_err(|error| match error {
                    TransactionError::Workflow(WorkflowFailure::NotFound) => {
                        McpPurchaseError::Forbidden
                    }
                    TransactionError::Workflow(WorkflowFailure::Conflict) => {
                        McpPurchaseError::RecordingConflict
                    }
                    TransactionError::Workflow(WorkflowFailure::Decision(_)) => {
                        McpPurchaseError::RecordingInvalid
                    }
                    TransactionError::Database(error) => McpPurchaseError::Database(error),
                    _ => McpPurchaseError::Pool,
                })?
            } else {
                let actor_id =
                    MemberId::new(actor.to_string()).map_err(|_| McpPurchaseError::Forbidden)?;
                let mut operations = PgCreatePurchaseOperations {
                    conn: &mut *conn,
                    mode: PurchaseCreationMode::McpPending,
                };
                create_purchase(
                    &mut operations,
                    CreatePurchaseWorkflowCommand {
                        household_id: input.household_id,
                        actor_id,
                        purchase: input.purchase,
                        persistence: CreatePurchasePersistence {
                            household_id: input.household_id.to_string(),
                            actor_id: actor.to_string(),
                            idempotency_key: input.idempotency_key,
                            request_fingerprint: input.request_fingerprint,
                        },
                    },
                )
                .await
                .map_err(McpPurchaseError::Workflow)?
            };

            // 冪等再送では、証憑の存否が変わっていても最初の登録結果を返す。
            if let Some(evidence) = input.evidence.filter(|_| created.created) {
                let document_id = source_documents::table
                    .filter(source_documents::household_id.eq(input.household_id))
                    .filter(source_documents::id.eq(evidence.document_id))
                    .select(source_documents::id)
                    .for_key_share()
                    .first::<Uuid>(conn)
                    .await
                    .optional()?
                    .ok_or(McpPurchaseError::InvalidEvidence)?;
                let purchase_id = Uuid::parse_str(&created.purchase_id)
                    .map_err(|_| McpPurchaseError::InvalidEvidence)?;
                // 証憑への参照は確認者の判断材料であり、対応の確定を表すsource_confirmationsへは登録しない。
                let mut observation = json!({"origin": "mcp"});
                if let Some(rationale) = evidence.rationale {
                    observation["rationale"] = json!(rationale);
                }
                if let Some(confidence) = evidence.confidence {
                    observation["confidence"] = json!(confidence.as_str());
                }
                if let Some(agent_display_name) = evidence.agent_display_name {
                    observation["agentDisplayName"] = json!(agent_display_name);
                }
                if let Some(payment_evidence) = payment_evidence {
                    observation["paymentIdentifier"] = payment_evidence;
                }
                horse_postgres_common::insert_evidence_link(
                    conn,
                    EvidenceLink {
                        created_at: Utc::now(),
                        household_id: input.household_id,
                        source_document_id: document_id,
                        entity_kind: "purchase",
                        entity_id: purchase_id,
                        item_id: None,
                        evidence_region: None,
                        observation,
                        actor_id: actor,
                        source_reference: evidence.source_reference.unwrap_or_default(),
                        ignore_duplicate: false,
                    },
                )
                .await?;
            }
            Ok(created)
        })
        .await
}

fn payment_evidence_value(snapshot: PaymentIdentifierSnapshot) -> serde_json::Value {
    let payer = match snapshot.owner.payer {
        PurchasePayer::Member(id) => json!({"kind": "MEMBER", "memberId": id.to_string()}),
        PurchasePayer::Shared => json!({"kind": "SHARED"}),
        PurchasePayer::Unknown => json!({"kind": "UNKNOWN"}),
    };
    json!({
        "label": snapshot.label,
        "usedByMemberId": snapshot.owner.used_by_member_id.map(|id| id.to_string()),
        "payer": payer,
    })
}

fn evidence_text(value: &str, byte_limit: usize) -> bool {
    (1..=byte_limit).contains(&value.len())
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::evidence_text;

    #[test]
    fn source_and_rationale_must_contain_bounded_text() {
        assert!(!evidence_text(" ", 256));
        assert!(!evidence_text("row:1\0", 256));
        assert!(!evidence_text(&"あ".repeat(86), 256));
        assert!(evidence_text("カード明細 10行目", 256));
    }
}
