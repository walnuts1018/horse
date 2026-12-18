use bookkeeping_application::create_and_post_purchase as application;
use bookkeeping_application::workflow_failure::{WorkflowFailure, WorkflowRejection};
use bookkeeping_domain::{AccountingPeriod, YearMonth};
use chrono::{DateTime, Datelike, FixedOffset, Utc};
use diesel::{ExpressionMethods, OptionalExtension, QueryDsl, result::Error as DieselError};
use diesel_async::{AsyncConnection, RunQueryDsl};
use uuid::Uuid;

use crate::PgPool;
use crate::purchase_command_context::{
    PurchaseCommandContextError, PurchaseItemAllocationInput,
    load_purchase_command_context_in_transaction,
};
use bookkeeping_postgres::{
    create_purchase::{
        CreatePurchasePersistenceError, PersistCreatePurchase, PersistedCreatePurchase,
        persist_create_purchase_in_transaction,
    },
    post_purchase::{
        PersistPostPurchase, PersistedPostPurchase, PostPurchasePersistenceError,
        persist_post_purchase_in_transaction,
    },
    post_purchase_loader::{PostPurchaseLoadError, load_post_purchase_command},
    schema::public,
};

#[derive(Debug)]
pub enum CreateAndPostPurchaseError {
    Pool(String),
    Database(DieselError),
    Context(PurchaseCommandContextError),
    Create(CreatePurchasePersistenceError),
    Load(PostPurchaseLoadError),
    Post(PostPurchasePersistenceError),
    CreateDecision(bookkeeping_domain::purchase_commands::CreatePurchaseError),
    PostDecision(bookkeeping_application::PostPurchaseError),
    AllocationContextMismatch,
    CreatedPurchaseMissing,
}

impl From<DieselError> for CreateAndPostPurchaseError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

pub async fn create_and_post_purchase(
    pool: &PgPool,
    command: application::CreateAndPostPurchaseCommand,
) -> Result<application::CreateAndPostPurchaseResult, CreateAndPostPurchaseError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|error| CreateAndPostPurchaseError::Pool(error.to_string()))?;
    (*conn)
        .transaction::<application::CreateAndPostPurchaseResult, CreateAndPostPurchaseError, _>(
            async |conn| {
                let mut operations = PurchaseCreateAndPostOperations { conn };
                application::create_and_post_purchase(&mut operations, command)
                    .await
                    .map_err(map_workflow_error)
            },
        )
        .await
}

pub async fn create_and_post_purchase_workflow(
    pool: &PgPool,
    command: application::CreateAndPostPurchaseCommand,
) -> Result<
    application::CreateAndPostPurchaseResult,
    WorkflowFailure<WorkflowRejection, CreateAndPostPurchaseError>,
> {
    create_and_post_purchase(pool, command)
        .await
        .map_err(classify_create_and_post_failure)
}

