use std::future::Future;

use chrono::{DateTime, Utc};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, dsl::now, result::Error as DieselError,
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use serde_json::Value;
use uuid::Uuid;

use bookkeeping_domain::purchase_commands::{
    CreateSharedPurchaseDraftCommand, DraftReference, DraftReferenceKind,
    GetSharedPurchaseDraftCommand, SharedPurchaseDraftError, UpdateSharedPurchaseDraftCommand,
    decide_create_shared_purchase_draft, decide_get_shared_purchase_draft,
    decide_update_shared_purchase_draft, validate_shared_purchase_draft_payload,
};

use crate::{PgPool, schema::public};
use household_postgres::household_access;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedPurchaseDraft {
    pub id: String,
    pub household_id: String,
    pub revision: i64,
    pub payload: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateSharedPurchaseDraftResult {
    pub draft: SharedPurchaseDraft,
    pub conflict: bool,
}

#[derive(Debug)]
pub enum SharedPurchaseDraftPersistenceError {
    Pool(String),
    Database(DieselError),
    InvalidUuid(&'static str),
    InvalidWorkflow(SharedPurchaseDraftError),
    InvalidPayload(&'static str),
    HouseholdNotFound,
    DraftNotFound,
    RevisionOutOfRange,
}

impl From<DieselError> for SharedPurchaseDraftPersistenceError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

type DraftRow = (Uuid, Uuid, i64, Value, DateTime<Utc>, DateTime<Utc>);

pub trait SharedDraftReferenceData: Send {
    fn find_references(
        &mut self,
        conn: &mut crate::AsyncPgConnection,
        household_id: Uuid,
        kind: DraftReferenceKind,
        ids: &[Uuid],
    ) -> impl Future<Output = Result<Vec<Uuid>, DieselError>> + Send;
}

pub async fn create_shared_purchase_draft<C: SharedDraftReferenceData>(
    pool: &PgPool,
    actor_id: &str,
    household_id: &str,
    payload: &str,
    reference_data: &mut C,
) -> Result<SharedPurchaseDraft, SharedPurchaseDraftPersistenceError> {
    let actor_id = parse_uuid(actor_id, "actor_id")?;
    let household_id = parse_uuid(household_id, "household_id")?;
    let (canonical_payload, references) = parse_payload(payload)?;
    let draft_id = Uuid::now_v7();
    let decision = decide_create_shared_purchase_draft(CreateSharedPurchaseDraftCommand {
        actor_id: actor_id.to_string(),
        household_id: household_id.to_string(),
        draft_id: draft_id.to_string(),
        payload: payload.to_owned(),
        references,
    })
    .map_err(SharedPurchaseDraftPersistenceError::InvalidWorkflow)?;

    let mut pooled = pool
        .get()
        .await
        .map_err(|error| SharedPurchaseDraftPersistenceError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<SharedPurchaseDraft, SharedPurchaseDraftPersistenceError, _>(
            async move |conn| {
                validate_household_and_membership(conn, household_id, actor_id).await?;
                validate_references(conn, household_id, &decision.references, reference_data)
                    .await?;
                use public::shared_purchase_drafts::dsl as drafts;
                diesel::insert_into(public::shared_purchase_drafts::table)
                    .values((
                        drafts::id.eq(draft_id),
                        drafts::household_id.eq(household_id),
                        drafts::revision.eq(1_i64),
                        drafts::payload.eq(serde_json::from_str::<Value>(&canonical_payload)
                            .map_err(|_| {
                                SharedPurchaseDraftPersistenceError::InvalidPayload(
                                    "payload must be a JSON object",
                                )
                            })?),
                    ))
                    .execute(&mut *conn)
                    .await?;
                load_draft(conn, draft_id)
                    .await?
                    .ok_or(SharedPurchaseDraftPersistenceError::DraftNotFound)
            },
        )
        .await
}

pub async fn get_shared_purchase_draft(
    pool: &PgPool,
    actor_id: &str,
    draft_id: &str,
) -> Result<SharedPurchaseDraft, SharedPurchaseDraftPersistenceError> {
    let decision = decide_get_shared_purchase_draft(GetSharedPurchaseDraftCommand {
        actor_id: actor_id.to_owned(),
        draft_id: draft_id.to_owned(),
    })
    .map_err(SharedPurchaseDraftPersistenceError::InvalidWorkflow)?;
    let actor_id = parse_uuid(&decision.actor_id, "actor_id")?;
    let draft_id = parse_uuid(&decision.draft_id, "draft_id")?;
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| SharedPurchaseDraftPersistenceError::Pool(error.to_string()))?;
    let conn = &mut *pooled;
    let draft = load_draft(conn, draft_id)
        .await?
        .ok_or(SharedPurchaseDraftPersistenceError::DraftNotFound)?;
    validate_membership(
        conn,
        Uuid::parse_str(&draft.household_id).expect("database UUID"),
        actor_id,
    )
    .await?;
    Ok(draft)
}

pub async fn update_shared_purchase_draft<C: SharedDraftReferenceData>(
    pool: &PgPool,
    actor_id: &str,
    draft_id: &str,
    expected_revision: i64,
    payload: &str,
    reference_data: &mut C,
) -> Result<UpdateSharedPurchaseDraftResult, SharedPurchaseDraftPersistenceError> {
    let decision = decide_update_shared_purchase_draft(UpdateSharedPurchaseDraftCommand {
        actor_id: actor_id.to_owned(),
        draft_id: draft_id.to_owned(),
        expected_revision,
        payload: payload.to_owned(),
        references: Vec::new(),
    })
    .map_err(SharedPurchaseDraftPersistenceError::InvalidWorkflow)?;
    let actor_id = parse_uuid(&decision.actor_id, "actor_id")?;
    let draft_id = parse_uuid(&decision.draft_id, "draft_id")?;
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| SharedPurchaseDraftPersistenceError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<UpdateSharedPurchaseDraftResult, SharedPurchaseDraftPersistenceError, _>(
            async move |conn| {
                use public::shared_purchase_drafts::dsl as drafts;
                let current = public::shared_purchase_drafts::table
                    .filter(drafts::id.eq(draft_id))
                    .for_update()
                    .select((
                        drafts::id,
                        drafts::household_id,
                        drafts::revision,
                        drafts::payload,
                        drafts::created_at,
                        drafts::updated_at,
                    ))
                    .first::<DraftRow>(conn)
                    .await
                    .optional()?
                    .ok_or(SharedPurchaseDraftPersistenceError::DraftNotFound)?;
                validate_membership(conn, current.1, actor_id).await?;
                if current.2 != decision.expected_revision {
                    return Ok(UpdateSharedPurchaseDraftResult {
                        draft: draft_from_row(current),
                        conflict: true,
                    });
                }

                let (canonical_payload, references) = parse_payload(&decision.payload)?;
                validate_shared_purchase_draft_payload(&decision.payload, &references)
                    .map_err(SharedPurchaseDraftPersistenceError::InvalidWorkflow)?;
                validate_references(conn, current.1, &references, reference_data).await?;
                let revision = current
                    .2
                    .checked_add(1)
                    .ok_or(SharedPurchaseDraftPersistenceError::RevisionOutOfRange)?;
                let payload = serde_json::from_str::<Value>(&canonical_payload).map_err(|_| {
                    SharedPurchaseDraftPersistenceError::InvalidPayload(
                        "payload must be a JSON object",
                    )
                })?;
                diesel::update(
                    public::shared_purchase_drafts::table.filter(drafts::id.eq(draft_id)),
                )
                .set((
                    drafts::revision.eq(revision),
                    drafts::payload.eq(payload),
                    drafts::updated_at.eq(now),
                ))
                .execute(&mut *conn)
                .await?;
                let updated = load_draft(conn, draft_id)
                    .await?
                    .ok_or(SharedPurchaseDraftPersistenceError::DraftNotFound)?;
                Ok(UpdateSharedPurchaseDraftResult {
                    draft: updated,
                    conflict: false,
                })
            },
        )
        .await
}

async fn validate_household_and_membership(
    conn: &mut crate::AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<(), SharedPurchaseDraftPersistenceError> {
    if !household_access::household_exists(conn, household_id).await? {
        return Err(SharedPurchaseDraftPersistenceError::HouseholdNotFound);
    }
    validate_membership(conn, household_id, actor_id).await
}

async fn validate_membership(
    conn: &mut crate::AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<(), SharedPurchaseDraftPersistenceError> {
    let role = household_access::active_member_role(conn, household_id, actor_id).await?;
    if authorize(role.as_deref(), Operation::FinancialData).is_err() {
        return Err(SharedPurchaseDraftPersistenceError::DraftNotFound);
    }
    Ok(())
}

async fn validate_references<C: SharedDraftReferenceData>(
    conn: &mut crate::AsyncPgConnection,
    household_id: Uuid,
    references: &[DraftReference],
    reference_data: &mut C,
) -> Result<(), SharedPurchaseDraftPersistenceError> {
    for kind in [
        DraftReferenceKind::Account,
        DraftReferenceKind::Category,
        DraftReferenceKind::Pool,
        DraftReferenceKind::ProductVariant,
        DraftReferenceKind::Member,
    ] {
        let ids = references
            .iter()
            .filter(|reference| reference.kind == kind)
            .map(|reference| parse_uuid(&reference.id, "payload_reference"))
            .collect::<Result<Vec<_>, _>>()?;
        if ids.is_empty() {
            continue;
        }
        let found = reference_data
            .find_references(conn, household_id, kind, &ids)
            .await?;
        if found.len() != ids.len() {
            return Err(SharedPurchaseDraftPersistenceError::InvalidPayload(
                reference_error(kind),
            ));
        }
    }
    Ok(())
}

async fn load_draft(
    conn: &mut crate::AsyncPgConnection,
    draft_id: Uuid,
) -> Result<Option<SharedPurchaseDraft>, SharedPurchaseDraftPersistenceError> {
    use public::shared_purchase_drafts::dsl as drafts;
    let row = public::shared_purchase_drafts::table
        .filter(drafts::id.eq(draft_id))
        .select((
            drafts::id,
            drafts::household_id,
            drafts::revision,
            drafts::payload,
            drafts::created_at,
            drafts::updated_at,
        ))
        .first::<DraftRow>(conn)
        .await
        .optional()?;
    Ok(row.map(draft_from_row))
}

fn draft_from_row(row: DraftRow) -> SharedPurchaseDraft {
    SharedPurchaseDraft {
        id: row.0.to_string(),
        household_id: row.1.to_string(),
        revision: row.2,
        payload: row.3.to_string(),
        created_at: row.4,
        updated_at: row.5,
    }
}

fn parse_payload(
    payload: &str,
) -> Result<(String, Vec<DraftReference>), SharedPurchaseDraftPersistenceError> {
    use DraftReferenceKind::{Account, Category, Pool, ProductVariant};
    if payload.is_empty() || payload.len() > 256 * 1024 {
        return Err(SharedPurchaseDraftPersistenceError::InvalidPayload(
            "shared purchase draft payload has invalid size",
        ));
    }
    let root: Value = serde_json::from_str(payload).map_err(|_| {
        SharedPurchaseDraftPersistenceError::InvalidPayload(
            "shared purchase draft payload must be a JSON object",
        )
    })?;
    let object = root
        .as_object()
        .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
            "shared purchase draft payload must be a JSON object",
        ))?;
    check_keys(
        object,
        &[
            "merchant",
            "occurredAt",
            "paymentAccountId",
            "paymentAllocations",
            "paymentAutoTotal",
            "paymentAmountManuallyEdited",
            "itemName",
            "itemAmount",
            "selectedProductVariantId",
            "categoryId",
            "items",
            "recording",
        ],
    )?;
    for field in [
        "merchant",
        "occurredAt",
        "itemName",
        "itemAmount",
        "categoryId",
    ] {
        required_string(object, field)?;
    }
    for field in ["paymentAccountId", "selectedProductVariantId"] {
        optional_string(object, field)?;
    }
    for field in ["paymentAutoTotal", "paymentAmountManuallyEdited"] {
        if let Some(value) = object.get(field)
            && !value.is_boolean()
        {
            return Err(SharedPurchaseDraftPersistenceError::InvalidPayload(
                "optional payment fields must be booleans",
            ));
        }
    }
    let mut references = Vec::new();
    add_reference(object, "paymentAccountId", Account, &mut references)?;
    add_reference(
        object,
        "selectedProductVariantId",
        ProductVariant,
        &mut references,
    )?;
    add_reference(object, "categoryId", Category, &mut references)?;

    if let Some(allocations) = object.get("paymentAllocations") {
        let allocations =
            allocations
                .as_array()
                .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
                    "paymentAllocations must be an array",
                ))?;
        for allocation in allocations {
            let allocation = allocation.as_object().ok_or(
                SharedPurchaseDraftPersistenceError::InvalidPayload(
                    "payment allocation must be an object",
                ),
            )?;
            check_keys(allocation, &["paymentAccountId", "amountYen"])?;
            required_string(allocation, "paymentAccountId")?;
            required_string(allocation, "amountYen")?;
            add_reference(allocation, "paymentAccountId", Account, &mut references)?;
        }
    }

    if let Some(recording) = object.get("recording") {
        let recording =
            recording
                .as_object()
                .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
                    "recording must be an object",
                ))?;
        check_keys(
            recording,
            &["payer", "paymentIdentifier", "memberAllocations"],
        )?;
        optional_string(recording, "paymentIdentifier")?;
        add_member_allocations(recording, &mut references)?;
        if let Some(payer) = recording.get("payer") {
            let payer =
                payer
                    .as_object()
                    .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
                        "payer must be an object",
                    ))?;
            check_keys(payer, &["kind", "memberId"])?;
            match required_string(payer, "kind")? {
                "MEMBER" => add_member_reference(payer, &mut references)?,
                "SHARED" | "UNKNOWN" if !payer.contains_key("memberId") => {}
                _ => {
                    return Err(SharedPurchaseDraftPersistenceError::InvalidPayload(
                        "invalid purchase draft payer",
                    ));
                }
            }
        }
    }

    let items = object.get("items").and_then(Value::as_array).ok_or(
        SharedPurchaseDraftPersistenceError::InvalidPayload("items must be an array"),
    )?;
    for item in items {
        let item = item
            .as_object()
            .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
                "purchase draft item must be an object",
            ))?;
        check_keys(
            item,
            &[
                "key",
                "name",
                "amount",
                "quantity",
                "quantityUnit",
                "categoryId",
                "productVariantId",
                "allocations",
                "memberAllocations",
            ],
        )?;
        for field in ["key", "name", "amount", "categoryId"] {
            required_string(item, field)?;
        }
        for field in ["quantity", "quantityUnit", "productVariantId"] {
            optional_string(item, field)?;
        }
        add_reference(item, "categoryId", Category, &mut references)?;
        add_reference(item, "productVariantId", ProductVariant, &mut references)?;
        add_member_allocations(item, &mut references)?;
        let allocations = item.get("allocations").and_then(Value::as_array).ok_or(
            SharedPurchaseDraftPersistenceError::InvalidPayload("allocations must be an array"),
        )?;
        for allocation in allocations {
            let allocation = allocation.as_object().ok_or(
                SharedPurchaseDraftPersistenceError::InvalidPayload("allocation must be an object"),
            )?;
            check_keys(allocation, &["poolId", "weight"])?;
            required_string(allocation, "poolId")?;
            if !allocation.get("weight").is_some_and(Value::is_number) {
                return Err(SharedPurchaseDraftPersistenceError::InvalidPayload(
                    "allocation weight must be a finite number",
                ));
            }
            add_reference(allocation, "poolId", Pool, &mut references)?;
        }
    }

    references
        .sort_by(|left, right| (left.kind as u8, &left.id).cmp(&(right.kind as u8, &right.id)));
    references.dedup();
    let canonical = serde_json::to_string(&root).map_err(|_| {
        SharedPurchaseDraftPersistenceError::InvalidPayload(
            "could not encode shared purchase draft payload",
        )
    })?;
    Ok((canonical, references))
}

