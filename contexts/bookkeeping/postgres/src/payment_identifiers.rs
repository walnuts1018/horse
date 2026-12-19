use async_trait::async_trait;
use bookkeeping_application::payment_identifiers::{
    ManagePaymentIdentifiers, PaymentIdentifier, PaymentIdentifiers, PaymentIdentifiersError,
};
use bookkeeping_domain::purchase_payer::PaymentIdentifierOwner;
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, Selectable, SelectableHelper,
    result::{DatabaseErrorKind, Error},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use household_postgres::household_access::{
    active_member_role, lock_household_for_update, member_ids_for_household,
};
use uuid::Uuid;

use crate::{
    AsyncPgConnection, PgPool,
    purchase_payer::{decode_payer, encode_payer},
    schema::public::payment_identifiers as identifiers,
};

pub struct PostgresPaymentIdentifiers(PgPool);

impl PostgresPaymentIdentifiers {
    pub fn new(pool: PgPool) -> Self {
        Self(pool)
    }
}

struct StoreError(PaymentIdentifiersError);

impl From<PaymentIdentifiersError> for StoreError {
    fn from(error: PaymentIdentifiersError) -> Self {
        Self(error)
    }
}

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        match error {
            Error::DatabaseError(DatabaseErrorKind::UniqueViolation, ref info)
                if info.constraint_name() == Some("payment_identifiers_household_label_idx") =>
            {
                Self(PaymentIdentifiersError::DuplicateLabel)
            }
            _ => Self(PaymentIdentifiersError::Infrastructure(error.to_string())),
        }
    }
}

#[derive(Selectable, diesel::Queryable)]
#[diesel(table_name = identifiers)]
struct IdentifierRow {
    id: Uuid,
    label: String,
    kind: String,
    member_id: Option<Uuid>,
    used_by_member_id: Option<Uuid>,
}

impl IdentifierRow {
    fn into_identifier(self) -> Result<PaymentIdentifier, StoreError> {
        Ok(PaymentIdentifier {
            id: self.id,
            label: self.label,
            owner: PaymentIdentifierOwner {
                payer: decode_payer(&self.kind, self.member_id)?,
                used_by_member_id: self.used_by_member_id,
            },
        })
    }
}

async fn require_manager(
    conn: &mut AsyncPgConnection,
    scope: ManagePaymentIdentifiers,
) -> Result<(), StoreError> {
    let role = active_member_role(conn, scope.household_id, scope.actor_id).await?;
    authorize(role.as_deref(), Operation::ManageHousehold)
        .map_err(|_| PaymentIdentifiersError::NotFound)?;
    Ok(())
}

#[async_trait]
impl PaymentIdentifiers for PostgresPaymentIdentifiers {
    async fn list(
        &self,
        scope: ManagePaymentIdentifiers,
    ) -> Result<Vec<PaymentIdentifier>, PaymentIdentifiersError> {
        let mut conn = self.0.get().await.map_err(pool_error)?;
        conn.transaction(async move |conn| {
            require_manager(conn, scope).await?;
            identifiers::table
                .filter(identifiers::household_id.eq(scope.household_id))
                .order_by((identifiers::label, identifiers::id))
                .select(IdentifierRow::as_select())
                .load::<IdentifierRow>(conn)
                .await?
                .into_iter()
                .map(IdentifierRow::into_identifier)
                .collect()
        })
        .await
        .map_err(|error: StoreError| error.0)
    }

    async fn save(
        &self,
        scope: ManagePaymentIdentifiers,
        id: Option<Uuid>,
        label: String,
        owner: PaymentIdentifierOwner,
    ) -> Result<PaymentIdentifier, PaymentIdentifiersError> {
        let mut conn = self.0.get().await.map_err(pool_error)?;
        conn.transaction(async move |conn| {
            if !lock_household_for_update(conn, scope.household_id).await? {
                return Err(PaymentIdentifiersError::NotFound.into());
            }
            require_manager(conn, scope).await?;
            let label = label.trim();
            if label.is_empty() || label.chars().count() > 120 || label.contains(char::is_control) {
                return Err(PaymentIdentifiersError::InvalidLabel.into());
            }
            let (kind, member_id) = encode_payer(owner.payer);
            let member_ids = [member_id, owner.used_by_member_id]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
            let active =
                member_ids_for_household(conn, scope.household_id, &member_ids, true, true).await?;
            if !member_ids
                .iter()
                .all(|member_id| active.contains(member_id))
            {
                return Err(PaymentIdentifiersError::InvalidMember.into());
            }
            let values = (
                identifiers::label.eq(label),
                identifiers::kind.eq(kind),
                identifiers::member_id.eq(member_id),
                identifiers::used_by_member_id.eq(owner.used_by_member_id),
            );
            let row = if let Some(id) = id {
                diesel::update(
                    identifiers::table
                        .find(id)
                        .filter(identifiers::household_id.eq(scope.household_id)),
                )
                .set(values)
                .returning(IdentifierRow::as_returning())
                .get_result::<IdentifierRow>(conn)
                .await
                .optional()?
                .ok_or(PaymentIdentifiersError::NotFound)?
            } else {
                diesel::insert_into(identifiers::table)
                    .values((
                        identifiers::id.eq(Uuid::new_v4()),
                        identifiers::household_id.eq(scope.household_id),
                        values,
                    ))
                    .returning(IdentifierRow::as_returning())
                    .get_result::<IdentifierRow>(conn)
                    .await?
            };
            row.into_identifier()
        })
        .await
        .map_err(|error: StoreError| error.0)
    }

    async fn delete(
        &self,
        scope: ManagePaymentIdentifiers,
        id: Uuid,
    ) -> Result<(), PaymentIdentifiersError> {
        let mut conn = self.0.get().await.map_err(pool_error)?;
        conn.transaction(async move |conn| {
            require_manager(conn, scope).await?;
            let rows = diesel::delete(
                identifiers::table
                    .find(id)
                    .filter(identifiers::household_id.eq(scope.household_id)),
            )
            .execute(conn)
            .await?;
            if rows != 1 {
                return Err(PaymentIdentifiersError::NotFound.into());
            }
            Ok(())
        })
        .await
        .map_err(|error: StoreError| error.0)
    }
}

fn pool_error(error: impl std::fmt::Display) -> PaymentIdentifiersError {
    PaymentIdentifiersError::Infrastructure(error.to_string())
}
