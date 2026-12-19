use bookkeeping_application::create_and_post_purchase::{
    CreatePurchasePersistence, CreatedPurchase, PurchaseAllocationContext,
    PurchaseItemAllocationRequest,
};
use bookkeeping_application::create_purchase_workflow as application;
pub use bookkeeping_application::simple_purchase::{RecordedItemAllocation, SimplePurchaseDetails};
use bookkeeping_application::{
    purchase_mutations::CreatePurchaseRejection, workflow_failure::WorkflowFailure,
};
use diesel::{ExpressionMethods, OptionalExtension, QueryDsl, result::Error as DieselError};
use diesel_async::RunQueryDsl;
use horse_postgres_common::{TransactionError, with_transaction};
use uuid::Uuid;

use crate::{PgPool, schema::public};
use bookkeeping_postgres::create_purchase::{
    CreatePurchasePersistenceError, PersistCreatePurchase, PurchaseCreationMode,
    persist_create_purchase_with_mode_in_transaction,
};

#[derive(Debug)]
pub enum CreatePurchaseWorkflowAdapterError {
    Database(DieselError),
    Context(crate::purchase_command_context::PurchaseCommandContextError),
    Persistence(CreatePurchasePersistenceError),
    InvalidAllocationContext,
}

#[path = "mcp_create_purchase.rs"]
mod mcp;
pub use mcp::{
    McpPendingPurchase, McpPurchaseConfidence, McpPurchaseError, McpPurchaseEvidence,
    McpPurchaseRequestError, create_mcp_pending_purchase, find_mcp_purchase_registration,
};

pub async fn create_purchase_workflow(
    pool: &PgPool,
    command: application::CreatePurchaseWorkflowCommand,
) -> Result<
    CreatedPurchase,
    WorkflowFailure<CreatePurchaseRejection, CreatePurchaseWorkflowAdapterError>,
> {
    match with_transaction(pool, |conn| {
        Box::pin(async move {
            let mut operations = PgCreatePurchaseOperations {
                conn,
                mode: PurchaseCreationMode::Web,
            };
            application::create_purchase(&mut operations, command)
                .await
                .map_err(TransactionError::Workflow)
        })
    })
    .await
    {
        Ok(result) => Ok(result),
        Err(TransactionError::Workflow(error)) => Err(match error {
            application::CreatePurchaseWorkflowError::Decision(error) => {
                WorkflowFailure::Decision(CreatePurchaseRejection::Domain(error))
            }
            application::CreatePurchaseWorkflowError::AllocationContextMismatch => {
                WorkflowFailure::Infrastructure(
                    CreatePurchaseWorkflowAdapterError::InvalidAllocationContext,
                )
            }
            application::CreatePurchaseWorkflowError::Operations(error) => {
                classify_create_purchase_failure(error)
            }
        }),
        Err(TransactionError::Pool(error)) => Err(WorkflowFailure::Infrastructure(
            CreatePurchaseWorkflowAdapterError::Persistence(CreatePurchasePersistenceError::Pool(
                error.to_string(),
            )),
        )),
        Err(TransactionError::Database(error)) => Err(WorkflowFailure::Infrastructure(
            CreatePurchaseWorkflowAdapterError::Database(error),
        )),
    }
}