fn add_member_allocations(
    object: &serde_json::Map<String, Value>,
    references: &mut Vec<DraftReference>,
) -> Result<(), SharedPurchaseDraftPersistenceError> {
    let Some(allocations) = object.get("memberAllocations") else {
        return Ok(());
    };
    let allocations =
        allocations
            .as_array()
            .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
                "memberAllocations must be an array",
            ))?;
    for allocation in allocations {
        let allocation =
            allocation
                .as_object()
                .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
                    "member allocation must be an object",
                ))?;
        check_keys(allocation, &["memberId", "weight"])?;
        if !allocation
            .get("weight")
            .and_then(Value::as_i64)
            .is_some_and(|weight| (0..=i64::from(i32::MAX)).contains(&weight))
        {
            return Err(SharedPurchaseDraftPersistenceError::InvalidPayload(
                "member allocation weight must be a non-negative integer",
            ));
        }
        add_member_reference(allocation, references)?;
    }
    Ok(())
}

fn add_member_reference(
    object: &serde_json::Map<String, Value>,
    references: &mut Vec<DraftReference>,
) -> Result<(), SharedPurchaseDraftPersistenceError> {
    let member_id = required_string(object, "memberId")?;
    let id = Uuid::parse_str(member_id)
        .ok()
        .filter(|id| !id.is_nil())
        .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
            "invalid purchase draft member",
        ))?;
    references.push(DraftReference {
        kind: DraftReferenceKind::Member,
        id: id.to_string(),
    });
    Ok(())
}

