use axum::{body::Body, http::Request as HttpRequest};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{Jsonb, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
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
                 '00000000-0000-0000-0000-000000000010', 'OWNER'),
                ('00000000-0000-0000-0000-000000000002',
                 '00000000-0000-0000-0000-000000000010', 'OWNER');
         INSERT INTO purchases
             (id, household_id, occurred_at, merchant, status, allocation_rule_version, created_by, review_status)
         VALUES ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000001',
                 '2026-12-19T00:00:00Z', 'Existing', 'POSTED', 0, '00000000-0000-0000-0000-000000000010', 'confirmed');
         INSERT INTO source_documents
             (id, household_id, sha256, object_key, mime_type, source_kind, original_filename, created_by)
         VALUES ('00000000-0000-0000-0000-000000000030', '00000000-0000-0000-0000-000000000002',
                 repeat('a', 64), 'test/other.png', 'image/png', 'receipt', 'other.png',
                 '00000000-0000-0000-0000-000000000010');",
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
    assert_eq!(prepared["put_response"]["document_id_field"], "document_id");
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
            "title": "Saved label",
            "source_kind": "card",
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
    assert_eq!(reused["title"], "Saved label");
    assert_eq!(reused["source_kind"], "card");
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

    #[derive(QueryableByName)]
    struct Snapshot {
        #[diesel(sql_type = Jsonb)]
        value: Value,
    }
    let existing = Uuid::from_u128(0x20);
    let snapshot = async || {
        let mut conn = pool.get().await.unwrap();
        sql_query("SELECT to_jsonb(p) AS value FROM purchases p WHERE id = $1")
            .bind::<SqlUuid, _>(existing)
            .get_result::<Snapshot>(&mut *conn)
            .await
            .unwrap()
            .value
    };
    let before = snapshot().await;
    let mcp = async |name, arguments: Value| {
        observation_tools::execute(
            &pool,
            &actor,
            &households,
            name,
            arguments.as_object().cloned(),
        )
        .await
        .map(|result| result.structured_content.unwrap())
    };
    let purchase_id = horse_graphql_api::node_id::encode(
        horse_graphql_api::node_id::NodeKind::Purchase,
        existing,
    );
    let args = |id, evidence, text: &str| {
        json!({
            "household_id": household_id,
            "purchase_id": id,
            "document_id": evidence,
            "rationale": text,
        })
    };
    let initial = mcp(
        "attach_purchase_evidence",
        args(
            purchase_id.as_str(),
            document.document_id,
            "Original reasoning",
        ),
    )
    .await
    .unwrap();
    assert_eq!(initial["created"], true);
    let legacy_purchase_id = existing.to_string();
    let replay = mcp(
        "attach_purchase_evidence",
        args(
            legacy_purchase_id.as_str(),
            document.document_id,
            "Do not overwrite",
        ),
    )
    .await
    .unwrap();
    assert_eq!(replay["link_id"], initial["link_id"]);
    assert_eq!(replay["created"], false);
    assert!(
        mcp(
            "attach_purchase_evidence",
            args(
                purchase_id.as_str(),
                Uuid::from_u128(0x30),
                "Other household"
            ),
        )
        .await
        .is_err()
    );
    let existing_pending = mcp(
        "attach_purchase_evidence",
        args(
            purchase["purchase_id"].as_str().unwrap(),
            document.document_id,
            "Existing attachment",
        ),
    )
    .await
    .unwrap();
    assert_eq!(existing_pending["created"], false);
    assert_eq!(snapshot().await, before);
    let recovered = mcp(
        "register_evidence",
        json!({
            "household_id": household_id,
            "evidence": {"kind": "file", "document_id": document.document_id},
        }),
    )
    .await
    .unwrap();
    assert_eq!(recovered["title"], "Saved label");
    assert_eq!(recovered["source_kind"], "card");
    let response = crate::purchase_evidence_representation(&pool, member_id, existing).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    let detail: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(detail["evidence"].as_array().unwrap().len(), 1);
    let evidence = &detail["evidence"][0];
    assert_eq!(evidence["filename"], "receipt.png");
    assert_eq!(evidence["observation"]["rationale"], "Original reasoning");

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