fn classify_create_purchase_failure(
    error: CreatePurchaseWorkflowAdapterError,
) -> WorkflowFailure<CreatePurchaseRejection, CreatePurchaseWorkflowAdapterError> {
    match error {
        CreatePurchaseWorkflowAdapterError::Context(
            crate::purchase_command_context::PurchaseCommandContextError::HouseholdNotFound,
        ) => WorkflowFailure::NotFound,
        CreatePurchaseWorkflowAdapterError::Context(
            crate::purchase_command_context::PurchaseCommandContextError::MissingDefaultAllocation
            | crate::purchase_command_context::PurchaseCommandContextError::MissingProductVariant
            | crate::purchase_command_context::PurchaseCommandContextError::MissingAllocationRule,
        ) => WorkflowFailure::Decision(CreatePurchaseRejection::InvalidInput),
        CreatePurchaseWorkflowAdapterError::Persistence(error) => match error {
            CreatePurchasePersistenceError::HouseholdNotFound
            | CreatePurchasePersistenceError::MemberNotFound
            | CreatePurchasePersistenceError::ReferenceNotFound(_) => WorkflowFailure::NotFound,
            CreatePurchasePersistenceError::AccountingPeriodClosed
            | CreatePurchasePersistenceError::IdempotencyConflict
            | CreatePurchasePersistenceError::AllocationRuleMismatch => WorkflowFailure::Conflict,
            CreatePurchasePersistenceError::InvalidUuid(_)
            | CreatePurchasePersistenceError::InvalidOccurredAt
            | CreatePurchasePersistenceError::InvalidIdempotencyKey
            | CreatePurchasePersistenceError::NumericOutOfRange(_)
            | CreatePurchasePersistenceError::InvalidDecision
            | CreatePurchasePersistenceError::ReceiptConfirmationInvalid => {
                WorkflowFailure::Decision(CreatePurchaseRejection::InvalidInput)
            }
            error => WorkflowFailure::Infrastructure(
                CreatePurchaseWorkflowAdapterError::Persistence(error),
            ),
        },
        error => WorkflowFailure::Infrastructure(error),
    }
}

struct PgCreatePurchaseOperations<'a> {
    conn: &'a mut diesel_async::AsyncPgConnection,
    mode: PurchaseCreationMode,
}

