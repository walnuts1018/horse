use diesel_async::SimpleAsyncConnection;
use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};
use household_application::invitation::HouseholdInvitationHandler;
use household_postgres::household_invitation::PostgresHouseholdInvitationHandler;

use super::*;

#[tokio::test]
async fn invitation_tools_preserve_owner_household_and_link_lifetime_contract() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            "INSERT INTO households (id, name) VALUES
               ('00000000-0000-0000-0000-000000000001', 'First'),
               ('00000000-0000-0000-0000-000000000002', 'Other');
             INSERT INTO members (id, oidc_subject, display_name) VALUES
               ('00000000-0000-0000-0000-000000000011', 'owner', 'Owner'),
               ('00000000-0000-0000-0000-000000000012', 'member', 'Member');
             INSERT INTO household_members (household_id, member_id, role) VALUES
               ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000011', 'OWNER'),
               ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000011', 'OWNER'),
               ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000012', 'MEMBER');",
        )
        .await
        .unwrap();
    }
    let schema = Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(
            Arc::new(PostgresHouseholdInvitationHandler::new(pool.clone()))
                as Arc<dyn HouseholdInvitationHandler>,
        )
        .finish();
    let origin = Url::parse("https://horse.example").unwrap();
    let first = Uuid::from_u128(1);
    let other = Uuid::from_u128(2);
    let owner = Uuid::from_u128(0x11);
    let member = Uuid::from_u128(0x12);
    let run = async |actor_id, tool: InvitationTool, args: Value| {
        let scopes = [
            HouseholdContext {
                household_id: first,
                actor_id,
                name: "First".into(),
            },
            HouseholdContext {
                household_id: other,
                actor_id,
                name: "Other".into(),
            },
        ];
        tool.execute(&schema, &origin, &scopes, args.as_object().cloned())
            .await
            .map(|result| result.structured_content.unwrap())
    };
    let create = |days| json!({"household_id": first, "expires_in_days": days});
    assert!(
        run(member, InvitationTool::Create, create(1))
            .await
            .is_err()
    );
    assert!(run(owner, InvitationTool::Create, create(0)).await.is_err());
    let first_link = run(owner, InvitationTool::Create, create(1)).await.unwrap();
    let new_link = run(owner, InvitationTool::Create, create(7)).await.unwrap();
    let url = Url::parse(first_link["invitation_url"].as_str().unwrap()).unwrap();
    assert_eq!(url.origin(), origin.origin());
    assert_eq!(url.path(), "/");
    assert!(url.query().is_none());
    let token = url.fragment().unwrap().strip_prefix("invite=").unwrap();

    let list_args = json!({"household_id": first});
    assert!(
        run(member, InvitationTool::List, list_args.clone())
            .await
            .is_err()
    );
    let list = run(owner, InvitationTool::List, list_args.clone())
        .await
        .unwrap();
    assert_eq!(list["total_count"], 2);
    assert!(!list.to_string().contains(token));
    let first_id = &first_link["invitation"]["invitation_id"];
    let second_id = &new_link["invitation"]["invitation_id"];
    let previous = list["invitations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|invite| &invite["invitation_id"] == first_id)
        .unwrap();
    assert_eq!(
        previous["expires_at"],
        first_link["invitation"]["expires_at"]
    );
    assert_eq!(previous["status"], "pending");

    let revoke_args =
        |household_id| json!({"household_id": household_id, "invitation_id": first_id});
    assert!(
        run(owner, InvitationTool::Revoke, revoke_args(other))
            .await
            .is_err()
    );
    assert!(
        run(member, InvitationTool::Revoke, revoke_args(first))
            .await
            .is_err()
    );
    let revoked = run(owner, InvitationTool::Revoke, revoke_args(first))
        .await
        .unwrap();
    assert_eq!(revoked["invitation"]["status"], "revoked");
    assert!(!revoked.to_string().contains(token));
    let list = run(owner, InvitationTool::List, list_args).await.unwrap();
    let still_pending = list["invitations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|invite| &invite["invitation_id"] == second_id)
        .unwrap();
    assert_eq!(still_pending["status"], "pending");
    assert_eq!(
        still_pending["expires_at"],
        new_link["invitation"]["expires_at"]
    );
    postgres.terminate().await.unwrap();
}
