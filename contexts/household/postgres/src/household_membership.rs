use chrono::Utc;
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl,
    TextExpressionMethods, dsl::now, result::Error as DieselError,
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_household_change::UiChangeDescriptor;
use household_application::membership::{
    DeleteHouseholdCommand, DeleteHouseholdDecision, DeleteHouseholdOperations,
    HouseholdMembershipHandler, LeaveHouseholdCommand, MembershipChange, MembershipChangeDecision,
    MembershipError, MembershipFacts, MembershipHandlerError, RemoveHouseholdMemberCommand,
    RenameHouseholdCommand, RenameHouseholdMemberCommand, RenamedHousehold, RenamedHouseholdMember,
    TransferHouseholdOwnerOperations, TransferOwnerCommand,
};
use household_application::workflow_failure::WorkflowFailure;
use household_domain::membership::{ActorId, HouseholdId, decide_rename_household};
use std::future::Future;
use std::pin::Pin;
use uuid::Uuid;

use crate::{PgPool, schema::public};
use household_application::membership::{
    LeaveHouseholdOperations, RemoveHouseholdMemberOperations,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedMembershipChange {
    pub household_id: String,
}

#[derive(Debug)]
pub enum HouseholdMembershipError {
    Pool(String),
    Database(DieselError),
    InvalidUuid(&'static str),
    Workflow(MembershipError),
    HouseholdNotFound,
    MemberNotFound,
    Conflict,
}

#[derive(Clone)]
pub struct PostgresHouseholdMembership {
    pool: PgPool,
}

impl PostgresHouseholdMembership {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl HouseholdMembershipHandler for PostgresHouseholdMembership {
    fn leave<'a>(
        &'a self,
        command: LeaveHouseholdCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>> {
        Box::pin(async move {
            leave_household_workflow(&self.pool, command)
                .await
                .map(|change| change.household_id)
                .map_err(to_handler_error)
        })
    }

    fn remove_member<'a>(
        &'a self,
        command: RemoveHouseholdMemberCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>> {
        Box::pin(async move {
            remove_household_member_workflow(&self.pool, command)
                .await
                .map(|change| change.household_id)
                .map_err(to_handler_error)
        })
    }

    fn transfer_owner<'a>(
        &'a self,
        command: TransferOwnerCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>> {
        Box::pin(async move {
            transfer_owner_workflow(&self.pool, command)
                .await
                .map(|change| change.household_id)
                .map_err(to_handler_error)
        })
    }

    fn rename_member<'a>(
        &'a self,
        command: RenameHouseholdMemberCommand,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<RenamedHouseholdMember, MembershipHandlerError>> + Send + 'a,
        >,
    > {
        Box::pin(async move {
            rename_household_member_inner(&self.pool, command)
                .await
                .map_err(|error| to_handler_error(map_workflow_failure(error)))
        })
    }

    fn rename_household<'a>(
        &'a self,
        command: RenameHouseholdCommand,
    ) -> Pin<Box<dyn Future<Output = Result<RenamedHousehold, MembershipHandlerError>> + Send + 'a>>
    {
        Box::pin(async move {
            rename_household_inner(&self.pool, command)
                .await
                .map_err(|error| to_handler_error(map_workflow_failure(error)))
        })
    }

    fn delete_household<'a>(
        &'a self,
        command: DeleteHouseholdCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>> {
        Box::pin(async move {
            delete_household_workflow(&self.pool, command)
                .await
                .map(|change| change.household_id)
                .map_err(to_handler_error)
        })
    }
}

fn to_handler_error(
    error: WorkflowFailure<MembershipError, HouseholdMembershipError>,
) -> MembershipHandlerError {
    match error {
        WorkflowFailure::Decision(error) => MembershipHandlerError::Decision(error),
        WorkflowFailure::NotFound => MembershipHandlerError::NotFound,
        WorkflowFailure::Conflict => MembershipHandlerError::Conflict,
        WorkflowFailure::Infrastructure(error) => {
            MembershipHandlerError::Infrastructure(format!("{error:?}"))
        }
    }
}

impl From<DieselError> for HouseholdMembershipError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

impl From<MembershipError> for HouseholdMembershipError {
    fn from(error: MembershipError) -> Self {
        map_workflow_error(error)
    }
}

pub(crate) struct PostgresMembershipOperations<'a> {
    conn: &'a mut crate::AsyncPgConnection,
}

impl<'a> PostgresMembershipOperations<'a> {
    pub(crate) fn new(conn: &'a mut crate::AsyncPgConnection) -> Self {
        Self { conn }
    }

    pub(crate) async fn load_facts(
        &mut self,
        household_id: &str,
        actor_id: &str,
        target_id: &str,
    ) -> Result<MembershipFacts, HouseholdMembershipError> {
        use public::{household_members as members, households};
        let household_id = parse_uuid(household_id, "household_id")?;
        let actor_id = parse_uuid(actor_id, "actor_id")?;
        let target_id = parse_uuid(target_id, "member_id")?;
        households::table
            .filter(households::id.eq(household_id))
            .for_update()
            .select(households::id)
            .first::<Uuid>(&mut *self.conn)
            .await
            .optional()?
            .ok_or(HouseholdMembershipError::HouseholdNotFound)?;
        let actor_role = members::table
            .filter(members::household_id.eq(household_id))
            .filter(members::member_id.eq(actor_id))
            .filter(members::left_at.is_null())
            .select(members::role)
            .first::<String>(&mut *self.conn)
            .await
            .optional()?;
        let target_role = members::table
            .filter(members::household_id.eq(household_id))
            .filter(members::member_id.eq(target_id))
            .filter(members::left_at.is_null())
            .for_update()
            .select(members::role)
            .first::<String>(&mut *self.conn)
            .await
            .optional()?;
        let owner_count = members::table
            .inner_join(public::members::table.on(members::member_id.eq(public::members::id)))
            .filter(public::members::oidc_subject.not_like("invite:%"))
            .filter(members::household_id.eq(household_id))
            .filter(members::left_at.is_null())
            .filter(members::role.eq("OWNER"))
            .count()
            .get_result::<i64>(&mut *self.conn)
            .await?;
        let has_active_funding_reference =
            has_active_funding_reference(self.conn, household_id, target_id).await?;
        Ok(MembershipFacts {
            actor_role,
            target_role,
            owner_count: usize::try_from(owner_count).unwrap_or(0),
            has_active_funding_reference,
        })
    }

    pub(crate) async fn persist(
        &mut self,
        decision: MembershipChangeDecision,
    ) -> Result<String, HouseholdMembershipError> {
        use public::{household_members as members, households};
        let household_id = decision.household_id.value();
        let actor_id = decision.actor_id.value();
        let member_id = decision.member_id.value();
        households::table
            .filter(households::id.eq(household_id))
            .select(households::id)
            .first::<Uuid>(&mut *self.conn)
            .await
            .optional()?
            .ok_or(HouseholdMembershipError::HouseholdNotFound)?;
        let change_descriptor =
            household_application::ui_changes::membership_changed(decision.change);
        match decision.change {
            MembershipChange::Leave => {
                let affected = diesel::update(
                    members::table
                        .filter(members::household_id.eq(household_id))
                        .filter(members::member_id.eq(member_id))
                        .filter(members::left_at.is_null()),
                )
                .set(members::left_at.eq(now))
                .execute(&mut *self.conn)
                .await?;
                if affected != 1 {
                    return Err(HouseholdMembershipError::MemberNotFound);
                }
            }
            MembershipChange::Remove => {
                let affected = diesel::update(
                    members::table
                        .filter(members::household_id.eq(household_id))
                        .filter(members::member_id.eq(member_id))
                        .filter(members::left_at.is_null()),
                )
                .set(members::left_at.eq(now))
                .execute(&mut *self.conn)
                .await?;
                if affected != 1 {
                    return Err(HouseholdMembershipError::MemberNotFound);
                }
            }
            MembershipChange::TransferOwner {
                new_owner_was_owner,
            } => {
                if !member_login_is_linked(self.conn, member_id).await? {
                    return Err(HouseholdMembershipError::Conflict);
                }
                diesel::update(
                    members::table
                        .filter(members::household_id.eq(household_id))
                        .filter(members::member_id.eq(actor_id))
                        .filter(members::left_at.is_null()),
                )
                .set(members::role.eq("MEMBER"))
                .execute(&mut *self.conn)
                .await?;
                if !new_owner_was_owner {
                    diesel::update(
                        members::table
                            .filter(members::household_id.eq(household_id))
                            .filter(members::member_id.eq(member_id))
                            .filter(members::left_at.is_null()),
                    )
                    .set(members::role.eq("OWNER"))
                    .execute(&mut *self.conn)
                    .await?;
                }
            }
        };
        record_change(
            self.conn,
            household_id,
            member_id,
            actor_id,
            change_descriptor,
        )
        .await?;
        Ok(household_id.to_string())
    }
}

pub(crate) async fn member_login_is_linked(
    conn: &mut crate::AsyncPgConnection,
    member_id: Uuid,
) -> Result<bool, HouseholdMembershipError> {
    use public::members;
    diesel::select(diesel::dsl::exists(
        members::table
            .filter(members::id.eq(member_id))
            .filter(members::oidc_subject.not_like("invite:%")),
    ))
    .get_result::<bool>(conn)
    .await
    .map_err(Into::into)
}

impl LeaveHouseholdOperations for PostgresMembershipOperations<'_> {
    type Error = HouseholdMembershipError;

    async fn load_facts(
        &mut self,
        household_id: &str,
        actor_id: &str,
        target_id: &str,
    ) -> Result<MembershipFacts, Self::Error> {
        PostgresMembershipOperations::load_facts(self, household_id, actor_id, target_id).await
    }

    async fn persist(&mut self, decision: MembershipChangeDecision) -> Result<String, Self::Error> {
        PostgresMembershipOperations::persist(self, decision).await
    }
}

