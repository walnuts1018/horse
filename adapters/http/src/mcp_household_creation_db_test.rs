use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};

use super::*;

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[tokio::test]
async fn holder_of_a_verified_web_identity_can_create_without_membership_and_retry_safely() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO members (id, oidc_subject, display_name) VALUES
           ('00000000-0000-0000-0000-000000000011', 'existing-user', 'Owner'),
           ('00000000-0000-0000-0000-000000000012', 'other-user', 'Other');",
    )
    .await
    .unwrap();
    let origin = Url::parse("https://horse.example").unwrap();
    let invoke = async |subject: &str, args: Value| {
        execute(
            &pool,
            &origin,
            &VerifiedMcpActor(subject.to_owned()),
            args.as_object().cloned(),
        )
        .await
        .map(|result| result.structured_content.unwrap())
    };
    let key = Uuid::from_u128(1);
    let request = json!({"name": "  Travel  ", "idempotency_key": key});
    let missing = invoke("unregistered", request.clone()).await.unwrap_err();
    assert_eq!(missing.data.unwrap()["code"], "HORSE_LOGIN_REQUIRED");

    let mut forged_actor = request.clone();
    forged_actor["actor_id"] = json!(Uuid::from_u128(0x12));
    assert!(invoke("existing-user", forged_actor).await.is_err());
    let (first, second) = tokio::join!(
        invoke("existing-user", request.clone()),
        invoke("existing-user", request.clone()),
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(first["household_id"], second["household_id"]);
    assert_ne!(first["created"], second["created"]);
    assert_eq!(first["name"], "Travel");
    let id = Uuid::parse_str(first["household_id"].as_str().unwrap()).unwrap();
    let membership = sql_query(
        "SELECT count(*) AS count FROM household_members WHERE household_id = $1
         AND member_id = '00000000-0000-0000-0000-000000000011'
         AND left_at IS NULL AND role = 'OWNER'",
    )
    .bind::<SqlUuid, _>(id)
    .get_result::<Count>(&mut *conn)
    .await
    .unwrap();
    assert_eq!(membership.count, 1);
    let conflict = invoke(
        "existing-user",
        json!({"name": "Everyday", "idempotency_key": key}),
    )
    .await
    .unwrap_err();
    assert_eq!(conflict.data.unwrap()["code"], "IDEMPOTENCY_CONFLICT");

    let independent = invoke("other-user", request.clone()).await.unwrap();
    assert_ne!(independent["household_id"], first["household_id"]);
    assert_eq!(independent["created"], true);
    let another = invoke(
        "existing-user",
        json!({"name": "Travel", "idempotency_key": Uuid::from_u128(2)}),
    )
    .await
    .unwrap();
    assert_ne!(another["household_id"], first["household_id"]);

    sql_query("DELETE FROM households WHERE id = $1")
        .bind::<SqlUuid, _>(id)
        .execute(&mut *conn)
        .await
        .unwrap();
    let unavailable = invoke("existing-user", request).await.unwrap_err();
    assert_eq!(unavailable.data.unwrap()["code"], "HOUSEHOLD_UNAVAILABLE");
    let count = sql_query("SELECT count(*) AS count FROM households")
        .get_result::<Count>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(count.count, 2);
    drop(conn);
    postgres.terminate().await.unwrap();
}