fn classify_create_and_post_failure(
    error: CreateAndPostPurchaseError,
) -> WorkflowFailure<WorkflowRejection, CreateAndPostPurchaseError> {
    match error {
        CreateAndPostPurchaseError::Context(PurchaseCommandContextError::HouseholdNotFound) => {
            WorkflowFailure::NotFound
        }
        CreateAndPostPurchaseError::Context(
            PurchaseCommandContextError::MissingDefaultAllocation
            | PurchaseCommandContextError::MissingProductVariant
            | PurchaseCommandContextError::MissingAllocationRule,
        ) => WorkflowFailure::Decision(WorkflowRejection::InvalidInput),
        CreateAndPostPurchaseError::Context(PurchaseCommandContextError::InvalidVersion) => {
            WorkflowFailure::Decision(WorkflowRejection::InvalidInput)
        }
        CreateAndPostPurchaseError::Context(
            error @ (PurchaseCommandContextError::Pool(_)
            | PurchaseCommandContextError::Database(_)),
        ) => WorkflowFailure::Infrastructure(CreateAndPostPurchaseError::Context(error)),
        CreateAndPostPurchaseError::Create(error) => match error {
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
            | CreatePurchasePersistenceError::MissingDefaultAllocation
            | CreatePurchasePersistenceError::SourceAlreadyConfirmedAsCorrection
            | CreatePurchasePersistenceError::InvalidDecision
            | CreatePurchasePersistenceError::ReceiptConfirmationInvalid => {
                WorkflowFailure::Decision(WorkflowRejection::InvalidInput)
            }
            error => WorkflowFailure::Infrastructure(CreateAndPostPurchaseError::Create(error)),
        },
        CreateAndPostPurchaseError::Load(error) => match error {
            PostPurchaseLoadError::MissingPurchase
            | PostPurchaseLoadError::HouseholdMismatch(_) => WorkflowFailure::NotFound,
            PostPurchaseLoadError::AccountingPeriodClosed => WorkflowFailure::Conflict,
            database @ PostPurchaseLoadError::Database(_) => {
                WorkflowFailure::Infrastructure(CreateAndPostPurchaseError::Load(database))
            }
            _ => WorkflowFailure::Decision(WorkflowRejection::InvalidInput),
        },
        CreateAndPostPurchaseError::Post(error) => match error {
            PostPurchasePersistenceError::AccountingPeriodClosed
            | PostPurchasePersistenceError::StalePurchase
            | PostPurchasePersistenceError::IdempotencyConflict => WorkflowFailure::Conflict,
            PostPurchasePersistenceError::HouseholdMismatch => WorkflowFailure::NotFound,
            infrastructure @ (PostPurchasePersistenceError::Pool(_)
            | PostPurchasePersistenceError::Database(_)) => {
                WorkflowFailure::Infrastructure(CreateAndPostPurchaseError::Post(infrastructure))
            }
            _ => WorkflowFailure::Decision(WorkflowRejection::InvalidInput),
        },
        CreateAndPostPurchaseError::CreateDecision(_)
        | CreateAndPostPurchaseError::PostDecision(_) => {
            WorkflowFailure::Decision(WorkflowRejection::InvalidInput)
        }
        CreateAndPostPurchaseError::CreatedPurchaseMissing => WorkflowFailure::NotFound,
        CreateAndPostPurchaseError::AllocationContextMismatch => {
            WorkflowFailure::Infrastructure(CreateAndPostPurchaseError::AllocationContextMismatch)
        }
        error @ (CreateAndPostPurchaseError::Pool(_) | CreateAndPostPurchaseError::Database(_)) => {
            WorkflowFailure::Infrastructure(error)
        }
    }
}

struct PurchaseCreateAndPostOperations<'a> {
    conn: &'a mut diesel_async::AsyncPgConnection,
}