impl RemoveHouseholdMemberOperations for PostgresMembershipOperations<'_> {
    type Error = HouseholdMembershipError;

    async fn load_facts(
        &mut self,
        household_id: &str,
        actor_id: &str,
        target_id: &str,
    ) -> Result<MembershipFacts, Self::Error> {
        PostgresMembershipOperations::load_facts(self, household_id, actor_id, target_id).await
    }

    async fn persist(&mut self, decision: MembershipChangeDecision) -> Result<String, Self::Error> {
        PostgresMembershipOperations::persist(self, decision).await
    }
}

impl TransferHouseholdOwnerOperations for PostgresMembershipOperations<'_> {
    type Error = HouseholdMembershipError;

    async fn load_facts(
        &mut self,
        household_id: &str,
        actor_id: &str,
        target_id: &str,
    ) -> Result<MembershipFacts, Self::Error> {
        PostgresMembershipOperations::load_facts(self, household_id, actor_id, target_id).await
    }

    async fn persist(&mut self, decision: MembershipChangeDecision) -> Result<String, Self::Error> {
        PostgresMembershipOperations::persist(self, decision).await
    }
}

impl DeleteHouseholdOperations for PostgresMembershipOperations<'_> {
    type Error = HouseholdMembershipError;

    async fn load_actor_role(
        &mut self,
        household_id: &str,
        actor_id: &str,
    ) -> Result<Option<String>, Self::Error> {
        use public::{household_members as members, households};
        let household_id = parse_uuid(household_id, "household_id")?;
        let actor_id = parse_uuid(actor_id, "actor_id")?;
        // 削除対象の世帯行を先にロックし、権限確認から削除までの間に別の変更が割り込まないようにする。
        households::table
            .filter(households::id.eq(household_id))
            .for_update()
            .select(households::id)
            .first::<Uuid>(&mut *self.conn)
            .await
            .optional()?
            .ok_or(HouseholdMembershipError::HouseholdNotFound)?;
        members::table
            .filter(members::household_id.eq(household_id))
            .filter(members::member_id.eq(actor_id))
            .filter(members::left_at.is_null())
            .select(members::role)
            .first::<String>(&mut *self.conn)
            .await
            .optional()
            .map_err(Into::into)
    }

    async fn delete(&mut self, decision: DeleteHouseholdDecision) -> Result<String, Self::Error> {
        use public::households;
        let household_id = decision.household_id.value();
        // 家計簿に属する行は households への外部キーが ON DELETE CASCADE なので、世帯行の削除でまとめて消える。
        let deleted = diesel::delete(households::table.filter(households::id.eq(household_id)))
            .execute(&mut *self.conn)
            .await?;
        if deleted != 1 {
            return Err(HouseholdMembershipError::HouseholdNotFound);
        }
        Ok(household_id.to_string())
    }
}

