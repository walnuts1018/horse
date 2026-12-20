use super::{document_reads::load_document_header, parse_household_id, require_household_member};
use chrono::Utc;
use diesel::{ExpressionMethods, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{
    household_members, households, members, source_documents,
};
use uuid::Uuid;

#[tokio::test]
async fn household_member_cannot_read_another_households_document_header() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let owner_id = Uuid::now_v7();
    let outsider_id = Uuid::now_v7();
    let household_id = Uuid::now_v7();
    let document_id = Uuid::now_v7();
    let now = Utc::now();
    {
        let mut conn = pool.get().await.unwrap();
        for (id, subject) in [
            (owner_id, "document-access-owner"),
            (outsider_id, "document-access-outsider"),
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
        insert_into(households::table)
            .values((
                households::id.eq(household_id),
                households::name.eq("Document access household"),
                households::created_at.eq(now),
                households::updated_at.eq(now),
                households::revision.eq(1_i64),
                households::default_allocation_version.eq(1_i64),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(household_id),
                household_members::member_id.eq(owner_id),
                household_members::role.eq("OWNER"),
                household_members::joined_at.eq(now),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(source_documents::table)
            .values((
                source_documents::id.eq(document_id),
                source_documents::household_id.eq(household_id),
                source_documents::sha256.eq("a".repeat(64)),
                source_documents::object_key.eq("household/originals/document"),
                source_documents::mime_type.eq("image/jpeg"),
                source_documents::source_kind.eq("receipt"),
                source_documents::original_filename.eq("receipt.jpg"),
                source_documents::metadata.eq(serde_json::json!({})),
                source_documents::created_by.eq(owner_id),
                source_documents::created_at.eq(now),
            ))
            .execute(&mut conn)
            .await
            .unwrap();

        let visible = load_document_header(&mut conn, owner_id, document_id)
            .await
            .unwrap();
        assert!(visible.is_some());
        let hidden = load_document_header(&mut conn, outsider_id, document_id)
            .await
            .unwrap();
        assert!(hidden.is_none());
    }
    postgres.terminate().await.unwrap();
}

#[tokio::test]
async fn uploaded_documents_are_deduplicated_within_each_household() {
    use evidence_application::RegisterDocumentCommand;
    use evidence_postgres::document_registration::register_document;

    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let member_a = Uuid::now_v7();
    let member_b = Uuid::now_v7();
    let household_a = Uuid::now_v7();
    let household_b = Uuid::now_v7();
    {
        let mut conn = pool.get().await.unwrap();
        for (member, household, subject) in
            [(member_a, household_a, "a"), (member_b, household_b, "b")]
        {
            insert_into(members::table)
                .values((
                    members::id.eq(member),
                    members::oidc_subject.eq(subject),
                    members::display_name.eq(subject),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
            insert_into(households::table)
                .values((households::id.eq(household), households::name.eq(subject)))
                .execute(&mut *conn)
                .await
                .unwrap();
            insert_into(household_members::table)
                .values((
                    household_members::household_id.eq(household),
                    household_members::member_id.eq(member),
                    household_members::role.eq("OWNER"),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
        }
    }
    let request = |household_id, created_by, key: &str| RegisterDocumentCommand {
        household_id,
        created_by,
        source_kind: "receipt".to_owned(),
        original_filename: format!("{}.pdf", key.replace('/', "-")),
        mime_type: "application/pdf".to_owned(),
        sha256: "a".repeat(64),
        object_key: key.to_owned(),
        metadata: serde_json::json!({}),
    };
    let first = register_document(&pool, request(household_a, member_a, "a/first"))
        .await
        .unwrap();
    let again = register_document(&pool, request(household_a, member_a, "a/again"))
        .await
        .unwrap();
    let other = register_document(&pool, request(household_b, member_b, "b/first"))
        .await
        .unwrap();
    assert!(!first.duplicate && again.duplicate && !other.duplicate);
    assert_eq!(
        (first.document_id, first.created_at),
        (again.document_id, again.created_at)
    );
    assert_ne!(first.document_id, other.document_id);

    let mut conn = pool.get().await.unwrap();
    assert!(
        load_document_header(&mut conn, member_a, first.document_id)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        load_document_header(&mut conn, member_b, first.document_id)
            .await
            .unwrap()
            .is_none()
    );
    drop(conn);
    let response = super::document_representation(&pool, member_a, again.document_id, true).await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let document: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(document["name"], "a-first.pdf");
    assert_eq!(document["duplicate"], true);
    postgres.terminate().await.unwrap();
}

#[test]
fn household_id_parsing_distinguishes_missing_or_malformed_ids_from_valid_ones() {
    use axum::http::StatusCode;
    use horse_graphql_api::node_id::{NodeKind, encode};

    assert_eq!(
        parse_household_id(None),
        Err((StatusCode::BAD_REQUEST, "invalid household id"))
    );
    assert_eq!(
        parse_household_id(Some("not-a-node-id")),
        Err((StatusCode::BAD_REQUEST, "invalid household id"))
    );
    assert_eq!(
        parse_household_id(Some(encode(NodeKind::Household, Uuid::nil()).as_str())),
        Err((StatusCode::BAD_REQUEST, "invalid household id"))
    );
    let household_id = Uuid::now_v7();
    assert_eq!(
        parse_household_id(Some(encode(NodeKind::Household, household_id).as_str())),
        Ok(household_id)
    );
}

#[test]
fn relay_uuid_decoding_rejects_nil_uuids_and_mismatched_kinds() {
    use super::decode_relay_uuid;
    use horse_graphql_api::node_id::{NodeKind, encode};

    assert_eq!(
        decode_relay_uuid(encode(NodeKind::Purchase, Uuid::nil()).as_str(), "Purchase"),
        None
    );
    let purchase_id = Uuid::now_v7();
    assert_eq!(
        decode_relay_uuid(encode(NodeKind::Purchase, purchase_id).as_str(), "Purchase"),
        Some(purchase_id)
    );
    assert_eq!(
        decode_relay_uuid(
            encode(NodeKind::PurchaseItem, purchase_id).as_str(),
            "Purchase"
        ),
        None
    );
}

#[tokio::test]
async fn valid_household_id_without_membership_is_rejected_as_not_found() {
    use axum::http::StatusCode;

    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let member_id = Uuid::now_v7();
    let outsider_id = Uuid::now_v7();
    let household_id = Uuid::now_v7();
    let mut conn = pool.get().await.unwrap();
    for (id, subject) in [
        (member_id, "membership-member"),
        (outsider_id, "membership-outsider"),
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
    insert_into(households::table)
        .values((
            households::id.eq(household_id),
            households::name.eq("Membership household"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(household_members::table)
        .values((
            household_members::household_id.eq(household_id),
            household_members::member_id.eq(member_id),
            household_members::role.eq("OWNER"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();

    assert!(
        require_household_member(&mut conn, household_id, member_id)
            .await
            .is_ok()
    );
    let unjoined = require_household_member(&mut conn, household_id, outsider_id)
        .await
        .unwrap_err();
    assert_eq!(unjoined.status(), StatusCode::NOT_FOUND);
    let missing = require_household_member(&mut conn, Uuid::now_v7(), member_id)
        .await
        .unwrap_err();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    drop(conn);
    postgres.terminate().await.unwrap();
}

#[tokio::test]
async fn editing_purchase_evidence_rationale_keeps_original_and_checks_membership_and_revision() {
    use axum::http::StatusCode;
    use diesel_async::SimpleAsyncConnection;
    use evidence_postgres::link_rationales::{Error, update};
    use serde_json::{Value, json};

    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            "INSERT INTO households (id, name)
             VALUES ('00000000-0000-0000-0000-000000000001', 'Test');
             INSERT INTO members (id, oidc_subject, display_name) VALUES
                ('00000000-0000-0000-0000-000000000010', 'writer', 'Writer'),
                ('00000000-0000-0000-0000-000000000011', 'outsider', 'Outsider');
             INSERT INTO household_members (household_id, member_id, role)
             VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER');
             INSERT INTO purchases
                 (id, household_id, occurred_at, merchant, status, allocation_rule_version, created_by, review_status)
             VALUES ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000001',
                     '2026-12-19T00:00:00Z', 'Shop', 'DRAFT', 0, '00000000-0000-0000-0000-000000000010', 'pending');
             INSERT INTO source_documents
                 (id, household_id, sha256, object_key, mime_type, source_kind, original_filename, created_by)
             VALUES ('00000000-0000-0000-0000-000000000030', '00000000-0000-0000-0000-000000000001',
                     repeat('a', 64), 'receipt/image', 'image/jpeg', 'receipt', 'receipt.jpg',
                     '00000000-0000-0000-0000-000000000010');
             INSERT INTO evidence_links
                 (id, household_id, source_document_id, entity_kind, entity_id, observation, created_by)
             VALUES ('00000000-0000-0000-0000-000000000040', '00000000-0000-0000-0000-000000000001',
                     '00000000-0000-0000-0000-000000000030', 'purchase', '00000000-0000-0000-0000-000000000020',
                     jsonb_build_object('rationale', 'Import reason', 'origin', 'mcp'),
                     '00000000-0000-0000-0000-000000000010');",
        )
        .await
        .unwrap();
    }
    let purchase_id = Uuid::from_u128(0x20);
    let link_id = Uuid::from_u128(0x40);
    let owner = Uuid::from_u128(0x10);
    let outsider = Uuid::from_u128(0x11);
    let read = async || {
        let response = super::purchase_evidence_representation(&pool, owner, purchase_id).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 8192)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        body["evidence"][0].clone()
    };
    assert_eq!(
        read().await["rationale"],
        json!({"text": "Import reason", "revision": 0})
    );
    assert!(matches!(
        update(
            &pool,
            purchase_id,
            link_id,
            outsider,
            0,
            "Wrong user".into()
        )
        .await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        update(
            &pool,
            Uuid::from_u128(0x21),
            link_id,
            owner,
            0,
            "Wrong purchase".into()
        )
        .await,
        Err(Error::NotFound)
    ));
    assert_eq!(
        update(
            &pool,
            purchase_id,
            link_id,
            owner,
            0,
            "Corrected\nreason".into()
        )
        .await
        .unwrap()
        .json(),
        json!({"text": "Corrected\nreason", "revision": 1}),
    );
    assert!(matches!(
        update(&pool, purchase_id, link_id, owner, 0, "Stale".into()).await,
        Err(Error::Conflict)
    ));
    update(&pool, purchase_id, link_id, owner, 1, String::new())
        .await
        .unwrap();
    let entry = read().await;
    assert_eq!(entry["rationale"], json!({"text": "", "revision": 2}));
    assert_eq!(entry["linkId"], link_id.to_string());
    assert_eq!(entry["observation"]["rationale"], "Import reason");
    assert_eq!(entry["documentId"], Uuid::from_u128(0x30).to_string());

    #[derive(diesel::QueryableByName)]
    struct Revision {
        #[diesel(sql_type = diesel::sql_types::Text)]
        text: String,
        #[diesel(sql_type = diesel::sql_types::Uuid)]
        edited_by_member_id: Uuid,
    }
    {
        let mut conn = pool.get().await.unwrap();
        let previous = diesel::sql_query(
            "SELECT text, edited_by_member_id FROM evidence_link_rationale_revisions
             WHERE link_id = $1 AND revision = 1",
        )
        .bind::<diesel::sql_types::Uuid, _>(link_id)
        .get_result::<Revision>(&mut *conn)
        .await
        .unwrap();
        assert_eq!(previous.text, "Corrected\nreason");
        assert_eq!(previous.edited_by_member_id, owner);
    }
    postgres.terminate().await.unwrap();
}