impl application::CreatePurchaseOperations for PgCreatePurchaseOperations<'_> {
    type Error = CreatePurchaseWorkflowAdapterError;

    async fn require_active_member(
        &mut self,
        household_id: &str,
        actor_id: &str,
    ) -> Result<(), Self::Error> {
        use public::household_members::dsl as members;

        let household_id = parse_uuid(household_id, "household_id")
            .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?;
        let actor_id = parse_uuid(actor_id, "actor_id")
            .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?;
        let role = members::household_members
            .filter(members::household_id.eq(household_id))
            .filter(members::member_id.eq(actor_id))
            .filter(members::left_at.is_null())
            .select(members::role)
            .first::<String>(&mut *self.conn)
            .await
            .optional()
            .map_err(CreatePurchaseWorkflowAdapterError::Database)?;
        if horse_authorization::authorize(
            role.as_deref(),
            horse_authorization::Operation::FinancialData,
        )
        .is_err()
        {
            return Err(CreatePurchaseWorkflowAdapterError::Persistence(
                CreatePurchasePersistenceError::MemberNotFound,
            ));
        }
        Ok(())
    }

    async fn replay_existing(
        &mut self,
        persistence: &CreatePurchasePersistence,
    ) -> Result<Option<CreatedPurchase>, Self::Error> {
        if persistence.idempotency_key.is_empty() || persistence.idempotency_key.len() > 200 {
            return Err(CreatePurchaseWorkflowAdapterError::Persistence(
                CreatePurchasePersistenceError::InvalidIdempotencyKey,
            ));
        }
        let household_id = parse_uuid(&persistence.household_id, "household_id")
            .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?;
        use public::idempotency_records::dsl as idem;
        let existing = idem::idempotency_records
            .filter(idem::household_id.eq(household_id))
            .filter(idem::operation.eq(self.mode.operation()))
            .filter(idem::key.eq(&persistence.idempotency_key))
            .select((
                idem::request_fingerprint,
                idem::resource_kind,
                idem::resource_id,
            ))
            .first::<(Vec<u8>, String, Uuid)>(&mut *self.conn)
            .await
            .optional()
            .map_err(CreatePurchaseWorkflowAdapterError::Database)?;
        let Some((fingerprint, resource_kind, resource_id)) = existing else {
            return Ok(None);
        };
        if fingerprint.as_slice() != persistence.request_fingerprint || resource_kind != "purchase"
        {
            return Err(CreatePurchaseWorkflowAdapterError::Persistence(
                CreatePurchasePersistenceError::IdempotencyConflict,
            ));
        }
        Ok(Some(CreatedPurchase {
            purchase_id: resource_id.to_string(),
            created: false,
        }))
    }

    async fn load_allocation_context(
        &mut self,
        household_id: &str,
        merchant_key: &str,
        items: &[PurchaseItemAllocationRequest],
    ) -> Result<PurchaseAllocationContext, Self::Error> {
        let household_id = parse_uuid(household_id, "household_id")
            .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?;
        let item_inputs = items
            .iter()
            .map(|item| {
                Ok(
                    crate::purchase_command_context::PurchaseItemAllocationInput {
                        category_id: item
                            .category_id
                            .as_deref()
                            .map(|id| parse_uuid(id, "category_id"))
                            .transpose()
                            .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?,
                        product_variant_id: item
                            .product_variant_id
                            .as_deref()
                            .map(|id| parse_uuid(id, "product_variant_id"))
                            .transpose()
                            .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?,
                        merchant_key: merchant_key.to_owned(),
                        allocations: item
                            .allocations
                            .iter()
                            .map(|allocation| {
                                Ok((
                                    parse_uuid(&allocation.pool_id, "pool_id")
                                        .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?,
                                    allocation.weight,
                                ))
                            })
                            .collect::<Result<Vec<_>, Self::Error>>()?,
                    },
                )
            })
            .collect::<Result<Vec<_>, Self::Error>>()?;
        let context =
            crate::purchase_command_context::load_purchase_command_context_in_transaction(
                &mut *self.conn,
                household_id,
                merchant_key,
                &item_inputs,
            )
            .await
            .map_err(CreatePurchaseWorkflowAdapterError::Context)?;
        Ok(PurchaseAllocationContext {
            allocation_rule_version: context.allocation_rule_version,
            items: context
                .items
                .into_iter()
                .map(|item| {
                    bookkeeping_application::create_and_post_purchase::PurchaseItemAllocationContext {
                        category_id: item.category_id.map(|id| id.to_string()),
                        allocations: item
                            .allocations
                            .into_iter()
                            .map(|allocation| {
                                bookkeeping_application::create_and_post_purchase::ResolvedPurchaseAllocation {
                                    pool_id: allocation.pool_id.to_string(),
                                    weight: allocation.weight,
                                    rule_version: allocation.rule_version,
                                    rule_id: allocation.rule_id.map(|id| id.to_string()),
                                }
                            })
                            .collect(),
                        allocation_override: item.allocation_override,
                    }
                })
                .collect(),
        })
    }

    async fn persist_create(
        &mut self,
        persistence: CreatePurchasePersistence,
        decision: bookkeeping_domain::purchase_commands::CreatePurchaseDecision,
    ) -> Result<CreatedPurchase, Self::Error> {
        let mut cross_context = crate::purchase_creation_context::PurchaseCreationContext;
        let persisted = persist_create_purchase_with_mode_in_transaction(
            &mut *self.conn,
            PersistCreatePurchase {
                household_id: persistence.household_id,
                actor_id: persistence.actor_id,
                idempotency_key: persistence.idempotency_key,
                request_fingerprint: persistence.request_fingerprint,
            },
            decision,
            &mut cross_context,
            self.mode,
        )
        .await
        .map_err(CreatePurchaseWorkflowAdapterError::Persistence)?;
        Ok(CreatedPurchase {
            purchase_id: persisted.purchase_id,
            created: persisted.created,
        })
    }
}

horse_postgres_common::define_parse_uuid!(CreatePurchasePersistenceError, |field, _| {
    CreatePurchasePersistenceError::InvalidUuid(field)
});
