use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{household_members, households, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use household_application::membership::{
    HouseholdMembershipHandler, LeaveHouseholdCommand, MembershipError, MembershipHandlerError,
    MembershipOperation, RenameHouseholdMemberCommand, TransferOwnerCommand,
};
use household_postgres::{
    create_household::load_household,
    household_membership::PostgresHouseholdMembership,
    mcp_membership_changes::{self, Approval, Error, Preview, Request},
};
use uuid::Uuid;

#[tokio::test]
async fn labels_are_household_local_and_unlinked_members_cannot_receive_ownership() {
    let db = TestPostgres::start().await.unwrap();
    apply_migrations(db.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(db.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    let first = Uuid::now_v7();
    let second = Uuid::now_v7();
    let owner = Uuid::now_v7();
    let member = Uuid::now_v7();
    let unlinked = Uuid::now_v7();
    let outside = Uuid::now_v7();
    for (id, subject) in [
        (owner, "owner"),
        (member, "member"),
        (unlinked, "invite:legacy"),
        (outside, "outside"),
    ] {
        insert_into(members::table)
            .values((
                members::id.eq(id),
                members::oidc_subject.eq(subject),
                members::display_name.eq(subject),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    for id in [first, second] {
        insert_into(households::table)
            .values((households::id.eq(id), households::name.eq("Fixture")))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    for (household, id, role) in [
        (first, owner, "OWNER"),
        (first, member, "MEMBER"),
        (first, unlinked, "MEMBER"),
        (second, owner, "OWNER"),
        (second, member, "MEMBER"),
        (second, outside, "MEMBER"),
    ] {
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(household),
                household_members::member_id.eq(id),
                household_members::role.eq(role),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let store = PostgresHouseholdMembership::new(pool.clone());
    let rename = |actor: Uuid, target: Uuid| RenameHouseholdMemberCommand {
        actor_id: actor.to_string(),
        household_id: first.to_string(),
        member_id: target.to_string(),
        display_name: " 家計簿の表示名 ".into(),
        expected_revision: None,
    };
    assert!(store.rename_member(rename(outside, member)).await.is_err());
    assert!(store.rename_member(rename(member, owner)).await.is_err());
    assert!(store.rename_member(rename(owner, outside)).await.is_err());
    assert_eq!(
        store
            .rename_member(rename(member, member))
            .await
            .unwrap()
            .display_name,
        "家計簿の表示名"
    );
    let renamed = store.rename_member(rename(owner, unlinked)).await.unwrap();
    let unchanged = store
        .rename_member(RenameHouseholdMemberCommand {
            expected_revision: Some(renamed.revision),
            ..rename(owner, unlinked)
        })
        .await
        .unwrap();
    assert_eq!(renamed.revision, unchanged.revision);
    assert!(matches!(
        store
            .rename_member(RenameHouseholdMemberCommand {
                display_name: "古い版の更新".into(),
                expected_revision: Some(renamed.revision - 1),
                ..rename(owner, unlinked)
            })
            .await,
        Err(MembershipHandlerError::Conflict)
    ));
    let first_members = load_household(&pool, owner, first).await.unwrap().members;
    assert!(
        first_members
            .iter()
            .any(|row| row.id == member && row.display_name == "家計簿の表示名")
    );
    assert!(
        first_members
            .iter()
            .any(|row| row.id == unlinked && !row.login_linked)
    );
    let second_members = load_household(&pool, owner, second).await.unwrap().members;
    assert!(
        second_members
            .iter()
            .any(|row| row.id == member && row.display_name == "member")
    );
    assert_eq!(
        members::table
            .find(member)
            .select(members::oidc_subject)
            .first::<String>(&mut conn)
            .await
            .unwrap(),
        "member"
    );
    assert!(
        store
            .transfer_owner(TransferOwnerCommand {
                actor_id: owner.to_string(),
                household_id: first.to_string(),
                new_owner_id: unlinked.to_string(),
            })
            .await
            .is_err()
    );
    assert!(
        store
            .leave(LeaveHouseholdCommand {
                member_id: owner.to_string(),
                household_id: first.to_string(),
            })
            .await
            .is_err()
    );

    let transfer = || Request {
        household_id: first,
        actor_id: owner,
        actor_subject: "owner",
        operation: MembershipOperation::TransferOwner,
        target: Some(member),
    };
    assert!(matches!(
        mcp_membership_changes::preview(
            &pool,
            Request {
                target: Some(unlinked),
                ..transfer()
            },
            &"a1".repeat(32),
        )
        .await,
        Err(Error::TargetNotLinked)
    ));
    assert!(matches!(
        mcp_membership_changes::preview(
            &pool,
            Request {
                actor_id: member,
                actor_subject: "member",
                target: Some(owner),
                ..transfer()
            },
            &"a1".repeat(32),
        )
        .await,
        Err(Error::Workflow(MembershipError::Forbidden))
    ));
    let digest = "ab".repeat(32);
    let old = mcp_membership_changes::preview(&pool, transfer(), &digest)
        .await
        .unwrap();
    store
        .rename_member(RenameHouseholdMemberCommand {
            display_name: "新しい表示名".into(),
            ..rename(owner, member)
        })
        .await
        .unwrap();
    assert!(matches!(
        mcp_membership_changes::apply(&pool, transfer(), approval(&old, &digest)).await,
        Err(Error::StalePreview)
    ));

    let digest = "cd".repeat(32);
    let fresh = mcp_membership_changes::preview(&pool, transfer(), &digest)
        .await
        .unwrap();
    assert_eq!(fresh.display_name, "新しい表示名");
    assert!(matches!(
        mcp_membership_changes::apply(
            &pool,
            Request {
                household_id: second,
                ..transfer()
            },
            approval(&fresh, &digest),
        )
        .await,
        Err(Error::StalePreview)
    ));
    mcp_membership_changes::apply(&pool, transfer(), approval(&fresh, &digest))
        .await
        .unwrap();
    assert!(matches!(
        mcp_membership_changes::apply(&pool, transfer(), approval(&fresh, &digest)).await,
        Err(Error::Workflow(MembershipError::Forbidden))
    ));

    let remove = || Request {
        household_id: first,
        actor_id: member,
        actor_subject: "member",
        operation: MembershipOperation::Remove,
        target: Some(unlinked),
    };
    let digest = "ef".repeat(32);
    let removal = mcp_membership_changes::preview(&pool, remove(), &digest)
        .await
        .unwrap();
    mcp_membership_changes::apply(&pool, remove(), approval(&removal, &digest))
        .await
        .unwrap();

    let leave = || Request {
        household_id: first,
        actor_id: owner,
        actor_subject: "owner",
        operation: MembershipOperation::Leave,
        target: None,
    };
    let digest = "12".repeat(32);
    let departure = mcp_membership_changes::preview(&pool, leave(), &digest)
        .await
        .unwrap();
    mcp_membership_changes::apply(&pool, leave(), approval(&departure, &digest))
        .await
        .unwrap();
    assert!(matches!(
        mcp_membership_changes::apply(&pool, leave(), approval(&departure, &digest)).await,
        Err(Error::Workflow(MembershipError::Forbidden))
    ));
    let retained = household_members::table
        .filter(household_members::household_id.eq(first))
        .select((
            household_members::member_id,
            household_members::role,
            household_members::left_at.is_not_null(),
        ))
        .load::<(Uuid, String, bool)>(&mut conn)
        .await
        .unwrap();
    assert!(retained.contains(&(owner, "MEMBER".into(), true)));
    assert!(retained.contains(&(unlinked, "MEMBER".into(), true)));
    assert!(retained.contains(&(member, "OWNER".into(), false)));
    assert!(
        load_household(&pool, owner, second)
            .await
            .unwrap()
            .members
            .iter()
            .any(|row| row.id == owner)
    );
}

fn approval<'a>(preview: &'a Preview, digest: &'a str) -> Approval<'a> {
    Approval {
        preview_digest: digest,
        summary: &preview.summary,
        expected_revision: preview.household_revision,
    }
}
