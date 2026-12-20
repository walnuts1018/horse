use std::{future::Future, pin::Pin};

use household_domain::membership::{self, ActorId, HouseholdId, MemberId};
pub use household_domain::membership::{
    DeleteHouseholdDecision, MembershipChange, MembershipChangeDecision, MembershipError,
    MembershipFacts, RenameHouseholdDecision,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaveHouseholdCommand {
    pub member_id: String,
    pub household_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveHouseholdMemberCommand {
    pub actor_id: String,
    pub household_id: String,
    pub member_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferOwnerCommand {
    pub actor_id: String,
    pub household_id: String,
    pub new_owner_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameHouseholdMemberCommand {
    pub actor_id: String,
    pub household_id: String,
    pub member_id: String,
    pub display_name: String,
    pub expected_revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamedHouseholdMember {
    pub household_id: String,
    pub member_id: String,
    pub display_name: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameHouseholdCommand {
    pub actor_id: String,
    pub household_id: String,
    pub name: String,
    pub expected_revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteHouseholdCommand {
    pub actor_id: String,
    pub household_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamedHousehold {
    pub household_id: String,
    pub name: String,
    pub revision: i64,
}

#[derive(Debug)]
pub enum MembershipHandlerError {
    Decision(MembershipError),
    NotFound,
    Conflict,
    Infrastructure(String),
}

pub type MembershipFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, MembershipHandlerError>> + Send + 'a>>;

pub trait HouseholdMembershipHandler: Send + Sync {
    fn leave<'a>(
        &'a self,
        command: LeaveHouseholdCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>>;

    fn remove_member<'a>(
        &'a self,
        command: RemoveHouseholdMemberCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>>;

    fn transfer_owner<'a>(
        &'a self,
        command: TransferOwnerCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>>;

    fn rename_member<'a>(
        &'a self,
        command: RenameHouseholdMemberCommand,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<RenamedHouseholdMember, MembershipHandlerError>> + Send + 'a,
        >,
    >;

    fn rename_household<'a>(
        &'a self,
        command: RenameHouseholdCommand,
    ) -> Pin<Box<dyn Future<Output = Result<RenamedHousehold, MembershipHandlerError>> + Send + 'a>>;

    fn delete_household<'a>(
        &'a self,
        command: DeleteHouseholdCommand,
    ) -> Pin<Box<dyn Future<Output = Result<String, MembershipHandlerError>> + Send + 'a>>;
}

#[derive(Debug, Clone, Copy)]
pub enum MembershipOperation {
    Leave,
    Remove,
    TransferOwner,
}

pub fn decide_membership_change(
    operation: MembershipOperation,
    actor_id: ActorId,
    household_id: HouseholdId,
    member_id: MemberId,
    facts: &MembershipFacts,
) -> Result<MembershipChangeDecision, MembershipError> {
    match operation {
        MembershipOperation::Leave => membership::decide_leave_household(
            actor_id,
            household_id,
            member_id,
            facts.target_role.as_deref(),
            facts.owner_count,
            facts.has_active_funding_reference,
        ),
        MembershipOperation::Remove => membership::decide_remove_household_member(
            actor_id,
            household_id,
            member_id,
            facts.actor_role.as_deref(),
            facts.target_role.as_deref(),
            facts.owner_count,
            facts.has_active_funding_reference,
        ),
        MembershipOperation::TransferOwner => membership::decide_transfer_owner(
            actor_id,
            household_id,
            member_id,
            facts.actor_role.as_deref(),
            facts.target_role.as_deref(),
        ),
    }
}

pub trait LeaveHouseholdOperations {
    type Error: From<MembershipError>;

    async fn load_facts(
        &mut self,
        household_id: &str,
        actor_id: &str,
        target_id: &str,
    ) -> Result<MembershipFacts, Self::Error>;
    async fn persist(&mut self, decision: MembershipChangeDecision) -> Result<String, Self::Error>;
}

pub async fn leave_household<O: LeaveHouseholdOperations>(
    operations: &mut O,
    command: LeaveHouseholdCommand,
) -> Result<String, O::Error> {
    let actor_id = ActorId::new(&command.member_id)?;
    let household_id = HouseholdId::new(&command.household_id)?;
    let member_id = MemberId::new(&command.member_id)?;
    let facts = operations
        .load_facts(
            &command.household_id,
            &command.member_id,
            &command.member_id,
        )
        .await?;
    let decision = decide_membership_change(
        MembershipOperation::Leave,
        actor_id,
        household_id,
        member_id,
        &facts,
    )?;
    operations.persist(decision).await
}

pub trait RemoveHouseholdMemberOperations {
    type Error: From<MembershipError>;

    async fn load_facts(
        &mut self,
        household_id: &str,
        actor_id: &str,
        target_id: &str,
    ) -> Result<MembershipFacts, Self::Error>;
    async fn persist(&mut self, decision: MembershipChangeDecision) -> Result<String, Self::Error>;
}

pub async fn remove_household_member<O: RemoveHouseholdMemberOperations>(
    operations: &mut O,
    command: RemoveHouseholdMemberCommand,
) -> Result<String, O::Error> {
    let actor_id = ActorId::new(&command.actor_id)?;
    let household_id = HouseholdId::new(&command.household_id)?;
    let member_id = MemberId::new(&command.member_id)?;
    let facts = operations
        .load_facts(&command.household_id, &command.actor_id, &command.member_id)
        .await?;
    let decision = decide_membership_change(
        MembershipOperation::Remove,
        actor_id,
        household_id,
        member_id,
        &facts,
    )?;
    operations.persist(decision).await
}

pub trait TransferHouseholdOwnerOperations {
    type Error: From<MembershipError>;

    async fn load_facts(
        &mut self,
        household_id: &str,
        actor_id: &str,
        target_id: &str,
    ) -> Result<MembershipFacts, Self::Error>;
    async fn persist(&mut self, decision: MembershipChangeDecision) -> Result<String, Self::Error>;
}

pub async fn transfer_owner<O: TransferHouseholdOwnerOperations>(
    operations: &mut O,
    command: TransferOwnerCommand,
) -> Result<String, O::Error> {
    let actor_id = ActorId::new(&command.actor_id)?;
    let household_id = HouseholdId::new(&command.household_id)?;
    let new_owner_id = MemberId::new(&command.new_owner_id)?;
    let facts = operations
        .load_facts(
            &command.household_id,
            &command.actor_id,
            &command.new_owner_id,
        )
        .await?;
    let decision = decide_membership_change(
        MembershipOperation::TransferOwner,
        actor_id,
        household_id,
        new_owner_id,
        &facts,
    )?;
    operations.persist(decision).await
}

pub trait DeleteHouseholdOperations {
    type Error: From<MembershipError>;

    async fn load_actor_role(
        &mut self,
        household_id: &str,
        actor_id: &str,
    ) -> Result<Option<String>, Self::Error>;
    async fn delete(&mut self, decision: DeleteHouseholdDecision) -> Result<String, Self::Error>;
}

pub async fn delete_household<O: DeleteHouseholdOperations>(
    operations: &mut O,
    command: DeleteHouseholdCommand,
) -> Result<String, O::Error> {
    let actor_id = ActorId::new(&command.actor_id)?;
    let household_id = HouseholdId::new(&command.household_id)?;
    let actor_role = operations
        .load_actor_role(&command.household_id, &command.actor_id)
        .await?;
    let decision =
        membership::decide_delete_household(actor_id, household_id, actor_role.as_deref())?;
    operations.delete(decision).await
}
