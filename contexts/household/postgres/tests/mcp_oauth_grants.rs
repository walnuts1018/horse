use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_postgres_common::schema::public::{household_members, mcp_oauth_subject_links, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use household_application::create_household::CreateHouseholdCommand;
use household_postgres::{
    create_household::persist_create_household,
    mcp_grants::{
        GrantedScopes, McpGrantAdmin, McpGrantAdminError, McpScope, OAuthIdentity, authorize,
        list_authorized, observe_client,
    },
};
use uuid::Uuid;

#[tokio::test]
async fn mcp_permissions_follow_client_scope_household_and_current_ownership() {
    let pg = TestPostgres::start().await.unwrap();
    apply_migrations(pg.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(pg.connection_url())
        .await
        .unwrap();

    let owner = Uuid::now_v7();
    let member = Uuid::now_v7();
    let other_owner = Uuid::now_v7();
    let mut conn = pool.get().await.unwrap();
    for (id, subject) in [(owner, "owner"), (member, "member"), (other_owner, "other")] {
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

    let first = persist_create_household(
        &pool,
        CreateHouseholdCommand {
            actor_id: owner.into(),
            name: "First household".to_owned(),
            member_names: Vec::new(),
        },
    )
    .await
    .unwrap();
    let second = persist_create_household(
        &pool,
        CreateHouseholdCommand {
            actor_id: other_owner.into(),
            name: "Second household".to_owned(),
            member_names: Vec::new(),
        },
    )
    .await
    .unwrap();
    let first_id = Uuid::parse_str(&first.household_id).unwrap();
    let second_id = Uuid::parse_str(&second.household_id).unwrap();
    insert_into(household_members::table)
        .values((
            household_members::household_id.eq(first_id),
            household_members::member_id.eq(member),
            household_members::role.eq("MEMBER"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();

    let issuer = "https://issuer.sample.walnuts.dev";
    let admin = McpGrantAdmin::new(pool.clone(), issuer.to_owned());
    let client_id = "muse-client";
    let identity = OAuthIdentity {
        issuer,
        subject: "authplane-opaque-owner",
        client_id,
    };
    let scopes = GrantedScopes {
        read: true,
        write_pending: true,
        write_document: false,
    };
    for unauthorized in [member, other_owner] {
        assert!(matches!(
            admin
                .set_grant(unauthorized, first_id, client_id, scopes)
                .await,
            Err(McpGrantAdminError::NotFound)
        ));
    }
    assert!(
        list_authorized(&mut conn, &identity, McpScope::Read)
            .await
            .unwrap()
            .is_empty()
    );

    assert!(matches!(
        admin.set_grant(owner, first_id, client_id, scopes).await,
        Err(McpGrantAdminError::NotFound)
    ));
    observe_client(&pool, &identity).await.unwrap();
    assert!(
        admin
            .list_client_candidates(owner, first_id)
            .await
            .unwrap()
            .is_empty()
    );
    insert_into(mcp_oauth_subject_links::table)
        .values((
            mcp_oauth_subject_links::issuer.eq(issuer),
            mcp_oauth_subject_links::subject.eq(identity.subject),
            mcp_oauth_subject_links::member_id.eq(owner),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    observe_client(&pool, &identity).await.unwrap();
    assert_eq!(
        admin
            .list_client_candidates(owner, first_id)
            .await
            .unwrap()
            .into_iter()
            .map(|candidate| candidate.client_id)
            .collect::<Vec<_>>(),
        [client_id]
    );
    assert!(
        admin
            .list_client_candidates(other_owner, second_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        admin.list_client_candidates(member, first_id).await,
        Err(McpGrantAdminError::NotFound)
    ));
    assert!(
        list_authorized(&mut conn, &identity, McpScope::Read)
            .await
            .unwrap()
            .is_empty()
    );
    let grant = admin
        .set_grant(owner, first_id, client_id, scopes)
        .await
        .unwrap();
    assert!(
        admin
            .list_client_candidates(owner, first_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        admin.list_grants(owner, first_id).await.unwrap().as_slice(),
        std::slice::from_ref(&grant)
    );
    assert_eq!(
        list_authorized(&mut conn, &identity, McpScope::Read)
            .await
            .unwrap()
            .iter()
            .map(|row| (row.household_id, row.actor_id))
            .collect::<Vec<_>>(),
        [(first_id, owner)]
    );

    conn.transaction::<_, diesel::result::Error, _>(async |conn| {
        assert_eq!(
            authorize(conn, &identity, first_id, McpScope::WritePending).await?,
            Some(owner)
        );
        assert_eq!(
            authorize(conn, &identity, first_id, McpScope::WriteDocument).await?,
            None
        );
        assert_eq!(
            authorize(conn, &identity, second_id, McpScope::Read).await?,
            None
        );
        for invalid_identity in [
            OAuthIdentity {
                client_id: "gemini-client",
                ..identity
            },
            OAuthIdentity {
                subject: "owner",
                ..identity
            },
            OAuthIdentity {
                issuer: "https://other.sample.walnuts.dev",
                ..identity
            },
        ] {
            assert_eq!(
                authorize(conn, &invalid_identity, first_id, McpScope::Read).await?,
                None
            );
        }
        Ok(())
    })
    .await
    .unwrap();

    assert!(matches!(
        admin.revoke_grant(other_owner, second_id, grant.id).await,
        Err(McpGrantAdminError::NotFound)
    ));
    admin.revoke_grant(owner, first_id, grant.id).await.unwrap();
    assert!(
        list_authorized(&mut conn, &identity, McpScope::Read)
            .await
            .unwrap()
            .is_empty()
    );
    admin
        .set_grant(owner, first_id, client_id, scopes)
        .await
        .unwrap();
    for role in ["MEMBER", "OWNER"] {
        diesel::update(household_members::table.find((first_id, owner)))
            .set(household_members::role.eq(role))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    assert!(
        list_authorized(&mut conn, &identity, McpScope::Read)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(admin.list_grants(owner, first_id).await.unwrap().is_empty());
}