pub async fn leave_household(
    pool: &PgPool,
    command: LeaveHouseholdCommand,
) -> Result<PersistedMembershipChange, HouseholdMembershipError> {
    leave_household_inner(pool, command).await
}

pub async fn leave_household_workflow(
    pool: &PgPool,
    command: LeaveHouseholdCommand,
) -> Result<PersistedMembershipChange, WorkflowFailure<MembershipError, HouseholdMembershipError>> {
    leave_household_inner(pool, command)
        .await
        .map_err(map_workflow_failure)
}

async fn leave_household_inner(
    pool: &PgPool,
    command: LeaveHouseholdCommand,
) -> Result<PersistedMembershipChange, HouseholdMembershipError> {
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| HouseholdMembershipError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<PersistedMembershipChange, HouseholdMembershipError, _>(async |conn| {
            let mut operations = PostgresMembershipOperations::new(conn);
            let household_id =
                household_application::membership::leave_household(&mut operations, command)
                    .await?;
            Ok(PersistedMembershipChange { household_id })
        })
        .await
}

pub async fn remove_household_member(
    pool: &PgPool,
    command: RemoveHouseholdMemberCommand,
) -> Result<PersistedMembershipChange, HouseholdMembershipError> {
    remove_household_member_inner(pool, command).await
}

