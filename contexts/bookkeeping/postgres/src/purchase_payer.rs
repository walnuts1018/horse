use bookkeeping_domain::purchase_payer::{PaymentIdentifierOwner, PurchasePayer};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, QueryableByName,
    result::Error,
    sql_types::{Nullable, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use crate::{
    AsyncPgConnection,
    schema::public::{household_members, purchase_payers},
};

pub async fn persist_purchase_payer(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    payer: PurchasePayer,
) -> Result<(), Error> {
    let (kind, member_id) = writable_payer(conn, household_id, payer).await?;

    diesel::insert_into(purchase_payers::table)
        .values((
            purchase_payers::purchase_id.eq(purchase_id),
            purchase_payers::household_id.eq(household_id),
            purchase_payers::kind.eq(kind),
            purchase_payers::member_id.eq(member_id),
        ))
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn load_purchase_payer(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
) -> Result<Option<PurchasePayer>, Error> {
    let value = purchase_payers::table
        .find(purchase_id)
        .filter(purchase_payers::household_id.eq(household_id))
        .select((purchase_payers::kind, purchase_payers::member_id))
        .first::<(String, Option<Uuid>)>(conn)
        .await
        .optional()?;
    value
        .map(|(kind, member_id)| decode_payer(&kind, member_id))
        .transpose()
}

pub async fn load_purchase_payers(
    conn: &mut AsyncPgConnection,
    household_ids: &[Uuid],
    purchase_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, PurchasePayer>, Error> {
    let values = purchase_payers::table
        .filter(purchase_payers::household_id.eq_any(household_ids))
        .filter(purchase_payers::purchase_id.eq_any(purchase_ids))
        .select((
            purchase_payers::purchase_id,
            purchase_payers::kind,
            purchase_payers::member_id,
        ))
        .load::<(Uuid, String, Option<Uuid>)>(conn)
        .await?;
    values
        .into_iter()
        .map(|(id, kind, member_id)| decode_payer(&kind, member_id).map(|payer| (id, payer)))
        .collect()
}

pub async fn update_purchase_payer(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    payer: PurchasePayer,
) -> Result<(), Error> {
    let (kind, member_id) = writable_payer(conn, household_id, payer).await?;
    diesel::update(
        purchase_payers::table
            .find(purchase_id)
            .filter(purchase_payers::household_id.eq(household_id)),
    )
    .set((
        purchase_payers::kind.eq(kind),
        purchase_payers::member_id.eq(member_id),
    ))
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(QueryableByName)]
struct IdentifierOwnerRow {
    #[diesel(sql_type = Text)]
    label: String,
    #[diesel(sql_type = Text)]
    kind: String,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    member_id: Option<Uuid>,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    used_by_member_id: Option<Uuid>,
}

pub async fn find_payment_identifier_owner(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    label: &str,
) -> Result<Option<PaymentIdentifierOwner>, Error> {
    Ok(find_payment_identifier_snapshot(conn, household_id, label)
        .await?
        .map(|entry| entry.owner))
}

pub struct PaymentIdentifierSnapshot {
    pub label: String,
    pub owner: PaymentIdentifierOwner,
}

pub async fn find_payment_identifier_snapshot(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    label: &str,
) -> Result<Option<PaymentIdentifierSnapshot>, Error> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 120 {
        return Ok(None);
    }
    let row = diesel::sql_query(
        "SELECT label, kind, member_id, used_by_member_id
         FROM payment_identifiers p
         WHERE household_id = $1 AND lower(label) = lower($2)
           AND (member_id IS NULL OR EXISTS (
             SELECT 1 FROM household_members hm
             WHERE hm.household_id = p.household_id AND hm.member_id = p.member_id AND hm.left_at IS NULL
           ))",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Text, _>(label)
    .get_result::<IdentifierOwnerRow>(conn)
    .await
    .optional()?;
    row.map(|row| {
        Ok(PaymentIdentifierSnapshot {
            label: row.label,
            owner: PaymentIdentifierOwner {
                payer: decode_payer(&row.kind, row.member_id)?,
                used_by_member_id: row.used_by_member_id,
            },
        })
    })
    .transpose()
}

async fn writable_payer(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    payer: PurchasePayer,
) -> Result<(&'static str, Option<Uuid>), Error> {
    Ok(match payer {
        PurchasePayer::Member(member_id) => {
            require_active_household_member(conn, household_id, member_id).await?;
            ("MEMBER", Some(member_id))
        }
        PurchasePayer::Shared => ("SHARED", None),
        PurchasePayer::Unknown => ("UNKNOWN", None),
    })
}

async fn require_active_household_member(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    member_id: Uuid,
) -> Result<(), Error> {
    household_members::table
        .find((household_id, member_id))
        .filter(household_members::left_at.is_null())
        .select(household_members::member_id)
        .first::<Uuid>(conn)
        .await?;
    Ok(())
}

pub(crate) fn encode_payer(payer: PurchasePayer) -> (&'static str, Option<Uuid>) {
    match payer {
        PurchasePayer::Member(member_id) => ("MEMBER", Some(member_id)),
        PurchasePayer::Shared => ("SHARED", None),
        PurchasePayer::Unknown => ("UNKNOWN", None),
    }
}

pub(crate) fn decode_payer(kind: &str, member_id: Option<Uuid>) -> Result<PurchasePayer, Error> {
    match (kind, member_id) {
        ("MEMBER", Some(member_id)) => Ok(PurchasePayer::Member(member_id)),
        ("SHARED", None) => Ok(PurchasePayer::Shared),
        ("UNKNOWN", None) => Ok(PurchasePayer::Unknown),
        _ => Err(Error::DeserializationError("invalid purchase payer".into())),
    }
}