impl application::CreateAndPostPurchaseOperations for PurchaseCreateAndPostOperations<'_> {
    type Error = CreateAndPostPurchaseError;

    async fn lock_accounting_period(
        &mut self,
        household_id: &str,
        occurred_at: DateTime<Utc>,
    ) -> Result<(), Self::Error> {
        use public::accounting_periods::dsl as periods;

        let household_id = parse_uuid(household_id, "household_id")?;
        let tokyo = FixedOffset::east_opt(9 * 60 * 60).ok_or(CreateAndPostPurchaseError::Post(
            PostPurchasePersistenceError::InvalidDecision,
        ))?;
        let local_date = occurred_at.with_timezone(&tokyo).date_naive();
        let period_start = local_date
            .with_day(1)
            .ok_or(CreateAndPostPurchaseError::Post(
                PostPurchasePersistenceError::InvalidDecision,
            ))?;
        bookkeeping_postgres::period_lock::lock_period_writes(self.conn, household_id)
            .await
            .map_err(CreateAndPostPurchaseError::Database)?;
        diesel::insert_into(periods::accounting_periods)
            .values((
                periods::household_id.eq(household_id),
                periods::period_start.eq(period_start),
                periods::status.eq("OPEN"),
                periods::revision.eq(1_i64),
            ))
            .on_conflict((periods::household_id, periods::period_start))
            .do_nothing()
            .execute(&mut *self.conn)
            .await
            .map_err(CreateAndPostPurchaseError::Database)?;
        let (status, revision) = periods::accounting_periods
            .filter(periods::household_id.eq(household_id))
            .filter(periods::period_start.eq(period_start))
            .for_update()
            .select((periods::status, periods::revision))
            .first::<(String, i64)>(&mut *self.conn)
            .await
            .map_err(CreateAndPostPurchaseError::Database)?;
        let year_month = YearMonth::new(
            u16::try_from(local_date.year()).map_err(|_| {
                CreateAndPostPurchaseError::Post(PostPurchasePersistenceError::InvalidDecision)
            })?,
            u8::try_from(local_date.month()).map_err(|_| {
                CreateAndPostPurchaseError::Post(PostPurchasePersistenceError::InvalidDecision)
            })?,
        )
        .map_err(|_| {
            CreateAndPostPurchaseError::Post(PostPurchasePersistenceError::InvalidDecision)
        })?;
        let revision = u64::try_from(revision).map_err(|_| {
            CreateAndPostPurchaseError::Post(PostPurchasePersistenceError::InvalidDecision)
        })?;
        match status.as_str() {
            "OPEN" => AccountingPeriod::open(year_month, revision),
            "CLOSED" => AccountingPeriod::closed(year_month, revision),
            _ => Err(bookkeeping_domain::AccountingPeriodError::InvalidMonth),
        }
        .map_err(|_| {
            CreateAndPostPurchaseError::Post(PostPurchasePersistenceError::InvalidDecision)
        })?;
        Ok(())
    }

    async fn require_active_member(
        &mut self,
        household_id: &str,
        actor_id: &str,
    ) -> Result<(), Self::Error> {
        use public::household_members::dsl as members;

        let household_id = parse_uuid(household_id, "household_id")?;
        let actor_id = parse_uuid(actor_id, "actor_id")?;
        let role = members::household_members
            .filter(members::household_id.eq(household_id))
            .filter(members::member_id.eq(actor_id))
            .filter(members::left_at.is_null())
            .select(members::role)
            .first::<String>(&mut *self.conn)
            .await
            .optional()
            .map_err(CreateAndPostPurchaseError::Database)?;
        if horse_authorization::authorize(
            role.as_deref(),
            horse_authorization::Operation::FinancialData,
        )
        .is_err()
        {
            return Err(CreateAndPostPurchaseError::Create(
                CreatePurchasePersistenceError::MemberNotFound,
            ));
        }
        Ok(())
    }

    async fn load_allocation_context(
        &mut self,
        household_id: &str,
        merchant_key: &str,
        items: &[application::PurchaseItemAllocationRequest],
    ) -> Result<application::PurchaseAllocationContext, Self::Error> {
        let household_id = parse_uuid(household_id, "household_id")?;
        let inputs = items
            .iter()
            .map(|item| {
                Ok(PurchaseItemAllocationInput {
                    category_id: item
                        .category_id
                        .as_deref()
                        .map(|value| parse_uuid(value, "category_id"))
                        .transpose()?,
                    product_variant_id: item
                        .product_variant_id
                        .as_deref()
                        .map(|value| parse_uuid(value, "product_variant_id"))
                        .transpose()?,
                    merchant_key: merchant_key.to_owned(),
                    allocations: item
                        .allocations
                        .iter()
                        .map(|allocation| {
                            Ok((
                                parse_uuid(&allocation.pool_id, "pool_id")?,
                                allocation.weight,
                            ))
                        })
                        .collect::<Result<Vec<_>, CreateAndPostPurchaseError>>()?,
                })
            })
            .collect::<Result<Vec<_>, CreateAndPostPurchaseError>>()?;
        let context = load_purchase_command_context_in_transaction(
            &mut *self.conn,
            household_id,
            merchant_key,
            &inputs,
        )
        .await
        .map_err(CreateAndPostPurchaseError::Context)?;
        Ok(application::PurchaseAllocationContext {
            allocation_rule_version: context.allocation_rule_version,
            items: context
                .items
                .into_iter()
                .map(|item| application::PurchaseItemAllocationContext {
                    category_id: item.category_id.map(|id| id.to_string()),
                    allocations: item
                        .allocations
                        .into_iter()
                        .map(|allocation| application::ResolvedPurchaseAllocation {
                            pool_id: allocation.pool_id.to_string(),
                            weight: allocation.weight,
                            rule_version: allocation.rule_version,
                            rule_id: allocation.rule_id.map(|id| id.to_string()),
                        })
                        .collect(),
                    allocation_override: item.allocation_override,
                })
                .collect(),
        })
    }

    async fn persist_create(
        &mut self,
        persistence: application::CreatePurchasePersistence,
        decision: bookkeeping_domain::purchase_commands::CreatePurchaseDecision,
    ) -> Result<application::CreatedPurchase, Self::Error> {
        let mut cross_context = crate::purchase_creation_context::PurchaseCreationContext;
        let persisted = persist_create_purchase_in_transaction(
            &mut *self.conn,
            PersistCreatePurchase {
                household_id: persistence.household_id,
                actor_id: persistence.actor_id,
                idempotency_key: persistence.idempotency_key,
                request_fingerprint: persistence.request_fingerprint,
            },
            decision,
            &mut cross_context,
        )
        .await
        .map_err(CreateAndPostPurchaseError::Create)?;
        Ok(created_purchase(persisted))
    }

    async fn load_purchase_state(
        &mut self,
        household_id: &str,
        purchase_id: &str,
    ) -> Result<Option<application::CreatedPurchaseState>, Self::Error> {
        use public::purchases::dsl as purchases;

        let household_id = parse_uuid(household_id, "household_id")?;
        let purchase_id = parse_uuid(purchase_id, "purchase_id")?;
        let state = purchases::purchases
            .filter(purchases::household_id.eq(household_id))
            .filter(purchases::id.eq(purchase_id))
            .select((purchases::revision, purchases::status, purchases::merchant))
            .first::<(i64, String, String)>(&mut *self.conn)
            .await
            .optional()
            .map_err(CreateAndPostPurchaseError::Database)?;
        state
            .map(|(revision, status, merchant)| {
                let revision = u64::try_from(revision).map_err(|_| {
                    CreateAndPostPurchaseError::Create(
                        CreatePurchasePersistenceError::NumericOutOfRange("purchase.revision"),
                    )
                })?;
                let lifecycle = match status.as_str() {
                    "DRAFT" => bookkeeping_application::PurchaseLifecycle::Draft,
                    "POSTED" => bookkeeping_application::PurchaseLifecycle::Posted,
                    _ => {
                        return Err(CreateAndPostPurchaseError::Create(
                            CreatePurchasePersistenceError::InvalidDecision,
                        ));
                    }
                };
                Ok(application::CreatedPurchaseState {
                    revision,
                    lifecycle,
                    merchant,
                })
            })
            .transpose()
    }

    async fn load_post_purchase(
        &mut self,
        household_id: &str,
        purchase_id: &str,
        expected_revision: u64,
    ) -> Result<application::LoadedPostPurchase, Self::Error> {
        let loaded = load_post_purchase_command(
            &mut *self.conn,
            household_id,
            purchase_id,
            expected_revision,
            &mut crate::reference_data::UpdatePurchaseItemReferences,
        )
        .await
        .map_err(CreateAndPostPurchaseError::Load)?;
        Ok(application::LoadedPostPurchase {
            command: loaded.command,
            resolved_payments: loaded
                .resolved_payments
                .into_iter()
                .map(|payment| application::ResolvedPostPurchasePayment {
                    line_no: payment.line_no,
                    account_id: payment.account_id,
                    amount: payment.amount,
                    is_fallback: payment.is_fallback,
                })
                .collect(),
        })
    }

    async fn persist_post(
        &mut self,
        persistence: application::PostPurchasePersistence,
        decision: bookkeeping_application::PostPurchaseDecision,
    ) -> Result<application::PostedPurchase, Self::Error> {
        let persisted = persist_post_purchase_in_transaction(
            &mut *self.conn,
            PersistPostPurchase {
                household_id: persistence.household_id,
                actor_id: persistence.actor_id,
                expected_revision: persistence.expected_revision,
                ledger_description: persistence.ledger_description,
                idempotency_key: persistence.idempotency_key,
                request_fingerprint: persistence.request_fingerprint,
                resolved_payments: persistence
                    .resolved_payments
                    .into_iter()
                    .map(|payment| {
                        bookkeeping_postgres::post_purchase_loader::ResolvedPostPurchasePayment {
                            line_no: payment.line_no,
                            account_id: payment.account_id,
                            amount: payment.amount,
                            is_fallback: payment.is_fallback,
                        }
                    })
                    .collect(),
            },
            decision,
        )
        .await
        .map_err(CreateAndPostPurchaseError::Post)?;
        Ok(posted_purchase(persisted))
    }
}

