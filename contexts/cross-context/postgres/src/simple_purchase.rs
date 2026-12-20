use bookkeeping_application::{
    create_and_post_purchase::CreatedPurchase,
    simple_purchase::{EditPendingPurchase, RecordSimplePurchase, SimplePurchaseMode},
    ui_changes::{purchase_created, purchase_updated},
    workflow_failure::{WorkflowFailure, WorkflowRejection},
};
use bookkeeping_domain::{
    MAX_YEN,
    purchase_commands::{ExistingItemAllocationEdit, PurchaseAllocationEdit},
    purchase_payer::PurchasePayer,
    review::ReviewOrigin,
};
use bookkeeping_postgres::{
    period_lock::is_period_frozen,
    purchase_payer::{
        find_payment_identifier_owner, load_purchase_payer, persist_purchase_payer,
        update_purchase_payer,
    },
    simple_purchase::{insert_purchase, insert_purchase_item, update_purchase_item},
};
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Utc};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, delete, insert_into, result::Error, update,
};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TransactionError, insert_ui_change, with_transaction,
};
use household_postgres::{
    MemberAllocationError, MemberAllocationIssue, MemberAllocationWeight,
    PurchaseItemAllocationRequest,
    member_allocation::{load_saved_purchase_allocations, persist_replacement_member_allocations},
    persist_purchase_member_allocations,
};
use uuid::Uuid;

use crate::schema::public::{
    evidence_links, idempotency_records, purchase_item_member_allocations, purchase_items,
    purchase_member_allocation_weights, purchases,
};

type Failure = WorkflowFailure<WorkflowRejection, String>;
type TxError = TransactionError<Failure>;

pub async fn record_simple_purchase(
    pool: &PgPool,
    command: RecordSimplePurchase,
) -> Result<CreatedPurchase, Failure> {
    with_transaction(pool, move |conn| {
        Box::pin(record_simple_purchase_in_transaction(
            conn,
            command,
            SimplePurchaseMode::ConfirmedByUser,
        ))
    })
    .await
    .map_err(|error| match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error) => WorkflowFailure::Infrastructure(error.to_string()),
        TransactionError::Pool(error) => WorkflowFailure::Infrastructure(error.to_string()),
    })
}

pub(crate) async fn record_simple_purchase_in_transaction(
    conn: &mut AsyncPgConnection,
    command: RecordSimplePurchase,
    mode: SimplePurchaseMode,
) -> Result<CreatedPurchase, TxError> {
    let purchase = command.purchase;
    let details = command.details;
    validate_input(&purchase, &details, &command.idempotency_key)?;

    let household_id = command.household_id;
    let actor_id = command.actor_id;
    if !household_postgres::household_access::lock_household_for_share(conn, household_id).await? {
        return Err(TransactionError::Workflow(WorkflowFailure::NotFound));
    }
    let role =
        household_postgres::household_access::active_member_role(conn, household_id, actor_id)
            .await?;
    authorize(role.as_deref(), Operation::FinancialData)
        .map_err(|_| TransactionError::Workflow(WorkflowFailure::NotFound))?;

    let purchase_id =
        Uuid::parse_str(purchase.purchase_id.as_str()).map_err(|_| invalid_input())?;
    let (operation, origin) = match mode {
        SimplePurchaseMode::ConfirmedByUser => ("record_simple_purchase", ReviewOrigin::Human),
        SimplePurchaseMode::AwaitingReview => ("mcp.create_purchase_draft", ReviewOrigin::Agent),
    };
    let inserted = insert_into(idempotency_records::table)
        .values((
            idempotency_records::household_id.eq(household_id),
            idempotency_records::operation.eq(operation),
            idempotency_records::key.eq(&command.idempotency_key),
            idempotency_records::request_fingerprint.eq(command.request_fingerprint.as_slice()),
            idempotency_records::resource_kind.eq("purchase"),
            idempotency_records::resource_id.eq(purchase_id),
        ))
        .on_conflict_do_nothing()
        .execute(conn)
        .await?;
    if inserted == 0 {
        let (fingerprint, existing_id) = idempotency_records::table
            .find((household_id, operation, &command.idempotency_key))
            .select((
                idempotency_records::request_fingerprint,
                idempotency_records::resource_id,
            ))
            .first::<(Vec<u8>, Uuid)>(conn)
            .await?;
        if fingerprint.as_slice() != command.request_fingerprint {
            return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
        }
        return Ok(CreatedPurchase {
            purchase_id: existing_id.to_string(),
            created: false,
        });
    }

    let occurred_at = purchase.occurred_at.value();
    let period = tokyo_month_start(occurred_at)?;
    if is_period_frozen(conn, household_id, period).await? {
        return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
    }

    let inferred = match (mode, details.payer, details.payment_identifier.as_deref()) {
        (SimplePurchaseMode::AwaitingReview, None, Some(label)) => {
            find_payment_identifier_owner(conn, household_id, label).await?
        }
        _ => None,
    };
    let payer = PurchasePayer::resolve(details.payer, inferred);
    let confirmed =
        matches!(mode, SimplePurchaseMode::ConfirmedByUser) && payer != PurchasePayer::Unknown;
    insert_purchase(
        conn,
        household_id,
        actor_id,
        purchase_id,
        &purchase,
        confirmed,
        origin,
    )
    .await?;
    persist_purchase_payer(conn, household_id, purchase_id, payer)
        .await
        .map_err(|error| {
            if matches!(error, Error::NotFound) {
                return invalid_input();
            }
            TransactionError::Database(error)
        })?;
    let mut items = Vec::with_capacity(purchase.items.len());
    for (item, allocation) in purchase.items.iter().zip(details.item_allocations) {
        let item_id = Uuid::parse_str(item.item_id.as_str()).map_err(|_| invalid_input())?;
        insert_purchase_item(
            conn,
            household_id,
            purchase_id,
            item_id,
            item,
            allocation.amount,
            origin,
        )
        .await?;
        items.push(PurchaseItemAllocationRequest {
            item_id,
            amount_yen: allocation.amount.value(),
            allocations: member_weights(allocation.weights).collect(),
        });
    }
    let allocations: Vec<_> = member_weights(details.allocations).collect();
    persist_purchase_member_allocations(
        conn,
        household_id,
        purchase_id,
        occurred_at,
        &allocations,
        &items,
    )
    .await
    .map_err(|error| match error {
        MemberAllocationError::Database(error) => TransactionError::Database(error),
        _ => invalid_input(),
    })?;
    insert_ui_change(
        conn,
        household_id,
        purchase_id,
        1,
        actor_id,
        Utc::now(),
        purchase_created(),
    )
    .await?;
    Ok(CreatedPurchase {
        purchase_id: purchase_id.to_string(),
        created: true,
    })
}

