use axum::{body::Body, http::Request as HttpRequest};
use diesel_async::SimpleAsyncConnection;
use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};
use tower::ServiceExt;

use super::*;
use crate::mcp::{observation_tools, pending_purchase_tool};

#[tokio::test]
async fn receipt_upload_grant_is_scoped_and_returns_a_reusable_document_id() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name)
         VALUES ('00000000-0000-0000-0000-000000000001', 'Test'),
                ('00000000-0000-0000-0000-000000000002', 'Other');
         INSERT INTO members (id, oidc_subject, display_name)
         VALUES ('00000000-0000-0000-0000-000000000010', 'receipt-agent', 'Writer');
         INSERT INTO household_members (household_id, member_id, role)
         VALUES ('00000000-0000-0000-0000-000000000001',
                 '00000000-0000-0000-0000-000000000010', 'OWNER');",
    )
    .await
    .unwrap();
    drop(conn);
    let household_id = Uuid::from_u128(1);
    let member_id = Uuid::from_u128(0x10);
    let households = [HouseholdContext {
        household_id,
        name: "Test".into(),
        actor_id: member_id,
    }];
    let actor = VerifiedMcpActor("receipt-agent".into());
    let origin = Url::parse("https://horse.example/").unwrap();
    let metadata = |household_id| {
        json!({
            "household_id": household_id,
            "file_name": "receipt.png",
            "content_type": "image/png",
            "byte_length": 12,
        })
        .as_object()
        .cloned()
    };
    let denied = prepare(
        &pool,
        &origin,
        &actor,
        &households,
        metadata(Uuid::from_u128(2)),
    )
    .await;
    assert!(denied.is_err());
    let prepared = prepare(&pool, &origin, &actor, &households, metadata(household_id))
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(
        prepared["upload_url"],
        "https://horse.example/uploads/mcp-receipt"
    );
    assert_eq!(prepared["method"], "PUT");
    assert_eq!(prepared["headers"]["Content-Type"], "image/png");
    let secret = prepared["headers"]["Authorization"]
        .as_str()
        .unwrap()
        .strip_prefix("HorseUpload ")
        .unwrap();
    let digest = token_digest(secret);
    let schema = async_graphql::Schema::build(QueryRoot, MutationRoot, SubscriptionRoot).finish();
    let router = crate::router(pool.clone(), crate::Config::default(), schema);
    let untrusted = HttpRequest::put(PATH)
        .header(header::AUTHORIZATION, format!("Bearer {secret}"))
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(untrusted).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let wrong_type = HttpRequest::put(PATH)
        .header(
            header::AUTHORIZATION,
            prepared["headers"]["Authorization"].as_str().unwrap(),
        )
        .header(header::CONTENT_TYPE, "image/jpeg")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.oneshot(wrong_type).await.unwrap().status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    let (first, second) = tokio::join!(
        receipt_uploads::claim(&pool, &digest),
        receipt_uploads::claim(&pool, &digest)
    );
    let grant = match (first, second) {
        (Ok(grant), Err(Error::Denied)) | (Err(Error::Denied), Ok(grant)) => grant,
        _ => panic!("exactly one attempt must consume the upload"),
    };
    assert_eq!(grant.household_id, household_id);
    assert_eq!(grant.member_id, member_id);
    assert_eq!(grant.byte_length, 12);
    assert_eq!(grant.media_type, "image/png");

    let document =
        receipt_uploads::register(&pool, grant, "test/receipt.png".into(), "ab".repeat(32))
            .await
            .unwrap();
    let reused = observation_tools::execute(
        &pool,
        &actor,
        &households,
        "register_evidence",
        json!({
            "household_id": household_id,
            "source_kind": "receipt",
            "evidence": {"kind": "file", "document_id": document.document_id}
        })
        .as_object()
        .cloned(),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    assert_eq!(reused["document_id"], json!(document.document_id));
    let purchase = pending_purchase_tool::execute(
        &pool,
        &actor,
        &households,
        json!({
            "household_id": household_id,
            "occurred_on": "2026-12-19",
            "merchant": "Shop",
            "items": [{"name": "Item", "amount_yen": 15}],
            "document_id": document.document_id,
            "idempotency_key": "receipt-upload-test"
        })
        .as_object()
        .cloned(),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    assert_eq!(purchase["created"], true);

    let expired = "11".repeat(32);
    let ready = "22".repeat(32);
    for digest in [&expired, &ready] {
        receipt_uploads::issue(
            &pool,
            household_id,
            member_id,
            &actor.0,
            digest,
            ReceiptSpecification {
                file_name: "receipt.png",
                media_type: "image/png",
                byte_length: 12,
            },
        )
        .await
        .unwrap();
    }
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "UPDATE mcp_receipt_uploads SET expires_at = now() - INTERVAL '1 second'
         WHERE token_digest = repeat('11', 32);",
    )
    .await
    .unwrap();
    assert!(matches!(
        receipt_uploads::claim(&pool, &expired).await,
        Err(Error::Denied)
    ));
    let received = receipt_uploads::claim(&pool, &ready).await.unwrap();
    conn.batch_execute(
        "UPDATE household_members SET left_at = now() WHERE member_id =
            '00000000-0000-0000-0000-000000000010';",
    )
    .await
    .unwrap();
    drop(conn);
    assert!(matches!(
        receipt_uploads::register(&pool, received, "test/denied.png".into(), "cd".repeat(32)).await,
        Err(Error::Denied)
    ));
    postgres.terminate().await.unwrap();
}
