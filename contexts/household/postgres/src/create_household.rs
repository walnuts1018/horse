use chrono::{DateTime, Utc};
use diesel::{
    ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl, dsl::now,
    result::Error as DieselError,
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use household_application::create_household::{
    self, CreateHouseholdCommand, CreateHouseholdDecision, CreateHouseholdError,
};
use household_application::ports::{CreateHouseholdPortError, CreatedHousehold, HouseholdStore};
use household_application::workflow_failure::{WorkflowFailure, WorkflowRejection};
use uuid::Uuid;

use crate::{PgPool, schema::public};

pub use household_application::household_query::{
    HouseholdAccountReadModel, HouseholdAllocationReadModel, HouseholdCategoryReadModel,
    HouseholdFundingShareReadModel, HouseholdMemberReadModel, HouseholdPoolReadModel,
    HouseholdReadModel,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedHousehold {
    pub household_id: String,
}

#[derive(Debug)]
pub enum CreateHouseholdPersistenceError {
    Pool(String),
    Database(DieselError),
    InvalidUuid,
    InvalidWorkflow(CreateHouseholdError),
    HouseholdNotFound,
    MemberNotFound,
    InvalidPersistedData,
}

impl From<DieselError> for CreateHouseholdPersistenceError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

impl From<CreateHouseholdError> for CreateHouseholdPersistenceError {
    fn from(error: CreateHouseholdError) -> Self {
        Self::InvalidWorkflow(error)
    }
}

pub async fn load_household(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<HouseholdReadModel, CreateHouseholdPersistenceError> {
    load_household_inner(pool, actor_id, household_id).await
}

pub async fn load_household_workflow(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<HouseholdReadModel, WorkflowFailure<WorkflowRejection, CreateHouseholdPersistenceError>>
{
    load_household_inner(pool, actor_id, household_id)
        .await
        .map_err(|error| match error {
            CreateHouseholdPersistenceError::InvalidWorkflow(_)
            | CreateHouseholdPersistenceError::InvalidUuid => {
                WorkflowFailure::Decision(WorkflowRejection::InvalidInput)
            }
            CreateHouseholdPersistenceError::HouseholdNotFound
            | CreateHouseholdPersistenceError::MemberNotFound => WorkflowFailure::NotFound,
            error => WorkflowFailure::Infrastructure(error),
        })
}

async fn load_household_inner(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<HouseholdReadModel, CreateHouseholdPersistenceError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|error| CreateHouseholdPersistenceError::Pool(error.to_string()))?;
    use public::{
        accounts, allocation_defaults, categories, household_members, households, members, pools,
    };

    let household = households::table
        .filter(households::id.eq(household_id))
        .select((
            households::id,
            households::name,
            households::revision,
            households::default_allocation_version,
            households::created_at,
            households::updated_at,
        ))
        .first::<(Uuid, String, i64, i64, DateTime<Utc>, DateTime<Utc>)>(&mut *conn)
        .await
        .optional()?
        .ok_or(CreateHouseholdPersistenceError::HouseholdNotFound)?;
    let active_member = diesel::select(diesel::dsl::exists(
        household_members::table
            .filter(household_members::household_id.eq(household_id))
            .filter(household_members::member_id.eq(actor_id))
            .filter(household_members::left_at.is_null()),
    ))
    .get_result::<bool>(&mut *conn)
    .await?;
    if !active_member {
        return Err(CreateHouseholdPersistenceError::MemberNotFound);
    }

    let member_rows = household_members::table
        .inner_join(members::table.on(household_members::member_id.eq(members::id)))
        .filter(household_members::household_id.eq(household_id))
        .filter(household_members::left_at.is_null())
        .order_by(household_members::joined_at.asc())
        .select((
            members::id,
            members::display_name,
            household_members::role,
            household_members::display_name_override,
            members::oidc_subject,
        ))
        .load::<(Uuid, String, String, Option<String>, String)>(&mut *conn)
        .await?
        .into_iter()
        .map(
            |(id, display_name, role, display_name_override, subject)| HouseholdMemberReadModel {
                id,
                display_name: display_name_override.unwrap_or(display_name),
                login_linked: !subject.starts_with("invite:"),
                role,
            },
        )
        .collect();

    let account_rows = accounts::table
        .filter(accounts::household_id.eq(household_id))
        .order_by(accounts::created_at.asc())
        .select((
            accounts::id,
            accounts::name,
            accounts::kind,
            accounts::card_last4,
            accounts::pool_id,
        ))
        .load::<(Uuid, String, String, Option<String>, Option<Uuid>)>(&mut *conn)
        .await?
        .into_iter()
        .map(
            |(id, name, kind, card_last4, pool_id)| HouseholdAccountReadModel {
                id,
                name,
                kind,
                card_last4,
                pool_id,
            },
        )
        .collect();

    let category_rows = categories::table
        .filter(categories::household_id.eq(household_id))
        .order_by(categories::name.asc())
        .then_order_by(categories::id.asc())
        .select((
            categories::id,
            categories::parent_id,
            categories::name,
            categories::archived,
        ))
        .load::<(Uuid, Option<Uuid>, String, bool)>(&mut *conn)
        .await?
        .into_iter()
        .map(
            |(id, parent_id, name, archived)| HouseholdCategoryReadModel {
                id,
                parent_id,
                name,
                archived,
            },
        )
        .collect();

    let pool_rows = pools::table
        .filter(pools::household_id.eq(household_id))
        .order_by(pools::created_at.asc())
        .select((
            pools::id,
            pools::name,
            pools::kind,
            pools::current_funding_version,
        ))
        .load::<(Uuid, String, String, Option<i32>)>(&mut *conn)
        .await?;
    let defaults = allocation_defaults::table
        .filter(allocation_defaults::household_id.eq(household_id))
        .filter(allocation_defaults::version.eq(household.3))
        .select((allocation_defaults::pool_id, allocation_defaults::weight))
        .load::<(Uuid, i64)>(&mut *conn)
        .await?
        .into_iter()
        .collect::<std::collections::HashMap<_, _>>();
    let pool_names = pool_rows
        .iter()
        .map(|(id, name, _, _)| (*id, name.clone()))
        .collect::<std::collections::HashMap<_, _>>();
    let default_allocation = pool_rows
        .iter()
        .filter_map(|(id, _, _, _)| {
            defaults.get(id).map(|weight| HouseholdAllocationReadModel {
                pool_id: *id,
                pool_name: pool_names[id].clone(),
                weight: *weight,
            })
        })
        .collect();
    let active_pool_versions: std::collections::HashSet<(Uuid, i32)> = pool_rows
        .iter()
        .filter_map(|(id, _, _, version)| version.map(|version| (*id, version)))
        .collect();
    let mut rules_by_pool_version: std::collections::HashMap<
        (Uuid, i32),
        (Option<Uuid>, Option<String>),
    > = std::collections::HashMap::new();
    let mut shares_by_pool_version: std::collections::HashMap<
        (Uuid, i32),
        Vec<HouseholdFundingShareReadModel>,
    > = std::collections::HashMap::new();
    if !active_pool_versions.is_empty() {
        use public::{pool_funding_rules, pool_funding_shares};
        let active_pool_ids: Vec<Uuid> = active_pool_versions
            .iter()
            .map(|(pool_id, _)| *pool_id)
            .collect();
        let rule_rows = pool_funding_rules::table
            .filter(pool_funding_rules::household_id.eq(household_id))
            .filter(pool_funding_rules::pool_id.eq_any(&active_pool_ids))
            .select((
                pool_funding_rules::pool_id,
                pool_funding_rules::version,
                pool_funding_rules::owner_member_id,
                pool_funding_rules::settlement_policy,
            ))
            .load::<(Uuid, i32, Option<Uuid>, Option<String>)>(&mut *conn)
            .await?;
        for (pool_id, version, owner_id, policy) in rule_rows {
            if active_pool_versions.contains(&(pool_id, version)) {
                rules_by_pool_version.insert((pool_id, version), (owner_id, policy));
            }
        }

        let share_rows = pool_funding_shares::table
            .inner_join(members::table.on(pool_funding_shares::member_id.eq(members::id)))
            .filter(pool_funding_shares::household_id.eq(household_id))
            .filter(pool_funding_shares::pool_id.eq_any(&active_pool_ids))
            .order_by((
                pool_funding_shares::pool_id.asc(),
                pool_funding_shares::member_id.asc(),
            ))
            .select((
                pool_funding_shares::pool_id,
                pool_funding_shares::version,
                pool_funding_shares::member_id,
                members::display_name,
                pool_funding_shares::weight,
            ))
            .load::<(Uuid, i32, Uuid, String, i64)>(&mut *conn)
            .await?;
        for (pool_id, version, member_id, member_name, weight) in share_rows {
            if rules_by_pool_version.contains_key(&(pool_id, version)) {
                shares_by_pool_version
                    .entry((pool_id, version))
                    .or_default()
                    .push(HouseholdFundingShareReadModel {
                        member_id,
                        member_name,
                        weight,
                    });
            }
        }
    }

    let mut pool_models = Vec::with_capacity(pool_rows.len());
    for (id, name, kind, funding_version) in pool_rows {
        let default_share_weight = defaults.get(&id).copied().unwrap_or_default();
        let funding_rule_version = funding_version.unwrap_or_default();
        let (owner_member_id, settlement_policy) = funding_version
            .and_then(|version| rules_by_pool_version.get(&(id, version)).cloned())
            .unwrap_or((None, None));
        let funding_shares = funding_version
            .and_then(|version| shares_by_pool_version.remove(&(id, version)))
            .unwrap_or_default();
        if !matches!(kind.as_str(), "PERSONAL" | "SHARED")
            || settlement_policy
                .as_deref()
                .is_some_and(|value| !matches!(value, "BALANCE_TO_STANDARD" | "REIMBURSE_PERSONAL"))
        {
            return Err(CreateHouseholdPersistenceError::InvalidPersistedData);
        }
        pool_models.push(HouseholdPoolReadModel {
            id,
            name,
            kind,
            default_share_weight,
            funding_shares,
            funding_rule_version,
            owner_member_id,
            settlement_policy,
        });
    }

    Ok(HouseholdReadModel {
        id: household.0,
        name: household.1,
        revision: household.2,
        members: member_rows,
        pools: pool_models,
        accounts: account_rows,
        categories: category_rows,
        default_allocation,
        created_at: household.4,
        updated_at: household.5,
    })
}

pub async fn persist_create_household(
    pool: &PgPool,
    command: CreateHouseholdCommand,
) -> Result<PersistedHousehold, CreateHouseholdPersistenceError> {
    let decision = create_household::decide_create_household(command)?;
    let household_id = persist_create_household_decision(pool, decision).await?;
    Ok(PersistedHousehold { household_id })
}

async fn persist_create_household_decision(
    pool: &PgPool,
    decision: CreateHouseholdDecision,
) -> Result<String, CreateHouseholdPersistenceError> {
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| CreateHouseholdPersistenceError::Pool(error.to_string()))?;
    pooled
        .transaction::<Uuid, CreateHouseholdPersistenceError, _>(async |conn| {
            insert_household(conn, &decision).await
        })
        .await
        .map(|id| id.to_string())
}

async fn insert_household(
    conn: &mut crate::AsyncPgConnection,
    decision: &CreateHouseholdDecision,
) -> Result<Uuid, CreateHouseholdPersistenceError> {
    let actor_id = decision.actor_id.value();
    let household_id = Uuid::new_v4();
    use public::household_members::dsl as members;
    use public::households::dsl as households;
    use public::members::dsl as people;

    diesel::insert_into(households::households)
        .values((
            households::id.eq(household_id),
            households::name.eq(decision.name.as_str()),
            households::revision.eq(1_i64),
            households::default_allocation_version.eq(1_i64),
            households::created_at.eq(now),
            households::updated_at.eq(now),
        ))
        .execute(&mut *conn)
        .await?;

    diesel::insert_into(members::household_members)
        .values((
            members::household_id.eq(household_id),
            members::member_id.eq(actor_id),
            members::role.eq("OWNER"),
        ))
        .execute(&mut *conn)
        .await?;

    for member_name in &decision.member_names {
        let member_id = Uuid::new_v4();
        let subject = format!("invite:{member_id}");
        diesel::insert_into(people::members)
            .values((
                people::id.eq(member_id),
                people::oidc_subject.eq(subject),
                people::display_name.eq(member_name.as_str()),
                people::created_at.eq(now),
            ))
            .execute(&mut *conn)
            .await?;
        diesel::insert_into(members::household_members)
            .values((
                members::household_id.eq(household_id),
                members::member_id.eq(member_id),
            ))
            .execute(&mut *conn)
            .await?;
    }

    horse_postgres_common::insert_ui_change(
        conn,
        household_id,
        household_id,
        1_i64,
        actor_id,
        Utc::now(),
        create_household::household_created_change(),
    )
    .await?;

    Ok(household_id)
}

#[derive(Debug)]
pub enum McpCreateHouseholdError {
    LoginRequired,
    InvalidInput,
    Conflict,
    ReplayUnavailable,
    Persistence(CreateHouseholdPersistenceError),
}

impl From<DieselError> for McpCreateHouseholdError {
    fn from(error: DieselError) -> Self {
        Self::Persistence(error.into())
    }
}

impl From<CreateHouseholdPersistenceError> for McpCreateHouseholdError {
    fn from(error: CreateHouseholdPersistenceError) -> Self {
        Self::Persistence(error)
    }
}

pub struct McpCreatedHousehold {
    pub household_id: Uuid,
    pub name: String,
    pub created: bool,
}

#[derive(diesel::QueryableByName)]
struct PreviousCreation {
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Uuid>)]
    household_id: Option<Uuid>,
    #[diesel(sql_type = diesel::sql_types::Text)]
    requested_name: String,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    current_name: Option<String>,
}

