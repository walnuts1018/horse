use bookkeeping_application::create_and_post_purchase::{
    CreatePurchasePersistence, CreatedPurchase,
};
use bookkeeping_application::create_purchase_workflow::{
    CreatePurchaseWorkflowCommand, CreatePurchaseWorkflowError, create_purchase,
};
use bookkeeping_domain::MemberId;
use bookkeeping_domain::purchase_commands::{CreatePurchaseCommand, PurchaseOrigin};
use chrono::Utc;
use diesel::{ExpressionMethods, OptionalExtension, QueryDsl};
use diesel_async::{AsyncConnection, RunQueryDsl};
use evidence_application::EvidenceLink;
use horse_authorization::{Operation, authorize};
use household_postgres::household_access;
use serde_json::json;
use uuid::Uuid;

use super::{CreatePurchaseWorkflowAdapterError, PgCreatePurchaseOperations, PurchaseCreationMode};
use crate::{PgPool, schema::public::source_documents};
use bookkeeping_postgres::create_purchase::CreatePurchasePersistenceError;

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
    pub document_id: Uuid,
    pub source_reference: String,
    pub rationale: String,
    pub confidence: McpPurchaseConfidence,
    pub idempotency_key: String,
    pub request_fingerprint: [u8; 32],
}

#[derive(Debug)]
pub enum McpPurchaseError {
    Forbidden,
    InvalidEvidence,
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

pub async fn create_mcp_pending_purchase(
    pool: &PgPool,
    actor: Uuid,
    verified_subject: &str,
    mut input: McpPendingPurchase,
) -> Result<CreatedPurchase, McpPurchaseError> {
    if !evidence_text(&input.source_reference, 256)
        || !evidence_text(&input.rationale, 2_000)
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
            let actor_id =
                MemberId::new(actor.to_string()).map_err(|_| McpPurchaseError::Forbidden)?;
            let mut operations = PgCreatePurchaseOperations {
                conn: &mut *conn,
                mode: PurchaseCreationMode::McpPending,
            };
            let created = create_purchase(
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
            .map_err(McpPurchaseError::Workflow)?;

            // 冪等再送では、証憑の存否が変わっていても最初の登録結果を返す。
            if created.created {
                let document_id = source_documents::table
                    .filter(source_documents::household_id.eq(input.household_id))
                    .filter(source_documents::id.eq(input.document_id))
                    .select(source_documents::id)
                    .for_key_share()
                    .first::<Uuid>(conn)
                    .await
                    .optional()?
                    .ok_or(McpPurchaseError::InvalidEvidence)?;
                let purchase_id = Uuid::parse_str(&created.purchase_id)
                    .map_err(|_| McpPurchaseError::InvalidEvidence)?;
                // 証憑への参照は確認者の判断材料であり、対応の確定を表すsource_confirmationsへは登録しない。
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
                        observation: json!({
                            "rationale": input.rationale,
                            "confidence": input.confidence.as_str(),
                            "origin": "mcp",
                        }),
                        actor_id: actor,
                        source_reference: input.source_reference,
                        ignore_duplicate: false,
                    },
                )
                .await?;
            }
            Ok(created)
        })
        .await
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
