use horse_authorization::{Operation, Role, authorize};
use uuid::Uuid;

use crate::create_household::HouseholdName;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(Uuid);

        impl $name {
            pub fn new(value: impl AsRef<str>) -> Result<Self, MembershipError> {
                Uuid::parse_str(value.as_ref())
                    .map(Self)
                    .map_err(|_| MembershipError::InvalidIdentifier)
            }

            pub const fn value(self) -> Uuid {
                self.0
            }
        }

        impl From<Uuid> for $name {
            fn from(value: Uuid) -> Self {
                Self(value)
            }
        }
    };
}

id_type!(ActorId);
id_type!(HouseholdId);
id_type!(MemberId);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipFacts {
    pub actor_role: Option<String>,
    pub target_role: Option<String>,
    pub owner_count: usize,
    pub has_active_funding_reference: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipChangeDecision {
    pub actor_id: ActorId,
    pub household_id: HouseholdId,
    pub member_id: MemberId,
    pub change: MembershipChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MembershipChange {
    Leave,
    Remove,
    TransferOwner { new_owner_was_owner: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MembershipError {
    InvalidIdentifier,
    InvalidName,
    Forbidden,
    SelfTransfer,
    LastOwner,
    ReferencedMember,
}

pub fn decide_leave_household(
    actor_id: ActorId,
    household_id: HouseholdId,
    member_id: MemberId,
    target_role: Option<&str>,
    owner_count: usize,
    has_active_funding_reference: bool,
) -> Result<MembershipChangeDecision, MembershipError> {
    let target_role = authorize(target_role, Operation::LeaveHousehold)
        .map_err(|_| MembershipError::Forbidden)?;
    if target_role == Role::Owner && owner_count <= 1 {
        return Err(MembershipError::LastOwner);
    }
    if has_active_funding_reference {
        return Err(MembershipError::ReferencedMember);
    }
    if actor_id.value() != member_id.value() {
        return Err(MembershipError::Forbidden);
    }
    Ok(MembershipChangeDecision {
        actor_id,
        household_id,
        member_id,
        change: MembershipChange::Leave,
    })
}

pub fn decide_remove_household_member(
    actor_id: ActorId,
    household_id: HouseholdId,
    member_id: MemberId,
    actor_role: Option<&str>,
    target_role: Option<&str>,
    owner_count: usize,
    has_active_funding_reference: bool,
) -> Result<MembershipChangeDecision, MembershipError> {
    if authorize(actor_role, Operation::ManageMembers).is_err()
        || target_role.and_then(Role::parse).is_none()
    {
        return Err(MembershipError::Forbidden);
    }
    if target_role.and_then(Role::parse) == Some(Role::Owner) && owner_count <= 1 {
        return Err(MembershipError::LastOwner);
    }
    if has_active_funding_reference {
        return Err(MembershipError::ReferencedMember);
    }
    Ok(MembershipChangeDecision {
        actor_id,
        household_id,
        member_id,
        change: MembershipChange::Remove,
    })
}

pub fn decide_transfer_owner(
    actor_id: ActorId,
    household_id: HouseholdId,
    new_owner_id: MemberId,
    actor_role: Option<&str>,
    new_owner_role: Option<&str>,
) -> Result<MembershipChangeDecision, MembershipError> {
    if authorize(actor_role, Operation::ManageMembers).is_err() {
        return Err(MembershipError::Forbidden);
    }
    let Some(new_owner_role) = new_owner_role.and_then(Role::parse) else {
        return Err(MembershipError::Forbidden);
    };
    if actor_id.value() == new_owner_id.value() {
        return Err(MembershipError::SelfTransfer);
    }
    Ok(MembershipChangeDecision {
        actor_id,
        household_id,
        member_id: new_owner_id,
        change: MembershipChange::TransferOwner {
            new_owner_was_owner: new_owner_role == Role::Owner,
        },
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddHouseholdMemberDecision {
    pub actor_id: ActorId,
    pub household_id: HouseholdId,
    pub display_name: String,
}

pub fn decide_add_household_member(
    actor_id: ActorId,
    household_id: HouseholdId,
    display_name: &str,
    actor_role: Option<&str>,
) -> Result<AddHouseholdMemberDecision, MembershipError> {
    if authorize(actor_role, Operation::ManageMembers).is_err() {
        return Err(MembershipError::Forbidden);
    }
    let display_name = display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 120 {
        return Err(MembershipError::InvalidName);
    }
    Ok(AddHouseholdMemberDecision {
        actor_id,
        household_id,
        display_name: display_name.to_owned(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameHouseholdDecision {
    pub actor_id: ActorId,
    pub household_id: HouseholdId,
    pub name: HouseholdName,
}

pub fn decide_rename_household(
    actor_id: ActorId,
    household_id: HouseholdId,
    name: &str,
    actor_role: Option<&str>,
) -> Result<RenameHouseholdDecision, MembershipError> {
    if authorize(actor_role, Operation::ManageHousehold).is_err() {
        return Err(MembershipError::Forbidden);
    }
    let name = HouseholdName::new(name).map_err(|_| MembershipError::InvalidName)?;
    Ok(RenameHouseholdDecision {
        actor_id,
        household_id,
        name,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteHouseholdDecision {
    pub actor_id: ActorId,
    pub household_id: HouseholdId,
}

// 家計簿の削除は世帯と全データを消すため、オーナーだけに許可する。
pub fn decide_delete_household(
    actor_id: ActorId,
    household_id: HouseholdId,
    actor_role: Option<&str>,
) -> Result<DeleteHouseholdDecision, MembershipError> {
    authorize(actor_role, Operation::ManageHousehold).map_err(|_| MembershipError::Forbidden)?;
    Ok(DeleteHouseholdDecision {
        actor_id,
        household_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn counts_characters_rather_than_utf8_bytes_for_names() {
        let actor_id = ActorId::new(Uuid::from_u128(1).to_string()).unwrap();
        let household_id = HouseholdId::new(Uuid::from_u128(2).to_string()).unwrap();
        let valid_japanese = "あ".repeat(120);
        let too_long_japanese = "あ".repeat(121);

        assert!(
            decide_add_household_member(actor_id, household_id, &valid_japanese, Some("OWNER"))
                .is_ok()
        );
        assert_eq!(
            decide_add_household_member(actor_id, household_id, &too_long_japanese, Some("OWNER")),
            Err(MembershipError::InvalidName)
        );
        assert!(
            decide_rename_household(actor_id, household_id, &valid_japanese, Some("OWNER")).is_ok()
        );
        assert_eq!(
            decide_rename_household(actor_id, household_id, &too_long_japanese, Some("OWNER")),
            Err(MembershipError::InvalidName)
        );
    }

    #[test]
    fn only_owners_can_delete_a_household() {
        let actor_id = ActorId::new(Uuid::from_u128(1).to_string()).unwrap();
        let household_id = HouseholdId::new(Uuid::from_u128(2).to_string()).unwrap();
        assert!(
            decide_delete_household(actor_id, household_id, Some("OWNER")).is_ok()
        );
        for role in [Some("MEMBER"), None] {
            assert_eq!(
                decide_delete_household(actor_id, household_id, role),
                Err(MembershipError::Forbidden)
            );
        }
    }
}
