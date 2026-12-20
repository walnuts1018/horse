use diesel::{
    QueryableByName, sql_query,
    sql_types::{Array, Jsonb, Text, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};

use super::*;

#[derive(Debug, PartialEq, Eq, QueryableByName)]
struct Original {
    #[diesel(sql_type = Text)]
    sha256: String,
    #[diesel(sql_type = Text)]
    object_key: String,
    #[diesel(sql_type = Jsonb)]
    metadata: Value,
}

#[derive(QueryableByName)]
struct Editor {
    #[diesel(sql_type = SqlUuid)]
    edited_by_member_id: Uuid,
}

#[tokio::test]
async fn memo_edits_keep_originals_and_reject_all_changes_on_conflict() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES ('00000000-0000-0000-0000-000000000001', 'Test');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
             ('00000000-0000-0000-0000-000000000010', 'writer', 'Writer'),
             ('00000000-0000-0000-0000-000000000011', 'reader', 'Other member');
         INSERT INTO household_members (household_id, member_id, role) VALUES
             ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER'),
             ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000011', 'MEMBER');",
    ).await.unwrap();
    let household_id = Uuid::from_u128(1);
    let writer = VerifiedMcpActor("writer".to_owned());
    let writer_household = [HouseholdContext {
        household_id,
        name: "Household".to_owned(),
        actor_id: Uuid::from_u128(0x10),
    }];
    let reader = VerifiedMcpActor("reader".to_owned());
    let reader_household = [HouseholdContext {
        actor_id: Uuid::from_u128(0x11),
        ..writer_household[0].clone()
    }];
    let register = async |evidence: Value| {
        super::super::observation_tools::execute(
            &pool,
            &writer,
            &writer_household,
            "register_evidence",
            json!({"household_id":household_id,"evidence":evidence})
                .as_object()
                .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let text = json!({"kind":"text", "text":"保存した原本"});
    let id = register(text.clone()).await["document_id"].clone();
    let other = register(json!({"kind":"personal_statement", "text":"登録者本人の申告"})).await["document_id"].clone();
    let external =
        register(json!({"kind":"url", "url":"https://example.test/evidence"})).await["document_id"]
            .clone();
    let id_uuid = Uuid::parse_str(id.as_str().unwrap()).unwrap();
    let original =
        sql_query("SELECT sha256, object_key, metadata FROM source_documents WHERE id = $1")
            .bind::<SqlUuid, _>(id_uuid)
            .get_result::<Original>(&mut conn)
            .await
            .unwrap();

    let list = async |document_ids: Value| {
        execute(
            &pool,
            &writer,
            &writer_household,
            GET,
            json!({"household_id":household_id,"document_ids":document_ids})
                .as_object()
                .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let save = |updates: Value| {
        let args = json!({"household_id":household_id,"updates":updates})
            .as_object()
            .cloned();
        execute(&pool, &writer, &writer_household, UPDATE, args)
    };
    let list_note = |document_id: &Value, revision, text| json!({"document_id":document_id,"expected_revision":revision,"text":text});

    let initial = list(json!([id])).await;
    assert_eq!(initial["memos"][0]["memo"]["text"], "保存した原本");
    assert_eq!(initial["memos"][0]["memo"]["revision"], 1);
    assert_eq!(initial["memos"][0]["memo"]["maxLength"], 16000);
    assert_eq!(list(json!([external])).await["memos"], json!([]));
    let revised = save(json!([list_note(&other, 1, "訂正した申告")]))
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(revised["memos"][0]["memo"]["revision"], 2);
    assert_eq!(revised["memos"][0]["memo"]["maxLength"], 4000);

    let conflict = save(json!([
        list_note(&id, 1, "失敗時に残さない文面"),
        list_note(&other, 1, "古い版")
    ]))
    .await
    .unwrap_err();
    assert_eq!(conflict.data.unwrap()["code"], "REVISION_CONFLICT");
    assert_eq!(list(json!([id])).await, initial);
    let forbidden = execute(
        &pool,
        &reader,
        &reader_household,
        UPDATE,
        json!({"household_id":household_id,"updates":[list_note(&other,2,"別の利用者から上書き")]})
            .as_object()
            .cloned(),
    )
    .await
    .unwrap_err();
    assert_eq!(forbidden.data.unwrap()["code"], "EVIDENCE_MEMO_UNAVAILABLE");
    let unsupported = save(json!([list_note(&external, 1, "URLを書き換えない")]))
        .await
        .unwrap_err();
    assert_eq!(
        unsupported.data.unwrap()["code"],
        "EVIDENCE_MEMO_UNAVAILABLE"
    );
    let duplicate = save(json!([
        list_note(&id, 1, "1件目"),
        list_note(&id, 1, "同じID")
    ]))
    .await
    .unwrap_err();
    assert_eq!(duplicate.data.unwrap()["code"], "INVALID_INPUT");

    let editable = crate::bulk_document_memos::list_web(
        &pool,
        household_id,
        reader_household[0].actor_id,
        serde_json::from_value(json!({})).unwrap(),
    )
    .await;
    assert_eq!(editable.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(editable.into_body(), 8192)
        .await
        .unwrap();
    let editable: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(editable["memos"].as_array().unwrap().len(), 1);
    assert_eq!(editable["memos"][0]["documentId"], id);

    let web_actor = Actor {
        member_id: writer_household[0].actor_id,
        subject: "writer",
    };
    let updates = |other_revision| {
        serde_json::from_value(json!([
            {"documentId": id, "expectedRevision": 1, "text": "現在のメモ"},
            {"documentId": other, "expectedRevision": other_revision, "text": "更新後の申告"},
        ]))
        .unwrap()
    };
    let stale =
        crate::bulk_document_memos::apply_web(&pool, household_id, web_actor, updates(1)).await;
    assert_eq!(stale.status(), axum::http::StatusCode::CONFLICT);
    assert_eq!(list(json!([id])).await, initial);
    let updated =
        crate::bulk_document_memos::apply_web(&pool, household_id, web_actor, updates(2)).await;
    assert_eq!(updated.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(updated.into_body(), 8192)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"saved": 2})
    );
    assert_eq!(
        list(json!([id])).await["memos"][0]["memo"]["text"],
        "現在のメモ"
    );
    let noop = save(json!([list_note(&id, 2, "現在のメモ")]))
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(noop["memos"][0]["memo"]["revision"], 2);
    let replay = register(text).await;
    assert_eq!(replay["document_id"], id);
    assert_eq!(replay["created"], false);
    let stored =
        sql_query("SELECT sha256, object_key, metadata FROM source_documents WHERE id = $1")
            .bind::<SqlUuid, _>(id_uuid)
            .get_result::<Original>(&mut conn)
            .await
            .unwrap();
    assert_eq!(stored, original);
    let editor = sql_query("SELECT edited_by_member_id FROM source_document_memo_revisions WHERE document_id = $1 AND revision = 2")
        .bind::<SqlUuid, _>(id_uuid).get_result::<Editor>(&mut conn).await.unwrap();
    assert_eq!(editor.edited_by_member_id, writer_household[0].actor_id);

    let updated_memo = list(json!([id])).await;
    conn.batch_execute(
        "INSERT INTO households (id, name)
         VALUES ('00000000-0000-0000-0000-000000000002', 'Different household');
         INSERT INTO household_members (household_id, member_id, role)
         VALUES ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000010', 'OWNER');
         INSERT INTO purchases
             (id, household_id, occurred_at, merchant, status, allocation_rule_version, created_by, review_status)
         VALUES
             ('00000000-0000-0000-0000-000000000030', '00000000-0000-0000-0000-000000000001',
              '2026-12-19T00:00:00Z', 'Linked memo', 'DRAFT', 0, '00000000-0000-0000-0000-000000000010', 'pending'),
             ('00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000001',
              '2026-12-19T00:00:00Z', 'No memo', 'DRAFT', 0, '00000000-0000-0000-0000-000000000010', 'pending'),
             ('00000000-0000-0000-0000-000000000032', '00000000-0000-0000-0000-000000000002',
              '2026-12-19T00:00:00Z', 'Outside selected household', 'DRAFT', 0, '00000000-0000-0000-0000-000000000010', 'pending');
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen)
         VALUES ('00000000-0000-0000-0000-000000000033', '00000000-0000-0000-0000-000000000001',
                 '00000000-0000-0000-0000-000000000030', 'Item with same memo', 500);",
    ).await.unwrap();
    sql_query(
        "INSERT INTO evidence_links (id, household_id, source_document_id, entity_kind, entity_id, item_id, created_by)
         VALUES (gen_random_uuid(), $1, $2, 'purchase', $3, NULL, $4),
                (gen_random_uuid(), $1, $2, 'purchase', $3, $5, $4)",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(id_uuid)
    .bind::<SqlUuid, _>(Uuid::from_u128(0x30))
    .bind::<SqlUuid, _>(Uuid::from_u128(0x10))
    .bind::<SqlUuid, _>(Uuid::from_u128(0x33))
    .execute(&mut conn)
    .await
    .unwrap();
    let purchase_id = |id| node_id::encode(NodeKind::Purchase, Uuid::from_u128(id)).0;
    let lookup_args = |purchase_ids: Value| {
        json!({"household_id":household_id,"purchase_ids":purchase_ids})
            .as_object()
            .cloned()
    };
    let by_purchase = execute(
        &pool,
        &writer,
        &writer_household,
        GET,
        lookup_args(json!([
            purchase_id(0x30),
            Uuid::from_u128(0x31),
            purchase_id(0x32)
        ])),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    assert_eq!(by_purchase["memos"], updated_memo["memos"]);
    assert_eq!(
        by_purchase["purchases"],
        json!([
            {"purchase_id":purchase_id(0x30),"document_ids":[id]},
            {"purchase_id":purchase_id(0x31),"document_ids":[]}
        ])
    );
    let duplicate = execute(
        &pool,
        &writer,
        &writer_household,
        GET,
        lookup_args(json!([purchase_id(0x30), Uuid::from_u128(0x30)])),
    )
    .await
    .unwrap_err();
    assert_eq!(duplicate.data.unwrap()["code"], "INVALID_INPUT");

    let mut extra_documents = Vec::new();
    for seq in 0..MAX_MEMOS {
        let source = register(json!({"kind":"text","text": format!("Extra memo {seq}")})).await;
        extra_documents.push(Uuid::parse_str(source["document_id"].as_str().unwrap()).unwrap());
    }
    sql_query(
        "INSERT INTO evidence_links (id, household_id, source_document_id, entity_kind, entity_id, created_by)
         SELECT gen_random_uuid(), $1, doc, 'purchase', $2, $3
         FROM unnest($4::uuid[]) AS doc",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(Uuid::from_u128(0x30))
    .bind::<SqlUuid, _>(Uuid::from_u128(0x10))
    .bind::<Array<SqlUuid>, _>(&extra_documents)
    .execute(&mut conn)
    .await
    .unwrap();
    let first = execute(
        &pool,
        &writer,
        &writer_household,
        GET,
        lookup_args(json!([
            purchase_id(0x30),
            purchase_id(0x31),
            purchase_id(0x32)
        ])),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    let next = execute(
        &pool,
        &writer,
        &writer_household,
        GET,
        json!({
            "household_id": household_id,
            "purchase_ids": [purchase_id(0x30), purchase_id(0x31), purchase_id(0x32)],
            "cursor": first["next_cursor"]
        })
        .as_object()
        .cloned(),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    assert_eq!(first["memos"].as_array().unwrap().len(), MAX_MEMOS);
    assert_eq!(next["memos"].as_array().unwrap().len(), 1);
    assert_eq!(
        next["purchases"][1],
        json!({"purchase_id":purchase_id(0x31),"document_ids":[]})
    );
    assert_eq!(next["purchases"].as_array().unwrap().len(), 2);
    assert!(next["next_cursor"].is_null());
    let combined = [&first, &next]
        .into_iter()
        .flat_map(|page| page["purchases"][0]["document_ids"].as_array().unwrap())
        .map(|id| Uuid::parse_str(id.as_str().unwrap()).unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    extra_documents.push(id_uuid);
    assert_eq!(combined, extra_documents.into_iter().collect());
}