fn check_keys(
    object: &serde_json::Map<String, Value>,
    allowed: &[&str],
) -> Result<(), SharedPurchaseDraftPersistenceError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(SharedPurchaseDraftPersistenceError::InvalidPayload(
            "unsupported purchase draft field",
        ));
    }
    Ok(())
}

fn required_string<'a>(
    object: &'a serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, SharedPurchaseDraftPersistenceError> {
    object.get(field).and_then(Value::as_str).ok_or(
        SharedPurchaseDraftPersistenceError::InvalidPayload(
            "required purchase draft field must be a string",
        ),
    )
}

fn optional_string<'a>(
    object: &'a serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<Option<&'a str>, SharedPurchaseDraftPersistenceError> {
    object
        .get(field)
        .map(|value| {
            value
                .as_str()
                .ok_or(SharedPurchaseDraftPersistenceError::InvalidPayload(
                    "optional purchase draft field must be a string",
                ))
        })
        .transpose()
}

fn add_reference(
    object: &serde_json::Map<String, Value>,
    field: &'static str,
    kind: DraftReferenceKind,
    references: &mut Vec<DraftReference>,
) -> Result<(), SharedPurchaseDraftPersistenceError> {
    if let Some(value) = optional_string(object, field)?
        && !value.is_empty()
    {
        let id = Uuid::parse_str(value).map_err(|_| {
            SharedPurchaseDraftPersistenceError::InvalidPayload(
                "invalid purchase draft reference UUID",
            )
        })?;
        references.push(DraftReference {
            kind,
            id: id.to_string(),
        });
    }
    Ok(())
}

fn reference_error(kind: DraftReferenceKind) -> &'static str {
    match kind {
        DraftReferenceKind::Account => "account reference does not belong to household",
        DraftReferenceKind::Category => "category reference does not belong to household",
        DraftReferenceKind::Pool => "pool reference does not belong to household",
        DraftReferenceKind::Member => "member reference does not belong to household",
        DraftReferenceKind::ProductVariant => {
            "product variant reference does not belong to household"
        }
    }
}

horse_postgres_common::define_parse_uuid!(SharedPurchaseDraftPersistenceError, |field, _| {
    SharedPurchaseDraftPersistenceError::InvalidUuid(field)
});
