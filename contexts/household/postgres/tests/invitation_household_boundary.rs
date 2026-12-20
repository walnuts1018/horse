use chrono::{Duration, Utc};
use diesel::{
    ExpressionMethods, QueryDsl,
    dsl::sql,
    insert_into,
    result::Error as DieselError,
    sql_types::{Bool, Integer, Timestamptz},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_postgres_common::schema::public::{household_invitations, household_members, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use household_application::{
    create_household::CreateHouseholdCommand,
    invitation::{
        AcceptInvitationRequest, HouseholdInvitationHandler, InvitationHandlerError, MemberId,
        RevokeInvitationCommand,
    },
};
use household_postgres::household_invitation::{
    HouseholdInvitationError, McpInvitationError, PostgresHouseholdInvitationHandler,
    accept_mcp_invitation, preview_mcp_invitation,
};
use uuid::Uuid;

#[tokio::test]
async fn another_household_owner_cannot_access_invitation_without_its_token() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();

    let invited_household_owner = Uuid::now_v7();
    let other_household_owner = Uuid::now_v7();
    {
        let mut conn = pool.get().await.unwrap();
        for (id, subject, name) in [
            (
                invited_household_owner,
                "invitation-boundary-invited-owner",
                "Invited household owner",
            ),
            (
                other_household_owner,
                "invitation-boundary-other-owner",
                "Other household owner",
            ),
        ] {
            insert_into(members::table)
                .values((
                    members::id.eq(id),
                    members::oidc_subject.eq(subject),
                    members::display_name.eq(name),
                ))
                .execute(&mut conn)
                .await
                .unwrap();
        }
    }

    let invited_household = household_postgres::create_household::persist_create_household(
        &pool,
        CreateHouseholdCommand {
            actor_id: invited_household_owner.into(),
            name: "Invited household".to_owned(),
            member_names: Vec::new(),
        },
    )
    .await
    .unwrap();
    let invited_household_id = Uuid::parse_str(&invited_household.household_id).unwrap();
    let other_household = household_postgres::create_household::persist_create_household(
        &pool,
        CreateHouseholdCommand {
            actor_id: other_household_owner.into(),
            name: "Other household".to_owned(),
            member_names: Vec::new(),
        },
    )
    .await
    .unwrap();
    let other_household_id = Uuid::parse_str(&other_household.household_id).unwrap();

    let invitation_id = Uuid::now_v7();
    let valid_token_hash = [7; 32];
    let now = Utc::now();
    {
        let mut conn = pool.get().await.unwrap();
        insert_into(household_invitations::table)
            .values((
                household_invitations::id.eq(invitation_id),
                household_invitations::household_id.eq(invited_household_id),
                household_invitations::token_hash.eq(valid_token_hash.to_vec()),
                household_invitations::expires_at.eq(now + Duration::days(1)),
                household_invitations::created_by.eq(invited_household_owner),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }

    let listed = household_postgres::household_invitation::list_invitations(
        &pool,
        other_household_owner,
        invited_household_id,
        None,
        None,
        Some(10),
        None,
    )
    .await;
    assert!(matches!(
        listed,
        Err(household_postgres::household_invitation::HouseholdInvitationError::HouseholdNotFound)
    ));

    let revoked = household_postgres::household_invitation::revoke_invitation(
        &pool,
        RevokeInvitationCommand {
            actor_id: other_household_owner.to_string(),
            household_id: invited_household_id.to_string(),
            invitation_id: invitation_id.to_string(),
        },
        now,
    )
    .await;
    assert!(matches!(
        revoked,
        Err(household_postgres::household_invitation::HouseholdInvitationError::MemberNotFound)
    ));

    let accepted = household_postgres::household_invitation::accept_invitation_by_token(
        &pool,
        MemberId::from(other_household_owner),
        [8; 32],
        now,
    )
    .await;
    assert!(matches!(
        accepted,
        Err(household_postgres::household_invitation::HouseholdInvitationError::InvitationNotFound)
    ));

    let invitation_state = {
        let mut conn = pool.get().await.unwrap();
        household_invitations::table
            .filter(household_invitations::id.eq(invitation_id))
            .select((
                household_invitations::accepted_by,
                household_invitations::accepted_at,
                household_invitations::revoked_at,
            ))
            .first::<(
                Option<Uuid>,
                Option<chrono::DateTime<Utc>>,
                Option<chrono::DateTime<Utc>>,
            )>(&mut conn)
            .await
            .unwrap()
    };
    assert_eq!(invitation_state, (None, None, None));

    let other_household_membership = {
        let mut conn = pool.get().await.unwrap();
        household_members::table
            .filter(household_members::household_id.eq(invited_household_id))
            .filter(household_members::member_id.eq(other_household_owner))
            .select(household_members::member_id)
            .first::<Uuid>(&mut conn)
            .await
    };
    assert!(other_household_membership.is_err());
    assert_ne!(invited_household_id, other_household_id);

    let subject = "invitation-boundary-other-owner";
    let preview = preview_mcp_invitation(&pool, subject, valid_token_hash)
        .await
        .unwrap();
    assert_eq!(preview.household_id, invited_household_id);
    assert!(!preview.already_member);

    let mut holder = pool.get().await.unwrap();
    let accepting = holder
        .transaction::<_, DieselError, _>(async |conn| {
            let blocker_pid = diesel::select(sql::<Integer>("pg_backend_pid()"))
                .get_result::<i32>(&mut *conn)
                .await?;
            household_invitations::table
                .find(invitation_id)
                .for_update()
                .select(household_invitations::id)
                .first::<Uuid>(&mut *conn)
                .await?;
            let handler = PostgresHouseholdInvitationHandler::new(pool.clone());
            let accepting = tokio::spawn(async move {
                handler
                    .accept(AcceptInvitationRequest {
                        member_id: other_household_owner.to_string(),
                        token_hash: valid_token_hash,
                    })
                    .await
            });

            let mut observer = pool.get().await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    let waiting = diesel::select(
                        sql::<Bool>("EXISTS (SELECT 1 FROM pg_stat_activity AS activity WHERE ")
                            .bind::<Integer, _>(blocker_pid)
                            .sql(
                                " = ANY(pg_blocking_pids(activity.pid))
                                  AND activity.query ILIKE '%household_invitations%'
                                  AND activity.query ILIKE '%FOR UPDATE%')",
                            ),
                    )
                    .get_result::<bool>(&mut *observer)
                    .await?;
                    if waiting {
                        return Ok::<(), DieselError>(());
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("acceptance to wait on the invitation row")?;
            // 受諾リクエストがロックを待ってから期限を迎える状況を、実時間の長い待機なしに作る。
            diesel::update(household_invitations::table.find(invitation_id))
                .set(household_invitations::expires_at.eq(sql::<Timestamptz>("clock_timestamp()")))
                .execute(conn)
                .await?;
            Ok(accepting)
        })
        .await
        .unwrap();
    let result = accepting.await.unwrap();
    assert!(
        matches!(result, Err(InvitationHandlerError::Conflict)),
        "{result:?}"
    );
    let result = accept_mcp_invitation(
        &pool,
        subject,
        valid_token_hash,
        preview.household_id,
        &preview.household_name,
    )
    .await;
    assert!(
        matches!(
            result,
            Err(McpInvitationError::Invitation(
                HouseholdInvitationError::Conflict
            ))
        ),
        "{result:?}"
    );
    let expired_and_unconsumed = household_invitations::table
        .find(invitation_id)
        .select(sql::<Bool>(
            "expires_at <= clock_timestamp() AND accepted_by IS NULL
             AND accepted_at IS NULL AND revoked_at IS NULL",
        ))
        .first::<bool>(&mut *holder)
        .await
        .unwrap();
    assert!(expired_and_unconsumed);
    let joined = diesel::select(diesel::dsl::exists(
        household_members::table
            .filter(household_members::household_id.eq(invited_household_id))
            .filter(household_members::member_id.eq(other_household_owner)),
    ))
    .get_result::<bool>(&mut *holder)
    .await
    .unwrap();
    assert!(!joined);
    drop(holder);
    postgres.terminate().await.unwrap();
}