fn validate_input(
    purchase: &bookkeeping_domain::purchase_commands::CreatePurchaseCommand,
    details: &bookkeeping_application::simple_purchase::SimplePurchaseDetails,
    idempotency_key: &str,
) -> Result<(), TxError> {
    if !purchase.payments.is_empty()
        || purchase.source_document_id.is_some()
        || purchase.source_reference.is_some()
        || purchase.receipt_candidate_id.is_some()
        || purchase.manual_amount_override_reason.is_some()
        || details.item_allocations.len() != purchase.items.len()
        || purchase.merchant.chars().count() > 240
        || !(1..=100).contains(&purchase.items.len())
        || !(1..=200).contains(&idempotency_key.len())
        || idempotency_key.trim() != idempotency_key
        || idempotency_key.chars().any(char::is_control)
        || purchase.items.iter().any(|item| {
            let length = item.name.trim().chars().count();
            !(1..=240).contains(&length) || !item.requested_allocations.is_empty()
        })
        || purchase
            .items
            .iter()
            .zip(&details.item_allocations)
            .any(|(item, allocation)| item.amount_yen != allocation.amount.magnitude())
        || details
            .item_allocations
            .iter()
            .map(|item| item.amount.value())
            .sum::<i64>()
            .abs()
            > MAX_YEN
    {
        return Err(invalid_input());
    }
    Ok(())
}

pub async fn edit_pending_purchase(
    pool: &PgPool,
    command: EditPendingPurchase,
) -> Result<CreatedPurchase, Failure> {
    with_transaction(pool, move |conn| {
        Box::pin(replace_purchase_in_transaction(conn, command, false))
    })
    .await
    .map_err(|error| match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error) => WorkflowFailure::Infrastructure(error.to_string()),
        TransactionError::Pool(error) => WorkflowFailure::Infrastructure(error.to_string()),
    })
}