pub async fn create_household_for_mcp(
    pool: &PgPool,
    oidc_subject: &str,
    name: String,
    idempotency_key: Uuid,
) -> Result<McpCreatedHousehold, McpCreateHouseholdError> {
    use diesel::sql_types::{Text, Uuid as SqlUuid};

    if idempotency_key.is_nil() || oidc_subject.starts_with("invite:") {
        return Err(McpCreateHouseholdError::InvalidInput);
    }
    let mut conn = pool
        .get()
        .await
        .map_err(|error| CreateHouseholdPersistenceError::Pool(error.to_string()))?;
    conn.transaction::<_, McpCreateHouseholdError, _>(async |conn| {
        use public::members;

        // 所属先がない利用者も作成できるため、本人の行をロックして同じ操作の再送と新規作成を直列化する。
        let actor_id = members::table
            .filter(members::oidc_subject.eq(oidc_subject))
            .select(members::id)
            .for_no_key_update()
            .first::<Uuid>(conn)
            .await
            .optional()?
            .ok_or(McpCreateHouseholdError::LoginRequired)?;
        let decision = create_household::decide_create_household(CreateHouseholdCommand {
            actor_id: actor_id.into(),
            name,
            member_names: Vec::new(),
        })
        .map_err(|_| McpCreateHouseholdError::InvalidInput)?;
        let previous = diesel::sql_query(
            "SELECT request.household_id, request.requested_name,
                    CASE WHEN hm.member_id IS NOT NULL THEN h.name END AS current_name
             FROM mcp_household_creation_requests request
             LEFT JOIN households h ON h.id = request.household_id
             LEFT JOIN household_members hm ON hm.household_id = h.id
                  AND hm.member_id = request.actor_id AND hm.left_at IS NULL
             WHERE request.actor_id = $1 AND request.idempotency_key = $2",
        )
        .bind::<SqlUuid, _>(actor_id)
        .bind::<SqlUuid, _>(idempotency_key)
        .get_result::<PreviousCreation>(conn)
        .await
        .optional()?;
        if let Some(previous) = previous {
            if previous.requested_name != decision.name.as_str() {
                return Err(McpCreateHouseholdError::Conflict);
            }
            let (Some(household_id), Some(name)) = (previous.household_id, previous.current_name)
            else {
                return Err(McpCreateHouseholdError::ReplayUnavailable);
            };
            return Ok(McpCreatedHousehold {
                household_id,
                name,
                created: false,
            });
        }
        let household_id = insert_household(conn, &decision).await?;
        diesel::sql_query(
            "INSERT INTO mcp_household_creation_requests
                (actor_id, idempotency_key, requested_name, household_id)
             VALUES ($1, $2, $3, $4)",
        )
        .bind::<SqlUuid, _>(actor_id)
        .bind::<SqlUuid, _>(idempotency_key)
        .bind::<Text, _>(decision.name.as_str())
        .bind::<SqlUuid, _>(household_id)
        .execute(conn)
        .await?;
        Ok(McpCreatedHousehold {
            household_id,
            name: decision.name.as_str().to_owned(),
            created: true,
        })
    })
    .await
}

#[derive(Debug, Clone)]
pub struct PostgresHouseholds {
    pool: PgPool,
}

impl PostgresHouseholds {
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl HouseholdStore for PostgresHouseholds {
    fn persist<'a>(
        &'a self,
        decision: CreateHouseholdDecision,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<CreatedHousehold, CreateHouseholdPortError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            persist_create_household_decision(&self.pool, decision)
                .await
                .map(|household_id| CreatedHousehold { household_id })
                .map_err(|error| match error {
                    CreateHouseholdPersistenceError::InvalidWorkflow(workflow) => {
                        CreateHouseholdPortError::from_workflow(workflow)
                    }
                    CreateHouseholdPersistenceError::InvalidUuid => {
                        CreateHouseholdPortError::InvalidInput
                    }
                    CreateHouseholdPersistenceError::HouseholdNotFound
                    | CreateHouseholdPersistenceError::MemberNotFound => {
                        CreateHouseholdPortError::NotFound
                    }
                    CreateHouseholdPersistenceError::Pool(_)
                    | CreateHouseholdPersistenceError::Database(_)
                    | CreateHouseholdPersistenceError::InvalidPersistedData => {
                        CreateHouseholdPortError::Infra
                    }
                })
        })
    }
}
