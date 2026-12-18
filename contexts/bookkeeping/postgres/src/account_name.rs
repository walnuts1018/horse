use bookkeeping_application::{
    account_name::{RenameAccountFuture, RenameAccountHandler, RenameAccountRequest},
    create_account::CreatedAccount,
    workflow_failure::WorkflowFailure,
};
use chrono::Utc;
use diesel::{ExpressionMethods, OptionalExtension, QueryDsl, result::Error as DieselError};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use uuid::Uuid;

use crate::{PgPool, schema::public};

pub struct PostgresRenameAccountHandler {
    pool: PgPool,
}

impl PostgresRenameAccountHandler {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug)]
enum RenameError {
    NotFound,
    Conflict,
    Database(DieselError),
    RevisionOverflow,
}

impl From<DieselError> for RenameError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

impl RenameAccountHandler for PostgresRenameAccountHandler {
    fn handle(&self, request: RenameAccountRequest) -> RenameAccountFuture<'_> {
        Box::pin(async move {
            let name = request.name.trim();
            if !bookkeeping_domain::create_account::valid_account_name(name) {
                return Err(WorkflowFailure::Decision(()));
            }
            let mut connection = self
                .pool
                .get()
                .await
                .map_err(|error| WorkflowFailure::Infrastructure(error.to_string()))?;
            (*connection)
                .transaction::<CreatedAccount, RenameError, _>(async move |conn| {
                    use public::{accounts::dsl as accounts, household_events::dsl as events};

                    let account_id = request.account_id;
                    let target = accounts::accounts.filter(accounts::id.eq(account_id));
                    let (household_id, pool_id, current_name, kind, card_last4) = target
                        .for_update()
                        .select((
                            accounts::household_id,
                            accounts::pool_id,
                            accounts::name,
                            accounts::kind,
                            accounts::card_last4,
                        ))
                        .first::<(Uuid, Option<Uuid>, String, String, Option<String>)>(&mut *conn)
                        .await
                        .optional()?
                        .ok_or(RenameError::NotFound)?;

                    let actor_role = household_postgres::household_access::active_member_role(
                        &mut *conn,
                        household_id,
                        request.actor_id,
                    )
                    .await?;
                    if authorize(actor_role.as_deref(), Operation::FinancialData).is_err() {
                        return Err(RenameError::NotFound);
                    }

                    if current_name != name {
                        if current_name != request.expected_name {
                            return Err(RenameError::Conflict);
                        }
                        diesel::update(accounts::accounts.filter(accounts::id.eq(account_id)))
                            .set(accounts::name.eq(name))
                            .execute(&mut *conn)
                            .await?;

                        let revision = events::household_events
                            .filter(events::household_id.eq(household_id))
                            .filter(events::entity_kind.eq("account"))
                            .filter(events::entity_id.eq(account_id))
                            .select(diesel::dsl::max(events::revision))
                            .first::<Option<i64>>(&mut *conn)
                            .await?
                            .unwrap_or(0)
                            .checked_add(1)
                            .ok_or(RenameError::RevisionOverflow)?;
                        horse_postgres_common::insert_ui_change(
                            &mut *conn,
                            household_id,
                            account_id,
                            revision,
                            request.actor_id,
                            Utc::now(),
                            bookkeeping_application::ui_changes::account_renamed(),
                        )
                        .await?;
                    }

                    Ok(CreatedAccount {
                        id: account_id,
                        name: name.to_owned(),
                        kind,
                        card_last4,
                        pool_id,
                    })
                })
                .await
                .map_err(|error| match error {
                    RenameError::NotFound => WorkflowFailure::NotFound,
                    RenameError::Conflict => WorkflowFailure::Conflict,
                    RenameError::Database(error) => {
                        WorkflowFailure::Infrastructure(error.to_string())
                    }
                    RenameError::RevisionOverflow => {
                        WorkflowFailure::Infrastructure("account revision overflow".to_owned())
                    }
                })
        })
    }
}