pub(crate) async fn replace_purchase_in_transaction(
    conn: &mut AsyncPgConnection,
    command: EditPendingPurchase,
    approved: bool,
) -> Result<CreatedPurchase, TxError> {
    let submitted = command.submitted;
    let purchase = submitted.purchase;
    let details = submitted.details;
    validate_input(&purchase, &details, &submitted.idempotency_key)?;
    if command.expected_revision < 1 {
        return Err(invalid_input());
    }
    let next_revision = command
        .expected_revision
        .checked_add(1)
        .ok_or_else(invalid_input)?;
    let household_id = submitted.household_id;
    let actor_id = submitted.actor_id;
    if !household_postgres::household_access::lock_household_for_share(conn, household_id).await? {
        return Err(TransactionError::Workflow(WorkflowFailure::NotFound));
    }
    let role =
        household_postgres::household_access::active_member_role(conn, household_id, actor_id)
            .await?;
    authorize(role.as_deref(), Operation::FinancialData)
        .map_err(|_| TransactionError::Workflow(WorkflowFailure::NotFound))?;
    let purchase_id =
        Uuid::parse_str(purchase.purchase_id.as_str()).map_err(|_| invalid_input())?;
    let purchase_row = purchases::table
        .find(purchase_id)
        .filter(purchases::household_id.eq(household_id))
        .for_update()
        .select((
            purchases::occurred_at,
            purchases::revision,
            purchases::status,
            purchases::review_status,
        ))
        .first::<(DateTime<Utc>, i64, String, String)>(conn)
        .await
        .optional()?
        .ok_or(TransactionError::Workflow(WorkflowFailure::NotFound))?;
    let Some(previous_payer) = load_purchase_payer(conn, household_id, purchase_id).await? else {
        return Err(TransactionError::Workflow(WorkflowFailure::NotFound));
    };
    let operation = if approved {
        "apply_purchase_correction_proposal"
    } else {
        "edit_pending_purchase"
    };
    let inserted = insert_into(idempotency_records::table)
        .values((
            idempotency_records::household_id.eq(household_id),
            idempotency_records::operation.eq(operation),
            idempotency_records::key.eq(&submitted.idempotency_key),
            idempotency_records::request_fingerprint.eq(submitted.request_fingerprint.as_slice()),
            idempotency_records::resource_kind.eq("purchase"),
            idempotency_records::resource_id.eq(purchase_id),
        ))
        .on_conflict_do_nothing()
        .execute(conn)
        .await?;
    if inserted == 0 {
        let (fingerprint, id) = idempotency_records::table
            .find((household_id, operation, &submitted.idempotency_key))
            .select((
                idempotency_records::request_fingerprint,
                idempotency_records::resource_id,
            ))
            .first::<(Vec<u8>, Uuid)>(conn)
            .await?;
        if fingerprint.as_slice() != submitted.request_fingerprint || id != purchase_id {
            return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
        }
        return Ok(CreatedPurchase {
            purchase_id: purchase_id.to_string(),
            created: false,
        });
    }
    let occurred_at = purchase.occurred_at.value();
    let (status, review_status) = if approved {
        ("POSTED", "confirmed")
    } else {
        ("DRAFT", "pending")
    };
    if purchase_row.1 != command.expected_revision
        || purchase_row.2 != status
        || purchase_row.3 != review_status
        || is_period_frozen(conn, household_id, tokyo_month_start(purchase_row.0)?).await?
        || is_period_frozen(conn, household_id, tokyo_month_start(occurred_at)?).await?
    {
        return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
    }

    let item_ids = purchase_items::table
        .filter(purchase_items::household_id.eq(household_id))
        .filter(purchase_items::purchase_id.eq(purchase_id))
        .select(purchase_items::id)
        .load::<Uuid>(conn)
        .await?
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let submitted_ids = purchase
        .items
        .iter()
        .map(|item| Uuid::parse_str(item.item_id.as_str()).map_err(|_| invalid_input()))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    if submitted_ids.len() != purchase.items.len()
        || command
            .existing_items
            .keys()
            .any(|id| !item_ids.contains(id))
    {
        return Err(invalid_input());
    }
    let preserved_items = command
        .existing_items
        .into_iter()
        .filter_map(|(id, edit)| (edit == ExistingItemAllocationEdit::Preserve).then_some(id))
        .collect::<Vec<_>>();
    let preserve_purchase = matches!(&command.allocation_edit, PurchaseAllocationEdit::Preserve);
    let allocations = match command.allocation_edit {
        PurchaseAllocationEdit::Preserve | PurchaseAllocationEdit::HouseholdDefault => Vec::new(),
        PurchaseAllocationEdit::Explicit(weights) => weights,
    };
    let saved = load_saved_purchase_allocations(
        conn,
        household_id,
        purchase_id,
        preserve_purchase,
        &preserved_items,
    )
    .await
    .map_err(member_allocation_error)?;
    let removed_ids: Vec<_> = item_ids.difference(&submitted_ids).copied().collect();
    if approved && !removed_ids.is_empty() {
        return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
    }
    if !removed_ids.is_empty() {
        let has_evidence = diesel::select(diesel::dsl::exists(
            evidence_links::table
                .filter(evidence_links::household_id.eq(household_id))
                .filter(evidence_links::purchase_id.eq(purchase_id))
                .filter(evidence_links::item_id.eq_any(removed_ids.iter().copied().map(Some))),
        ))
        .get_result::<bool>(conn)
        .await?;
        if has_evidence {
            return Err(TransactionError::Workflow(WorkflowFailure::Conflict));
        }
        delete(purchase_items::table.filter(purchase_items::id.eq_any(removed_ids)))
            .execute(conn)
            .await?;
    }

    if let Some(payer) = details.payer.filter(|payer| *payer != previous_payer) {
        update_purchase_payer(conn, household_id, purchase_id, payer)
            .await
            .map_err(|error| {
                if matches!(error, Error::NotFound) {
                    invalid_input()
                } else {
                    TransactionError::Database(error)
                }
            })?;
    }
    update(purchases::table.find(purchase_id))
        .set((
            purchases::occurred_at.eq(occurred_at),
            purchases::date_precision.eq(match purchase.date_precision {
                bookkeeping_domain::purchase_commands::DatePrecision::DateOnly => "DATE_ONLY",
                bookkeeping_domain::purchase_commands::DatePrecision::DateTime => "DATE_TIME",
            }),
            purchases::merchant.eq(purchase.merchant.trim()),
            purchases::revision.eq(next_revision),
            purchases::updated_at.eq(Utc::now()),
        ))
        .execute(conn)
        .await?;
    delete(
        purchase_item_member_allocations::table
            .filter(purchase_item_member_allocations::household_id.eq(household_id))
            .filter(purchase_item_member_allocations::purchase_id.eq(purchase_id)),
    )
    .execute(conn)
    .await?;
    delete(
        purchase_member_allocation_weights::table
            .filter(purchase_member_allocation_weights::household_id.eq(household_id))
            .filter(purchase_member_allocation_weights::purchase_id.eq(purchase_id)),
    )
    .execute(conn)
    .await?;
    let mut items = Vec::with_capacity(purchase.items.len());
    for (item, allocation) in purchase.items.iter().zip(details.item_allocations) {
        let id = Uuid::parse_str(item.item_id.as_str()).map_err(|_| invalid_input())?;
        if item_ids.contains(&id) {
            update_purchase_item(conn, household_id, purchase_id, id, item, allocation.amount)
                .await?;
        } else {
            insert_purchase_item(
                conn,
                household_id,
                purchase_id,
                id,
                item,
                allocation.amount,
                ReviewOrigin::Human,
            )
            .await?;
        }
        items.push(PurchaseItemAllocationRequest {
            item_id: id,
            amount_yen: allocation.amount.value(),
            allocations: member_weights(allocation.weights).collect(),
        });
    }
    let allocations = member_weights(allocations).collect::<Vec<_>>();
    persist_replacement_member_allocations(
        conn,
        household_id,
        purchase_id,
        occurred_at,
        &allocations,
        &items,
        saved,
    )
    .await
    .map_err(member_allocation_error)?;
    insert_ui_change(
        conn,
        household_id,
        purchase_id,
        next_revision,
        actor_id,
        Utc::now(),
        purchase_updated(["occurredAt", "merchant", "payer", "items"]),
    )
    .await?;
    Ok(CreatedPurchase {
        purchase_id: purchase_id.to_string(),
        created: false,
    })
}

fn tokyo_month_start(occurred_at: DateTime<Utc>) -> Result<NaiveDate, TxError> {
    occurred_at
        .with_timezone(&FixedOffset::east_opt(9 * 3600).expect("valid Tokyo offset"))
        .date_naive()
        .with_day(1)
        .ok_or_else(invalid_input)
}

fn member_weights(weights: Vec<(Uuid, i32)>) -> impl Iterator<Item = MemberAllocationWeight> {
    weights
        .into_iter()
        .map(|(member_id, weight)| MemberAllocationWeight { member_id, weight })
}

fn member_allocation_error(error: MemberAllocationError) -> TxError {
    match error {
        MemberAllocationError::Database(error) => TransactionError::Database(error),
        MemberAllocationError::Invalid(MemberAllocationIssue::FormerMemberFallback) => {
            TransactionError::Workflow(WorkflowFailure::Decision(
                WorkflowRejection::ActiveAllocationRequired,
            ))
        }
        _ => invalid_input(),
    }
}

fn invalid_input() -> TxError {
    TransactionError::Workflow(WorkflowFailure::Decision(WorkflowRejection::InvalidInput))
}