fn map_workflow_error(
    error: application::CreateAndPostPurchaseError<CreateAndPostPurchaseError>,
) -> CreateAndPostPurchaseError {
    match error {
        application::CreateAndPostPurchaseError::CreateDecision(error) => {
            CreateAndPostPurchaseError::CreateDecision(error)
        }
        application::CreateAndPostPurchaseError::PostDecision(error) => {
            CreateAndPostPurchaseError::PostDecision(error)
        }
        application::CreateAndPostPurchaseError::AllocationContextMismatch => {
            CreateAndPostPurchaseError::AllocationContextMismatch
        }
        application::CreateAndPostPurchaseError::CreatedPurchaseMissing => {
            CreateAndPostPurchaseError::CreatedPurchaseMissing
        }
        application::CreateAndPostPurchaseError::Operations(error) => error,
    }
}

fn parse_uuid(value: &str, field: &'static str) -> Result<Uuid, CreateAndPostPurchaseError> {
    Uuid::parse_str(value).map_err(|_| {
        CreateAndPostPurchaseError::Create(CreatePurchasePersistenceError::InvalidUuid(field))
    })
}

fn created_purchase(value: PersistedCreatePurchase) -> application::CreatedPurchase {
    application::CreatedPurchase {
        purchase_id: value.purchase_id,
        created: value.created,
    }
}

fn posted_purchase(value: PersistedPostPurchase) -> application::PostedPurchase {
    application::PostedPurchase {
        purchase_id: value.purchase_id,
    }
}
