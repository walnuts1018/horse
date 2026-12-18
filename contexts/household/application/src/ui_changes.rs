use horse_household_change::UiChangeDescriptor;

pub fn default_allocation_updated(fields: &[String]) -> UiChangeDescriptor {
    UiChangeDescriptor::new(
        "allocation.default.updated",
        "household",
        fields.iter().map(String::as_str),
    )
}

pub fn membership_changed(
    change: household_domain::membership::MembershipChange,
) -> UiChangeDescriptor {
    use household_domain::membership::MembershipChange;
    match change {
        MembershipChange::Leave => {
            UiChangeDescriptor::new("household.member.left", "member", ["members"])
        }
        MembershipChange::Remove => {
            UiChangeDescriptor::new("household.member.removed", "member", ["members"])
        }
        MembershipChange::TransferOwner { .. } => UiChangeDescriptor::new(
            "household.owner.transferred",
            "member",
            ["members", "owner"],
        ),
    }
}

pub fn member_added() -> UiChangeDescriptor {
    UiChangeDescriptor::new("household.member.added", "member", ["members"])
}

pub fn household_renamed() -> UiChangeDescriptor {
    UiChangeDescriptor::new("household.renamed", "household", ["name"])
}
