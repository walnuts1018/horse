use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::RunQueryDsl;
use household_application::household_query::{HouseholdQuery, HouseholdQueryError};
use uuid::Uuid;

use crate::{AsyncPgConnection, PgPool, schema::public};

#[derive(Debug)]
pub enum HouseholdQueryPersistenceError {
    Pool(String),
    Database(diesel::result::Error),
}

impl From<diesel::result::Error> for HouseholdQueryPersistenceError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn list_household_ids(
    pool: &PgPool,
    actor_id: Uuid,
) -> Result<Vec<Uuid>, HouseholdQueryPersistenceError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|error| HouseholdQueryPersistenceError::Pool(error.to_string()))?;
    list_household_ids_in_connection(&mut conn, actor_id).await
}

async fn list_household_ids_in_connection(
    conn: &mut AsyncPgConnection,
    actor_id: Uuid,
) -> Result<Vec<Uuid>, HouseholdQueryPersistenceError> {
    use public::household_members;

    household_members::table
        .filter(household_members::member_id.eq(actor_id))
        .filter(household_members::left_at.is_null())
        .order_by(household_members::joined_at.asc())
        .select(household_members::household_id)
        .load::<Uuid>(conn)
        .await
        .map_err(Into::into)
}

pub struct ActiveHouseholdSummary {
    pub household_id: Uuid,
    pub name: String,
    pub actor_id: Uuid,
}

pub async fn list_households_for_oidc_subject(
    pool: &PgPool,
    subject: &str,
) -> Result<Vec<ActiveHouseholdSummary>, HouseholdQueryPersistenceError> {
    use public::households;
    let mut conn = pool
        .get()
        .await
        .map_err(|error| HouseholdQueryPersistenceError::Pool(error.to_string()))?;
    let Some(actor_id) =
        crate::household_access::member_id_for_oidc_subject(&mut conn, subject).await?
    else {
        return Ok(Vec::new());
    };
    let ids = list_household_ids_in_connection(&mut conn, actor_id).await?;
    let mut names: std::collections::HashMap<Uuid, String> = households::table
        .filter(households::id.eq_any(&ids))
        .select((households::id, households::name))
        .load::<(Uuid, String)>(&mut conn)
        .await?
        .into_iter()
        .collect();
    Ok(ids
        .into_iter()
        .filter_map(|household_id| {
            names
                .remove(&household_id)
                .map(|name| ActiveHouseholdSummary {
                    household_id,
                    name,
                    actor_id,
                })
        })
        .collect())
}

#[derive(Debug, Clone)]
pub struct PostgresHouseholdQuery {
    pool: PgPool,
}

impl PostgresHouseholdQuery {
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl HouseholdQuery for PostgresHouseholdQuery {
    fn list_household_ids<'a>(
        &'a self,
        actor_id: Uuid,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<Uuid>, HouseholdQueryError>> + Send + 'a>,
    > {
        Box::pin(async move {
            list_household_ids(&self.pool, actor_id)
                .await
                .map_err(|error| HouseholdQueryError::Infrastructure(format!("{error:?}")))
        })
    }

    fn load_household<'a>(
        &'a self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        household_application::household_query::HouseholdReadModel,
                        HouseholdQueryError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            crate::create_household::load_household_workflow(&self.pool, actor_id, household_id)
                .await
                .map_err(|error| match error {
                    household_application::workflow_failure::WorkflowFailure::NotFound => {
                        HouseholdQueryError::HouseholdNotFound
                    }
                    household_application::workflow_failure::WorkflowFailure::Decision(_)
                    | household_application::workflow_failure::WorkflowFailure::Conflict
                    | household_application::workflow_failure::WorkflowFailure::Infrastructure(_) => {
                        HouseholdQueryError::Infrastructure(format!("{error:?}"))
                    }
                })
        })
    }
}