pub async fn remove_household_member_workflow(
    pool: &PgPool,
    command: RemoveHouseholdMemberCommand,
) -> Result<PersistedMembershipChange, WorkflowFailure<MembershipError, HouseholdMembershipError>> {
    remove_household_member_inner(pool, command)
        .await
        .map_err(map_workflow_failure)
}

async fn remove_household_member_inner(
    pool: &PgPool,
    command: RemoveHouseholdMemberCommand,
) -> Result<PersistedMembershipChange, HouseholdMembershipError> {
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| HouseholdMembershipError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<PersistedMembershipChange, HouseholdMembershipError, _>(async |conn| {
            let mut operations = PostgresMembershipOperations::new(conn);
            let household_id = household_application::membership::remove_household_member(
                &mut operations,
                command,
            )
            .await?;
            Ok(PersistedMembershipChange { household_id })
        })
        .await
}

pub async fn transfer_owner(
    pool: &PgPool,
    command: TransferOwnerCommand,
) -> Result<PersistedMembershipChange, HouseholdMembershipError> {
    transfer_owner_inner(pool, command).await
}

pub async fn transfer_owner_workflow(
    pool: &PgPool,
    command: TransferOwnerCommand,
) -> Result<PersistedMembershipChange, WorkflowFailure<MembershipError, HouseholdMembershipError>> {
    transfer_owner_inner(pool, command)
        .await
        .map_err(map_workflow_failure)
}

async fn transfer_owner_inner(
    pool: &PgPool,
    command: TransferOwnerCommand,
) -> Result<PersistedMembershipChange, HouseholdMembershipError> {
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| HouseholdMembershipError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<PersistedMembershipChange, HouseholdMembershipError, _>(async |conn| {
            let mut operations = PostgresMembershipOperations::new(conn);
            let household_id =
                household_application::membership::transfer_owner(&mut operations, command).await?;
            Ok(PersistedMembershipChange { household_id })
        })
        .await
}

