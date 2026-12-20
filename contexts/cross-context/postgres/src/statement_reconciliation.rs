use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_postgres::{
    correct_purchase::{
        LinkStatementRefundCorrection, link_statement_refund_correction_in_transaction,
    },
    statement_transfer::{PersistLinkStatementTransfer, link_statement_transfer_in_transaction},
};
use diesel::result::Error as DieselError;
use diesel_async::AsyncConnection;
use evidence_postgres::observation_ingestion::{self as observations, Principal};
use horse_postgres_common::PgPool;
use uuid::Uuid;

use crate::{
    evidence_operations::EvidencePostgresOperations,
    evidence_workflows::{map_statement_refund_link_error, map_statement_transfer_link_error},
};

pub enum Target {
    RefundCorrection(Uuid),
    LoanOrRepayment {
        ledger_entry_id: Uuid,
        source_account_id: Uuid,
    },
}

pub enum LinkedTarget {
    RefundCorrection {
        correction_id: Uuid,
        purchase_id: Uuid,
    },
    LoanOrRepayment {
        ledger_entry_id: Uuid,
    },
}

#[derive(Debug)]
pub enum Error {
    NotFound,
    Conflict,
    InvalidTarget,
    Persistence,
}

impl From<DieselError> for Error {
    fn from(error: DieselError) -> Self {
        if horse_postgres_common::is_retryable_serialization_or_deadlock(&error) {
            return Self::Conflict;
        }
        match error {
            DieselError::NotFound => Self::NotFound,
            DieselError::DatabaseError(diesel::result::DatabaseErrorKind::UniqueViolation, _) => {
                Self::Conflict
            }
            _ => Self::Persistence,
        }
    }
}

impl From<observations::Error> for Error {
    fn from(error: observations::Error) -> Self {
        match error {
            observations::Error::NotFound => Self::NotFound,
            observations::Error::Conflict => Self::Conflict,
            observations::Error::Database(error) => error.into(),
            _ => Self::Persistence,
        }
    }
}

fn workflow_error<E>(
    error: WorkflowFailure<bookkeeping_application::workflow_failure::WorkflowRejection, E>,
) -> Error {
    match error {
        WorkflowFailure::NotFound => Error::NotFound,
        WorkflowFailure::Conflict => Error::Conflict,
        WorkflowFailure::Decision(_) => Error::InvalidTarget,
        WorkflowFailure::Infrastructure(_) => Error::Persistence,
    }
}

pub async fn reconcile(
    pool: &PgPool,
    principal: Principal<'_>,
    observation_id: Uuid,
    expected_version: &str,
    target: Target,
) -> Result<LinkedTarget, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Persistence)?;
    conn.transaction::<_, Error, _>(async |conn| {
        let household_id = principal.household_id;
        if !household_postgres::household_access::lock_household_for_update(conn, household_id)
            .await?
        {
            return Err(Error::NotFound);
        }
        let row = observations::lock_reconciliation_source(
            conn,
            &principal,
            observation_id,
            expected_version,
        )
        .await?;
        match target {
            Target::RefundCorrection(correction_id) => {
                let purchase = link_statement_refund_correction_in_transaction(
                    conn,
                    LinkStatementRefundCorrection {
                        household_id: household_id.to_string(),
                        actor_id: principal.member_id.to_string(),
                        correction_id: correction_id.to_string(),
                        source_document_id: row.document_id.to_string(),
                        source_reference: row.source_reference,
                    },
                    &EvidencePostgresOperations,
                    Some(observation_id),
                )
                .await
                .map_err(map_statement_refund_link_error)
                .map_err(workflow_error)?;
                let purchase_id = Uuid::parse_str(&purchase).map_err(|_| Error::Persistence)?;
                Ok(LinkedTarget::RefundCorrection {
                    correction_id,
                    purchase_id,
                })
            }
            Target::LoanOrRepayment {
                ledger_entry_id,
                source_account_id,
            } => {
                link_statement_transfer_in_transaction(
                    conn,
                    PersistLinkStatementTransfer {
                        household_id: household_id.to_string(),
                        actor_id: principal.member_id.to_string(),
                        ledger_entry_id: ledger_entry_id.to_string(),
                        source_document_id: row.document_id.to_string(),
                        source_reference: row.source_reference,
                        source_account_id: source_account_id.to_string(),
                    },
                    &EvidencePostgresOperations,
                    Some(observation_id),
                )
                .await
                .map_err(map_statement_transfer_link_error)
                .map_err(workflow_error)?;
                Ok(LinkedTarget::LoanOrRepayment { ledger_entry_id })
            }
        }
    })
    .await
}
