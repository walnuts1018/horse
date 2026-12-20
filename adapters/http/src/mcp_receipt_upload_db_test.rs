use axum::{body::Body, http::Request as HttpRequest};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{Jsonb, Text, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};
use tower::ServiceExt;

use super::*;
use crate::mcp::{
    document_download, document_tools::DocumentTool, observation_tools, pending_purchase_tool,
};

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
    let digest = file_credentials::digest(secret);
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
        router.clone().oneshot(wrong_type).await.unwrap().status(),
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
    assert_eq!(grant.source_kind, "receipt");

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
    assert_eq!(recovered["metadata_revision"], 2);
    let update = async |revision, title: &str, kind: Option<&str>| {
        let mut input = json!({
            "household_id": household_id,
            "document_id": document.document_id,
            "expected_revision": revision,
            "title": title,
        });
        if let Some(kind) = kind {
            input["source_kind"] = json!(kind);
        }
        super::super::document_tools::update_mcp(
            &pool,
            &actor,
            &households,
            input.as_object().cloned(),
        )
        .await
    };
    let blocked = update(2, "Not saved", Some("bank")).await.unwrap_err();
    assert_eq!(blocked.data.unwrap()["code"], "DOCUMENT_SOURCE_KIND_LOCKED");
    let original_registration = json!({
        "household_id": household_id,
        "title": "Saved label",
        "source_kind": "card",
        "evidence": {"kind": "file", "document_id": document.document_id}
    });
    assert_eq!(
        mcp("register_evidence", original_registration.clone())
            .await
            .unwrap()["metadata_revision"],
        2
    );
    let renamed = update(2, "店舗のカード利用控え", None)
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(renamed["metadata_revision"], 3);
    let stale = update(2, "Old title", None).await.unwrap_err();
    assert_eq!(stale.data.unwrap()["code"], "STALE_DOCUMENT_METADATA");
    let outdated = mcp("register_evidence", original_registration)
        .await
        .unwrap_err();
    assert_eq!(
        outdated.data.unwrap()["code"],
        "DOCUMENT_METADATA_VERSION_REQUIRED"
    );
    let read_back = DocumentTool::Get
        .call(
            &pool,
            &households,
            json!({
                "household_id": household_id,
                "document_id": document.document_id
            })
            .as_object()
            .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(read_back["name"], "receipt.png");
    assert_eq!(read_back["title"], "店舗のカード利用控え");
    assert_eq!(read_back["source_kind"], "card");
    assert_eq!(read_back["sha256"], "ab".repeat(32));
    assert_eq!(read_back["source_kind_editable"], false);
    let next = update(3, "12月の控え", None)
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(next["title"], "12月の控え");
    assert_eq!(next["metadata_revision"], 4);
    assert_eq!(snapshot().await, before);
    let response = crate::purchase_evidence_representation(&pool, member_id, existing).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    let detail: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(detail["evidence"].as_array().unwrap().len(), 1);
    let evidence = &detail["evidence"][0];
    assert_eq!(evidence["filename"], "receipt.png");
    assert_eq!(evidence["observation"]["rationale"], "Original reasoning");

    type UploadFixture<'a> = (&'a str, &'a str, &'a str, &'a [u8], &'a [u8]);
    let examples: [UploadFixture<'_>; 3] = [
        (
            "invoice.pdf",
            "application/pdf",
            "order",
            b"%PDF-1.7\n",
            b"%CDF-1.7\n",
        ),
        ("card.csv", "text/csv", "card", b"a,b\n", b"a,\0\n"),
        (
            "receipt.eml",
            "message/rfc822",
            "email",
            b"Subject: X\r\n",
            b"Subject: \0\r\n",
        ),
    ];
    for (index, (name, media_type, source_kind, bytes, invalid_bytes)) in
        examples.into_iter().enumerate()
    {
        let prepared = prepare(
            &pool,
            &origin,
            &actor,
            &households,
            json!({
                "household_id": household_id,
                "file_name": name,
                "content_type": media_type,
                "source_kind": source_kind,
                "byte_length": bytes.len(),
            })
            .as_object()
            .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap();
        let digest = file_credentials::digest(
            prepared["headers"]["Authorization"]
                .as_str()
                .unwrap()
                .strip_prefix("HorseUpload ")
                .unwrap(),
        );
        let spec = receipt_uploads::lookup(&pool, &digest).await.unwrap();
        let request = |body| HttpRequest::put(PATH).body(Body::from(body)).unwrap();
        assert_eq!(
            read_document_body(request(invalid_bytes), &spec)
                .await
                .unwrap_err()
                .status(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        );
        assert_eq!(
            read_document_body(request(bytes), &spec)
                .await
                .unwrap()
                .as_ref(),
            bytes,
        );
        let grant = receipt_uploads::claim(&pool, &digest).await.unwrap();
        let doc = receipt_uploads::register(
            &pool,
            grant,
            format!("test/{name}"),
            format!("{:064x}", index + 1),
        )
        .await
        .unwrap();
        let mut conn = pool.get().await.unwrap();
        let saved = sql_query(
            "SELECT jsonb_build_array(original_filename, mime_type, source_kind) AS value
             FROM source_documents WHERE id = $1",
        )
        .bind::<SqlUuid, _>(doc.document_id)
        .get_result::<Snapshot>(&mut *conn)
        .await
        .unwrap();
        assert_eq!(saved.value, json!([name, media_type, source_kind]));
    }

    let both = [
        households[0].clone(),
        HouseholdContext {
            household_id: Uuid::from_u128(2),
            name: "Other".into(),
            actor_id: member_id,
        },
    ];
    {
        let mut conn = pool.get().await.unwrap();
        let pair = sql_query(
            "INSERT INTO source_document_attachments
                (household_id, parent_document_id, child_document_id, attachment_index, filename, mime_type)
             SELECT parent.household_id, parent.id, child.id, 0, child.original_filename, child.mime_type
             FROM source_documents parent JOIN source_documents child
               ON child.household_id = parent.household_id
             WHERE parent.household_id = $1 AND parent.original_filename = 'receipt.eml'
               AND child.original_filename = 'invoice.pdf'
             RETURNING jsonb_build_array(parent_document_id, child_document_id) AS value",
        )
        .bind::<SqlUuid, _>(household_id)
        .get_result::<Snapshot>(&mut *conn)
        .await
        .unwrap()
        .value;
        drop(conn);
        for (document_id, kind) in pair.as_array().unwrap().iter().zip(["email", "order"]) {
            let mut patch = json!({
                "household_id": household_id,
                "document_id": document_id,
                "expected_revision": 1,
                "title": "資料の表示名",
                "source_kind": "bank",
            });
            let result = super::super::document_tools::update_mcp(
                &pool,
                &actor,
                &households,
                patch.as_object().cloned(),
            )
            .await
            .unwrap_err();
            assert_eq!(result.data.unwrap()["code"], "DOCUMENT_SOURCE_KIND_LOCKED");
            patch.as_object_mut().unwrap().remove("source_kind");
            let renamed = super::super::document_tools::update_mcp(
                &pool,
                &actor,
                &households,
                patch.as_object().cloned(),
            )
            .await
            .unwrap()
            .structured_content
            .unwrap();
            assert_eq!(renamed["title"], "資料の表示名");
            assert_eq!(renamed["source_kind"], kind);
            assert_eq!(renamed["metadata_revision"], 2);
        }
    }

    let call = async |tool: DocumentTool, input: Value| {
        tool.call(&pool, &both, input.as_object().cloned())
            .await
            .map(|result| result.structured_content.unwrap())
    };
    let page = call(
        DocumentTool::List,
        json!({"household_id": household_id, "first": 1}),
    )
    .await
    .unwrap();
    let cursor = page["next_cursor"].as_str().unwrap();
    let doc_id = &page["documents"][0]["document_id"];
    let next = call(
        DocumentTool::List,
        json!({"household_id": household_id, "first": 1, "after": cursor}),
    )
    .await
    .unwrap();
    assert_ne!(&next["documents"][0]["document_id"], doc_id);
    assert!(
        call(
            DocumentTool::List,
            json!({"household_id": household_id, "after": cursor, "source_kind": "order"}),
        )
        .await
        .is_err()
    );
    let invoice = call(
        DocumentTool::List,
        json!({"household_id": household_id, "file_name": "INVOICE", "source_kind": "order"}),
    )
    .await
    .unwrap();
    assert_eq!(invoice["documents"][0]["mime_type"], "application/pdf");
    assert_eq!(invoice["documents"].as_array().unwrap().len(), 1);
    let query = |scope| json!({"household_id": scope, "document_id": doc_id});
    let detail = call(DocumentTool::Get, query(household_id)).await.unwrap();
    assert_eq!(detail, page["documents"][0]);
    assert!(
        call(DocumentTool::Get, query(Uuid::from_u128(2)))
            .await
            .is_err()
    );

    let inline_id = Uuid::from_u128(0x40);
    {
        let mut conn = pool.get().await.unwrap();
        let inline_prefix = evidence_postgres::observation_ingestion::INLINE_OBJECT_PREFIX;
        sql_query(
            "INSERT INTO source_documents
                (id, household_id, sha256, object_key, mime_type, source_kind, original_filename,
                 created_by, metadata)
             VALUES ($1, $2, repeat('c', 64), $3, 'text/plain', 'receipt', 'note.txt', $4, $5)",
        )
        .bind::<SqlUuid, _>(inline_id)
        .bind::<SqlUuid, _>(household_id)
        .bind::<Text, _>(format!("{inline_prefix}{inline_id}"))
        .bind::<SqlUuid, _>(member_id)
        .bind::<Jsonb, _>(json!({"inlineText": "Receipt note"}))
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    let prepare_download = async |scope| {
        document_download::prepare(
            &pool,
            &origin,
            &actor,
            &both,
            json!({"household_id": scope, "document_id": inline_id})
                .as_object()
                .cloned(),
        )
        .await
        .map(|result| result.structured_content.unwrap())
    };
    assert!(prepare_download(Uuid::from_u128(2)).await.is_err());
    let download = prepare_download(household_id).await.unwrap();
    let auth = download["headers"]["Authorization"].as_str().unwrap();
    assert_eq!(
        download["download_url"],
        "https://horse.example/documents/mcp-download"
    );
    let download_request = |method, credential: &str| {
        HttpRequest::builder()
            .method(method)
            .uri(document_download::PATH)
            .header(header::AUTHORIZATION, credential)
            .body(Body::empty())
            .unwrap()
    };
    let head = router
        .clone()
        .oneshot(download_request(axum::http::Method::HEAD, auth))
        .await
        .unwrap();
    assert_eq!(head.status(), StatusCode::METHOD_NOT_ALLOWED);
    let get = |credential| download_request(axum::http::Method::GET, credential);
    let (first, second) = tokio::join!(
        router.clone().oneshot(get(auth)),
        router.clone().oneshot(get(auth)),
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    let downloaded = match (first.status(), second.status()) {
        (StatusCode::OK, StatusCode::UNAUTHORIZED) => first,
        (StatusCode::UNAUTHORIZED, StatusCode::OK) => second,
        _ => panic!("a document download credential must be single-use"),
    };
    assert_eq!(
        downloaded.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(
        to_bytes(downloaded.into_body(), 1024)
            .await
            .unwrap()
            .as_ref(),
        b"Receipt note"
    );
    let regular_id = Uuid::from_u128(0x41);
    {
        let mut conn = pool.get().await.unwrap();
        sql_query(
            "INSERT INTO members (id, oidc_subject, display_name) VALUES ($1, 'regular', 'Reader')",
        )
        .bind::<SqlUuid, _>(regular_id)
        .execute(&mut *conn)
        .await
        .unwrap();
        sql_query(
            "INSERT INTO household_members (household_id, member_id, role) VALUES ($1, $2, 'MEMBER')",
        )
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(regular_id)
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    let regular_memberships = [HouseholdContext {
        household_id,
        actor_id: regular_id,
        name: "Test".into(),
    }];
    let export_args = json!({"household_id": household_id, "format": "json"});
    assert!(
        document_download::prepare_export(
            &pool,
            &origin,
            &VerifiedMcpActor("regular".into()),
            &regular_memberships,
            export_args.as_object().cloned(),
        )
        .await
        .is_err()
    );
    let export = document_download::prepare_export(
        &pool,
        &origin,
        &actor,
        &both,
        export_args.as_object().cloned(),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    assert_eq!(
        export["download_url"],
        "https://horse.example/exports/mcp-download"
    );
    let export_auth = export["headers"]["Authorization"].as_str().unwrap();
    let wrong_endpoint = router.clone().oneshot(get(export_auth)).await.unwrap();
    assert_eq!(wrong_endpoint.status(), StatusCode::UNAUTHORIZED);
    let export_request = || {
        HttpRequest::get(document_download::EXPORT_PATH)
            .header(header::AUTHORIZATION, export_auth)
            .body(Body::empty())
            .unwrap()
    };
    let exported = router.clone().oneshot(export_request()).await.unwrap();
    assert_eq!(exported.status(), StatusCode::OK);
    assert_eq!(exported.headers()[header::CONTENT_TYPE], "application/json");
    let content = to_bytes(exported.into_body(), 65_536).await.unwrap();
    let exported: Value = serde_json::from_slice(&content).unwrap();
    assert_eq!(
        exported["datasets"]["households"][0]["id"],
        json!(household_id)
    );
    let replay = router.clone().oneshot(export_request()).await.unwrap();
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
    let before_role_change = document_download::prepare_export(
        &pool,
        &origin,
        &actor,
        &both,
        json!({"household_id": household_id, "format": "csv"})
            .as_object()
            .cloned(),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            "UPDATE household_members SET role = CASE
                WHEN member_id = '00000000-0000-0000-0000-000000000010' THEN 'MEMBER'
                ELSE 'OWNER'
             END
             WHERE household_id = '00000000-0000-0000-0000-000000000001'
               AND member_id IN ('00000000-0000-0000-0000-000000000010',
                                 '00000000-0000-0000-0000-000000000041');",
        )
        .await
        .unwrap();
    }
    let downgraded = HttpRequest::get(document_download::EXPORT_PATH)
        .header(
            header::AUTHORIZATION,
            before_role_change["headers"]["Authorization"]
                .as_str()
                .unwrap(),
        )
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.clone().oneshot(downgraded).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let before_revocation = prepare_download(household_id).await.unwrap();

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
                source_kind: "receipt",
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
    assert!(
        document_download::prepare_export(
            &pool,
            &origin,
            &actor,
            &both,
            json!({"household_id": household_id, "format": "csv"})
                .as_object()
                .cloned(),
        )
        .await
        .is_err()
    );
    let revoked_header = before_revocation["headers"]["Authorization"]
        .as_str()
        .unwrap();
    let revoked = router.oneshot(get(revoked_header)).await.unwrap();
    assert_eq!(revoked.status(), StatusCode::UNAUTHORIZED);
    postgres.terminate().await.unwrap();
}