async fn load_locked_actor_role(
    conn: &mut crate::AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<Option<String>, HouseholdMembershipError> {
    if !crate::household_access::lock_household_for_update(conn, household_id).await? {
        return Err(HouseholdMembershipError::HouseholdNotFound);
    }
    crate::household_access::active_member_role(conn, household_id, actor_id)
        .await
        .map_err(Into::into)
}

async fn rename_household_member_inner(
    pool: &PgPool,
    command: RenameHouseholdMemberCommand,
) -> Result<RenamedHouseholdMember, HouseholdMembershipError> {
    let household_uuid = parse_uuid(&command.household_id, "household_id")?;
    let actor_uuid = parse_uuid(&command.actor_id, "actor_id")?;
    let member_uuid = parse_uuid(&command.member_id, "member_id")?;
    let display_name = command.display_name.trim();
    if display_name.is_empty()
        || display_name.chars().count() > 120
        || display_name.chars().any(char::is_control)
    {
        return Err(MembershipError::InvalidName.into());
    }
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| HouseholdMembershipError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<RenamedHouseholdMember, HouseholdMembershipError, _>(async |conn| {
            use public::{household_members as membership, members};
            let actor_role = load_locked_actor_role(conn, household_uuid, actor_uuid).await?;
            if !(actor_role.as_deref() == Some("OWNER")
                || (actor_uuid == member_uuid && actor_role.is_some()))
            {
                return Err(MembershipError::Forbidden.into());
            }
            let revision =
                check_rename_revision(conn, household_uuid, command.expected_revision).await?;
            let (override_name, profile_name) = membership::table
                .inner_join(members::table.on(members::id.eq(membership::member_id)))
                .filter(membership::household_id.eq(household_uuid))
                .filter(membership::member_id.eq(member_uuid))
                .filter(membership::left_at.is_null())
                .select((membership::display_name_override, members::display_name))
                .first::<(Option<String>, String)>(&mut *conn)
                .await
                .optional()?
                .ok_or(HouseholdMembershipError::MemberNotFound)?;
            let revision = if override_name.as_deref().unwrap_or(&profile_name) == display_name {
                revision
            } else {
                let changed = diesel::update(
                    membership::table
                        .filter(membership::household_id.eq(household_uuid))
                        .filter(membership::member_id.eq(member_uuid))
                        .filter(membership::left_at.is_null()),
                )
                .set(membership::display_name_override.eq(display_name))
                .execute(&mut *conn)
                .await?;
                if changed != 1 {
                    return Err(HouseholdMembershipError::MemberNotFound);
                }
                record_change(
                    conn,
                    household_uuid,
                    member_uuid,
                    actor_uuid,
                    UiChangeDescriptor::new("household.member.renamed", "member", ["members"]),
                )
                .await?
            };
            Ok(RenamedHouseholdMember {
                household_id: household_uuid.to_string(),
                member_id: member_uuid.to_string(),
                display_name: display_name.to_owned(),
                revision,
            })
        })
        .await
}

async fn rename_household_inner(
    pool: &PgPool,
    command: RenameHouseholdCommand,
) -> Result<RenamedHousehold, HouseholdMembershipError> {
    let household_uuid = parse_uuid(&command.household_id, "household_id")?;
    let actor_uuid = parse_uuid(&command.actor_id, "actor_id")?;
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| HouseholdMembershipError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<RenamedHousehold, HouseholdMembershipError, _>(async |conn| {
            use public::households;
            let actor_role = load_locked_actor_role(conn, household_uuid, actor_uuid).await?;
            let decision = decide_rename_household(
                ActorId::from(actor_uuid),
                HouseholdId::from(household_uuid),
                &command.name,
                actor_role.as_deref(),
            )?;
            let current_revision =
                check_rename_revision(conn, household_uuid, command.expected_revision).await?;
            let changed = diesel::update(
                households::table
                    .filter(households::id.eq(household_uuid))
                    .filter(households::name.ne(decision.name.as_str())),
            )
            .set(households::name.eq(decision.name.as_str()))
            .execute(&mut *conn)
            .await?;
            let revision = if changed != 0 {
                record_change(
                    conn,
                    household_uuid,
                    household_uuid,
                    actor_uuid,
                    household_application::ui_changes::household_renamed(),
                )
                .await?
            } else {
                current_revision
            };
            Ok(RenamedHousehold {
                household_id: household_uuid.to_string(),
                name: decision.name.as_str().to_owned(),
                revision,
            })
        })
        .await
}

async fn check_rename_revision(
    conn: &mut crate::AsyncPgConnection,
    household_id: Uuid,
    expected: Option<i64>,
) -> Result<i64, HouseholdMembershipError> {
    use public::households;
    let revision = households::table
        .find(household_id)
        .select(households::revision)
        .first::<i64>(conn)
        .await?;
    if expected.is_some_and(|expected| expected != revision) {
        return Err(HouseholdMembershipError::Conflict);
    }
    Ok(revision)
}

pub async fn delete_household_workflow(
    pool: &PgPool,
    command: DeleteHouseholdCommand,
) -> Result<PersistedMembershipChange, WorkflowFailure<MembershipError, HouseholdMembershipError>> {
    delete_household_inner(pool, command)
        .await
        .map_err(map_workflow_failure)
}

async fn delete_household_inner(
    pool: &PgPool,
    command: DeleteHouseholdCommand,
) -> Result<PersistedMembershipChange, HouseholdMembershipError> {
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| HouseholdMembershipError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<PersistedMembershipChange, HouseholdMembershipError, _>(async |conn| {
            let mut operations = PostgresMembershipOperations::new(conn);
            let household_id =
                household_application::membership::delete_household(&mut operations, command)
                    .await?;
            Ok(PersistedMembershipChange { household_id })
        })
        .await
}

fn map_workflow_failure(
    error: HouseholdMembershipError,
) -> WorkflowFailure<MembershipError, HouseholdMembershipError> {
    match error {
        HouseholdMembershipError::InvalidUuid(_) => {
            WorkflowFailure::Decision(MembershipError::InvalidIdentifier)
        }
        HouseholdMembershipError::Workflow(MembershipError::InvalidIdentifier) => {
            WorkflowFailure::Decision(MembershipError::InvalidIdentifier)
        }
        HouseholdMembershipError::HouseholdNotFound | HouseholdMembershipError::MemberNotFound => {
            WorkflowFailure::NotFound
        }
        HouseholdMembershipError::Conflict => WorkflowFailure::Conflict,
        HouseholdMembershipError::Workflow(error) => WorkflowFailure::Decision(error),
        error @ (HouseholdMembershipError::Pool(_) | HouseholdMembershipError::Database(_)) => {
            WorkflowFailure::Infrastructure(error)
        }
    }
}

async fn has_active_funding_reference(
    conn: &mut crate::AsyncPgConnection,
    household_id: Uuid,
    member_id: Uuid,
) -> Result<bool, HouseholdMembershipError> {
    use public::{
        funding_schedules as schedules, pool_funding_rules as rules, pool_funding_shares as shares,
        pools,
    };
    let pool_versions = pools::table
        .filter(pools::household_id.eq(household_id))
        .filter(pools::current_funding_version.is_not_null())
        .select((pools::id, pools::current_funding_version))
        .load::<(Uuid, Option<i32>)>(&mut *conn)
        .await?;
    let active_versions: std::collections::HashSet<(Uuid, i32)> = pool_versions
        .into_iter()
        .filter_map(|(pool_id, version)| version.map(|version| (pool_id, version)))
        .collect();
    if !active_versions.is_empty() {
        let pool_ids: Vec<Uuid> = active_versions
            .iter()
            .map(|(pool_id, _)| *pool_id)
            .collect();
        let owner_rows = rules::table
            .filter(rules::household_id.eq(household_id))
            .filter(rules::pool_id.eq_any(&pool_ids))
            .filter(rules::owner_member_id.eq(member_id))
            .select((rules::pool_id, rules::version))
            .load::<(Uuid, i32)>(&mut *conn)
            .await?;
        if owner_rows.iter().any(|pair| active_versions.contains(pair)) {
            return Ok(true);
        }

        let share_rows = shares::table
            .filter(shares::household_id.eq(household_id))
            .filter(shares::pool_id.eq_any(&pool_ids))
            .filter(shares::member_id.eq(member_id))
            .select((shares::pool_id, shares::version))
            .load::<(Uuid, i32)>(&mut *conn)
            .await?;
        if share_rows.iter().any(|pair| active_versions.contains(pair)) {
            return Ok(true);
        }
    }
    let today = Utc::now().date_naive();
    Ok(schedules::table
        .filter(schedules::household_id.eq(household_id))
        .filter(schedules::member_id.eq(member_id))
        .filter(schedules::active.eq(true))
        .filter(
            schedules::ends_on
                .is_null()
                .or(schedules::ends_on.ge(today)),
        )
        .select(schedules::id)
        .first::<Uuid>(&mut *conn)
        .await
        .optional()?
        .is_some())
}

async fn record_change(
    conn: &mut crate::AsyncPgConnection,
    household_id: Uuid,
    entity_id: Uuid,
    actor_id: Uuid,
    change: UiChangeDescriptor,
) -> Result<i64, HouseholdMembershipError> {
    use public::households;
    let revision = diesel::update(households::table.filter(households::id.eq(household_id)))
        .set((
            households::revision.eq(households::revision + 1),
            households::updated_at.eq(now),
        ))
        .returning(households::revision)
        .get_result::<i64>(&mut *conn)
        .await?;
    horse_postgres_common::insert_ui_change(
        conn,
        household_id,
        entity_id,
        revision,
        actor_id,
        Utc::now(),
        change,
    )
    .await?;
    Ok(revision)
}

fn map_workflow_error(error: MembershipError) -> HouseholdMembershipError {
    match error {
        MembershipError::Forbidden => HouseholdMembershipError::MemberNotFound,
        MembershipError::LastOwner
        | MembershipError::SelfTransfer
        | MembershipError::ReferencedMember => HouseholdMembershipError::Conflict,
        other => HouseholdMembershipError::Workflow(other),
    }
}

horse_postgres_common::define_parse_uuid!(HouseholdMembershipError, |field, _| {
    HouseholdMembershipError::InvalidUuid(field)
});
