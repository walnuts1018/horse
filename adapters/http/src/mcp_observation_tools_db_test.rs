use chrono::Utc;
use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{
    household_members, households, members, purchases, source_observation_actions,
};

use super::*;

#[tokio::test]
async fn mcp_observation_replay_state_changes_and_permissions() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    exercise(&pool).await;
    postgres.terminate().await.unwrap();
}

async fn exercise(pool: &PgPool) {
    let household = Uuid::now_v7();
    let member = Uuid::now_v7();
    let other_household = Uuid::now_v7();
    let outsider = Uuid::now_v7();
    let purchase = Uuid::now_v7();
    let subject = format!("observations-{member}");
    {
        let mut conn = pool.get().await.unwrap();
        for id in [household, other_household] {
            insert_into(households::table)
                .values((households::id.eq(id), households::name.eq("Test")))
                .execute(&mut conn)
                .await
                .unwrap();
        }
        insert_into(members::table)
            .values((
                members::id.eq(member),
                members::oidc_subject.eq(&subject),
                members::display_name.eq("Tester"),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(household),
                household_members::member_id.eq(member),
                household_members::role.eq("MEMBER"),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(members::table)
            .values((
                members::id.eq(outsider),
                members::oidc_subject.eq("observations-outsider"),
                members::display_name.eq("Outsider"),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(other_household),
                household_members::member_id.eq(outsider),
                household_members::role.eq("MEMBER"),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(purchases::table)
            .values((
                purchases::id.eq(purchase),
                purchases::household_id.eq(household),
                purchases::occurred_at.eq(Utc::now()),
                purchases::merchant.eq("Market"),
                purchases::status.eq("DRAFT"),
                purchases::review_status.eq("pending"),
                purchases::revision.eq(1_i64),
                purchases::created_by.eq(member),
                purchases::allocation_rule_version.eq(0_i64),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }

    let authorized = [HouseholdContext {
        household_id: household,
        name: "Test".into(),
        actor_id: member,
    }];
    let actor = VerifiedMcpActor(subject);
    let call = async |name: &str, args: Value| {
        execute(pool, &actor, &authorized, name, args.as_object().cloned())
            .await
            .map(|result| result.structured_content.unwrap())
    };
    let file = call(
        "register_evidence",
        json!({
            "household_id": household,
            "source_kind": "card",
            "evidence": {"kind": "text", "text": "カード明細の抜粋\nMarket 500円"},
        }),
    )
    .await
    .unwrap();
    let document = &file["document_id"];
    let web_input = || {
        serde_json::from_value(json!({
            "householdId": horse_graphql_api::node_id::encode(
                horse_graphql_api::node_id::NodeKind::Household,
                household,
            ).as_str(),
            "sourceKind": "card",
            "evidence": {"kind": "text", "text": "カード明細の抜粋\nMarket 500円"},
        }))
        .unwrap()
    };
    let web = register_inline(pool, member, &actor.0, web_input()).await;
    assert_eq!(web.status(), StatusCode::OK);
    let web_payload = axum::body::to_bytes(web.into_body(), 1024).await.unwrap();
    let web: Value = serde_json::from_slice(&web_payload).unwrap();
    assert_eq!(&web["id"], document);
    assert_eq!(web["duplicate"], true);

    let denied = register_inline(pool, outsider, "observations-outsider", web_input()).await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);

    let raw_purchase_id = horse_graphql_api::node_id::encode(
        horse_graphql_api::node_id::NodeKind::Purchase,
        purchase,
    );
    let attachment_input = || {
        serde_json::from_value(json!({
            "householdId": horse_graphql_api::node_id::encode(
                horse_graphql_api::node_id::NodeKind::Household,
                household,
            ).as_str(),
            "documentId": document,
            "rationale": "同じ購入の明細",
        }))
        .unwrap()
    };
    let attached = attach_web(
        pool,
        member,
        &actor.0,
        raw_purchase_id.as_str(),
        attachment_input(),
    )
    .await;
    assert_eq!(attached.status(), StatusCode::OK);
    let attached = axum::body::to_bytes(attached.into_body(), 1024)
        .await
        .unwrap();
    let attached: Value = serde_json::from_slice(&attached).unwrap();
    assert_eq!(attached["duplicate"], false);
    let replay = call(
        "attach_purchase_evidence",
        json!({"household_id": household, "purchase_id": purchase, "document_id": document}),
    )
    .await
    .unwrap();
    assert_eq!(replay["link_id"], attached["id"]);
    assert_eq!(replay["created"], false);

    let rows = json!({
        "household_id": household,
        "document_id": document,
        "source_kind": "card",
        "external_source": "card#1234",
        "agent_name": "Example app",
        "rows": [{"external_line_id": "line-1234", "transaction_kind": "purchase", "amount_yen": 500}],
    });
    let first = call("register_observations", rows.clone()).await.unwrap();
    let row = &first["observations"][0];
    let id = &row["observation_id"];
    assert_eq!(row["created"], true);
    assert_eq!(row["state"], "unmatched");
    let made_link = call(
        "link_observation",
        json!({
            "household_id": household, "observation_id": id, "purchase_id": purchase,
            "expected_version": row["version"], "agent_name": "Example app",
        }),
    )
    .await
    .unwrap();
    assert_eq!(made_link["state"], "linked");
    assert_eq!(made_link["linked_entity_id"], purchase.to_string());

    let principal = || Principal {
        household_id: household,
        member_id: member,
        subject: &actor.0,
    };
    let linked = storage::list_by_state(
        pool,
        principal(),
        storage::ObservationListState::Linked,
        None,
        40,
    )
    .await
    .unwrap();
    assert_eq!(linked["observations"][0]["observation_id"], *id);
    assert_eq!(linked["observations"][0]["version"], made_link["version"]);
    assert_eq!(
        linked["observations"][0]["linked_purchase_merchant"],
        "Market"
    );
    let denied = storage::list_by_state(
        pool,
        Principal {
            household_id: household,
            member_id: outsider,
            subject: "observations-outsider",
        },
        storage::ObservationListState::Linked,
        None,
        40,
    )
    .await;
    assert!(matches!(denied, Err(Error::NotFound)));

    let response = crate::purchase_evidence_representation(pool, member, purchase).await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let payload = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let payload: Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(
        payload["evidence"][0]["inline"],
        json!({"kind": "text", "text": "カード明細の抜粋\nMarket 500円"})
    );
    let hidden = crate::purchase_evidence_representation(pool, outsider, purchase).await;
    assert_eq!(hidden.status(), axum::http::StatusCode::NOT_FOUND);

    let replay = call("register_observations", rows.clone()).await.unwrap();
    let existing = &replay["observations"][0];
    assert_eq!(existing["created"], false);
    assert_eq!(existing["observation_id"], *id);
    assert_eq!(existing["state"], "linked");
    let mut conflicting = rows.clone();
    conflicting["rows"][0]["amount_yen"] = json!(750);
    assert!(call("register_observations", conflicting).await.is_err());
    let unmatched = call(
        "list_unmatched_observations",
        json!({"household_id": household}),
    )
    .await
    .unwrap();
    assert_eq!(unmatched["observations"], json!([]));

    let stale = call(
        "unlink_observation",
        json!({
            "household_id": household, "observation_id": id, "purchase_id": purchase,
            "expected_version": row["version"],
        }),
    )
    .await;
    assert!(stale.is_err());
    let unlinked = call(
        "unlink_observation",
        json!({
            "household_id": household, "observation_id": id, "purchase_id": purchase,
            "expected_version": made_link["version"],
        }),
    )
    .await
    .unwrap();
    assert_eq!(unlinked["state"], "unmatched");
    let ignore_preview = || {
        serde_json::from_value(json!({
            "action": "preview",
            "document_id": document,
            "source_reference": row["source_reference"]
        }))
        .unwrap()
    };
    let denied = crate::observation_review::ignore_web(
        pool,
        Principal {
            household_id: household,
            member_id: outsider,
            subject: "observations-outsider",
        },
        ignore_preview(),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let previewed =
        crate::observation_review::ignore_web(pool, principal(), ignore_preview()).await;
    assert_eq!(previewed.status(), StatusCode::OK);
    let body = axum::body::to_bytes(previewed.into_body(), 4096)
        .await
        .unwrap();
    let previewed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(previewed["observation_id"], *id);
    assert_eq!(previewed["version"], unlinked["version"]);
    let approve = |version: &Value, reason| {
        serde_json::from_value(json!({
            "action": "apply",
            "observation_id": id,
            "expected_version": version,
            "reason": reason,
        }))
        .unwrap()
    };
    let stale = crate::observation_review::ignore_web(
        pool,
        principal(),
        approve(&made_link["version"], "購入対象外"),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let missing_reason = crate::observation_review::ignore_web(
        pool,
        principal(),
        approve(&previewed["version"], ""),
    )
    .await;
    assert_eq!(missing_reason.status(), StatusCode::BAD_REQUEST);
    let ignored = crate::observation_review::ignore_web(
        pool,
        principal(),
        approve(&previewed["version"], "購入対象外"),
    )
    .await;
    assert_eq!(ignored.status(), StatusCode::OK);
    let ignored_rows = call(
        "list_unmatched_observations",
        json!({"household_id": household, "state": "ignored"}),
    )
    .await
    .unwrap();
    let ignored_row = &ignored_rows["observations"][0];
    assert_eq!(ignored_row["ignore_reason"], "購入対象外");
    let ignored_version = &ignored_row["version"];
    let mcp_link_ignored = call(
        "link_observation",
        json!({
            "household_id": household,
            "purchase_id": purchase,
            "observation_id": id,
            "expected_version": ignored_version,
        }),
    )
    .await;
    assert!(mcp_link_ignored.is_err());
    let web_sources = || {
        vec![json!({
            "documentId": document,
            "sourceReference": row["source_reference"],
        })]
    };
    let web_link_ignored =
        crate::confirm_purchase_sources(pool, purchase, member, &actor.0, web_sources()).await;
    assert_eq!(web_link_ignored.status(), StatusCode::CONFLICT);
    let records = cross_context_postgres::unmatched_observations_query::unmatched_observations(
        pool,
        cross_context_postgres::unmatched_observations_query::UnmatchedObservationsQuery {
            actor_id: member,
            household_id: household,
            from: None,
            to: None,
            source_kind: None,
            state: None,
            undated_only: false,
            after: None,
            before: None,
            first: Some(25),
            last: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(records.rows.len(), 1);
    assert_eq!(
        records.rows[0].source_reference,
        row["source_reference"].as_str().unwrap()
    );
    assert!(records.rows[0].ignored);
    let remaining = storage::list_by_state(
        pool,
        principal(),
        storage::ObservationListState::Linked,
        None,
        40,
    )
    .await
    .unwrap();
    assert_eq!(remaining["observations"], json!([]));
    assert_eq!(
        call(
            "list_unmatched_observations",
            json!({"household_id": household})
        )
        .await
        .unwrap()["observations"],
        json!([]),
    );
    assert!(call(
        "register_evidence",
        json!({"household_id": other_household, "evidence": {"kind": "file", "document_id": document}}),
    ).await.is_err());

    let web_restore_request = |version: &Value| {
        serde_json::from_value(json!({"observation_id": id, "expected_version": version})).unwrap()
    };
    let outsider_restore = crate::observation_review::restore_web(
        pool,
        Principal {
            household_id: other_household,
            member_id: outsider,
            subject: "observations-outsider",
        },
        web_restore_request(ignored_version),
    )
    .await;
    assert_eq!(outsider_restore.status(), StatusCode::NOT_FOUND);
    let stale_restore = crate::observation_review::restore_web(
        pool,
        principal(),
        web_restore_request(&unlinked["version"]),
    )
    .await;
    assert_eq!(stale_restore.status(), StatusCode::CONFLICT);
    let restored = crate::observation_review::restore_web(
        pool,
        principal(),
        web_restore_request(ignored_version),
    )
    .await;
    assert_eq!(restored.status(), StatusCode::OK);
    let restored: Value = serde_json::from_slice(
        &axum::body::to_bytes(restored.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(restored["state"], "unmatched");
    assert_eq!(restored["ignore_reason"], Value::Null);
    assert_ne!(&restored["version"], ignored_version);
    let excluded_again = call(
        "ignore_observation",
        json!({
            "household_id": household,
            "observation_id": id,
            "expected_version": restored["version"],
            "reason": "二度目の除外",
        }),
    )
    .await
    .unwrap();
    let mcp_restored = call(
        "restore_observation",
        json!({
            "household_id": household,
            "observation_id": id,
            "expected_version": excluded_again["version"],
        }),
    )
    .await
    .unwrap();
    assert_eq!(mcp_restored["state"], "unmatched");
    assert_eq!(
        call(
            "list_unmatched_observations",
            json!({"household_id": household, "state": "ignored"}),
        )
        .await
        .unwrap()["observations"],
        json!([]),
    );
    let web_link_restored =
        crate::confirm_purchase_sources(pool, purchase, member, &actor.0, web_sources()).await;
    assert_eq!(web_link_restored.status(), StatusCode::OK);

    let mut conn = pool.get().await.unwrap();
    let review = purchases::table
        .find(purchase)
        .select((purchases::status, purchases::review_status))
        .first::<(String, String)>(&mut conn)
        .await
        .unwrap();
    assert_eq!(review, ("DRAFT".to_owned(), "pending".to_owned()));
    let audit = source_observation_actions::table
        .filter(source_observation_actions::household_id.eq(household))
        .order_by(source_observation_actions::created_at.asc())
        .select((
            source_observation_actions::action,
            source_observation_actions::actor_id,
            source_observation_actions::reason,
        ))
        .load::<(String, Uuid, Option<String>)>(&mut conn)
        .await
        .unwrap();
    assert_eq!(
        audit,
        vec![
            ("link".into(), member, None),
            ("unlink".into(), member, None),
            ("ignore".into(), member, Some("購入対象外".into())),
            ("restore".into(), member, None),
            ("ignore".into(), member, Some("二度目の除外".into())),
            ("restore".into(), member, None),
        ]
    );
    diesel::update(purchases::table.find(purchase))
        .set(purchases::review_status.eq("deleted"))
        .execute(&mut conn)
        .await
        .unwrap();
    drop(conn);

    let linked = call(
        "list_unmatched_observations",
        json!({"household_id": household, "state": "linked"}),
    )
    .await
    .unwrap();
    let unlink_deleted = call(
        "unlink_observation",
        json!({
            "household_id": household,
            "observation_id": id,
            "purchase_id": purchase,
            "expected_version": linked["observations"][0]["version"],
        }),
    )
    .await
    .unwrap();
    assert_eq!(unlink_deleted["state"], "unmatched");
    let web_link_deleted =
        crate::confirm_purchase_sources(pool, purchase, member, &actor.0, web_sources()).await;
    assert_eq!(web_link_deleted.status(), StatusCode::CONFLICT);
    let mcp_link_deleted = call(
        "link_observation",
        json!({
            "household_id": household,
            "observation_id": id,
            "purchase_id": purchase,
            "expected_version": unlink_deleted["version"],
        }),
    )
    .await;
    assert!(mcp_link_deleted.is_err());
    {
        let mut conn = pool.get().await.unwrap();
        diesel::update(purchases::table.find(purchase))
            .set(purchases::review_status.eq("pending"))
            .execute(&mut conn)
            .await
            .unwrap();
    }

    let no_original = json!({
        "household_id": household,
        "source_kind": "bank",
        "external_source": "wallet-test",
        "rows": [
            {"external_line_id": "wallet-2", "transaction_kind": "PURCHASE_PAYMENT", "amount_yen": 500,
             "occurred_on": "2026-12-07", "source_period": {"start": "2026-12-01", "end": "2026-12-31"}},
            {"external_line_id": "wallet-1", "transaction_kind": "REFUND", "amount_yen": -90}
        ]
    });
    let created = call("register_observations", no_original.clone())
        .await
        .unwrap();
    let wallet = &created["observations"][0];
    assert_eq!(wallet["external_line_id"], "wallet-2");
    assert_eq!(wallet["evidence_reference_only"], true);
    assert_eq!(wallet["occurred_at"], Value::Null);
    assert_eq!(wallet["occurred_on"], "2026-12-07");
    assert_eq!(wallet["source_period"]["end"], "2026-12-31");
    assert_eq!(wallet["merchant"], "");
    assert_eq!(
        created["observations"][1]["document_id"],
        wallet["document_id"]
    );
    let mut reversed = no_original.clone();
    reversed["rows"].as_array_mut().unwrap().reverse();
    let replay = call("register_observations", reversed).await.unwrap();
    assert_eq!(replay["observations"][1]["created"], false);
    assert_eq!(
        replay["observations"][1]["observation_id"],
        wallet["observation_id"]
    );
    assert_eq!(
        replay["observations"][1]["document_id"],
        wallet["document_id"]
    );

    let mut foreign = no_original.clone();
    foreign["document_id"] = wallet["document_id"].clone();
    foreign["household_id"] = json!(other_household);
    let external_actor = VerifiedMcpActor("observations-outsider".into());
    let external_access = [HouseholdContext {
        household_id: other_household,
        name: "Test".into(),
        actor_id: outsider,
    }];
    assert!(
        execute(
            pool,
            &external_actor,
            &external_access,
            "register_observations",
            foreign.as_object().cloned()
        )
        .await
        .is_err()
    );

    let web_batch = |preview, text: &str| {
        serde_json::from_value(json!({
            "preview": preview,
            "sourceKind": "bank",
            "externalSource": "wallet-test",
            "input": {"kind": "delimited", "text": text}
        }))
        .unwrap()
    };
    let text = concat!(
        "明細ID\t種類\t日付\t金額\t対象期間の開始\t対象期間の終了\n",
        "wallet-2\t支払い\t2026/12/7\t500\t2026-12-01\t2026-12-31\n",
        "wallet-3\t返金\t2026-12-08\t-40\t\t\n",
    );
    let preview =
        crate::observation_import::register(pool, principal(), web_batch(true, text)).await;
    assert_eq!(preview.status(), StatusCode::OK);
    let response = axum::body::to_bytes(preview.into_body(), 4096)
        .await
        .unwrap();
    let response: Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(response["rows"][0]["occurredOn"], "2026-12-07");
    assert_eq!(response["rows"][0]["occurredAt"], Value::Null);
    let committed =
        crate::observation_import::register(pool, principal(), web_batch(false, text)).await;
    assert_eq!(committed.status(), StatusCode::OK);
    let response = axum::body::to_bytes(committed.into_body(), 4096)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&response).unwrap(),
        json!({"created": 1, "existing": 1})
    );
    let replay = call(
        "register_observations",
        json!({
            "household_id": household,
            "source_kind": "bank",
            "external_source": "wallet-test",
            "rows": [
                {"external_line_id": "wallet-3", "transaction_kind": "REFUND",
                 "occurred_on": "2026-12-08", "amount_yen": -40}
            ]
        }),
    )
    .await
    .unwrap();
    assert_eq!(replay["observations"][0]["created"], false);
    assert_eq!(replay["observations"][0]["evidence_reference_only"], true);
    let conflict = concat!(
        "明細ID,種類,金額\n",
        "wallet-0,返金,-20\n",
        "wallet-2,支払い,1000\n",
    );
    let rejected =
        crate::observation_import::register(pool, principal(), web_batch(false, conflict)).await;
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    let entries = call(
        "list_unmatched_observations",
        json!({"household_id": household, "limit": 20}),
    )
    .await
    .unwrap();
    assert!(
        entries["observations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| { entry["external_line_id"] != "wallet-0" })
    );

    let boundaries = call(
        "register_observations",
        json!({
            "household_id": household,
            "source_kind": "bank",
            "external_source": "wallet-test",
            "rows": [
                {"external_line_id": "dec-start", "transaction_kind": "PURCHASE_PAYMENT",
                 "occurred_at": "2026-11-30T15:00:00Z", "amount_yen": 0},
                {"external_line_id": "jan-start", "transaction_kind": "PURCHASE_PAYMENT",
                 "occurred_at": "2026-12-31T15:00:00Z", "amount_yen": 1},
                {"external_line_id": "unknown", "transaction_kind": "PURCHASE_PAYMENT"}
            ]
        }),
    )
    .await
    .unwrap();
    let source_key =
        |observation: &Value| evidence_application::observation_node_batch_query::ObservationKey {
            document_id: observation["document_id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
            source_reference: observation["source_reference"].as_str().unwrap().to_owned(),
        };
    let dated_only = async |from, to, undated_only| {
        cross_context_postgres::unmatched_observations_query::unmatched_observations(
            pool,
            cross_context_postgres::unmatched_observations_query::UnmatchedObservationsQuery {
                actor_id: member,
                household_id: household,
                from,
                to,
                source_kind: Some("bank"),
                state: Some("UNMATCHED"),
                undated_only,
                after: None,
                before: None,
                first: Some(25),
                last: None,
            },
        )
        .await
        .unwrap()
    };
    let december = dated_only(Some("2026-12"), Some("2026-12"), false).await;
    assert_eq!(december.total_count, 3);
    let start = source_key(&boundaries["observations"][0]);
    let zero = december
        .rows
        .iter()
        .find(|row| row.source_reference == start.source_reference)
        .unwrap();
    assert_eq!(zero.amount_yen, Some(0));
    assert!(zero.occurred_at.is_some() && zero.occurred_on.is_none());
    let date = source_key(wallet);
    let date_only = december
        .rows
        .iter()
        .find(|row| row.source_reference == date.source_reference)
        .unwrap();
    assert_eq!(date_only.occurred_on.unwrap().to_string(), "2026-12-07");
    assert!(date_only.occurred_at.is_none());
    let january = dated_only(Some("2027-01"), Some("2027-01"), false).await;
    assert_eq!(january.total_count, 1);
    assert_eq!(
        january.rows[0].source_reference,
        source_key(&boundaries["observations"][1]).source_reference
    );
    let unknown = source_key(&boundaries["observations"][2]);
    let undated = dated_only(None, None, true).await;
    assert_eq!(undated.total_count, 2);
    let absent = undated
        .rows
        .iter()
        .find(|row| row.source_reference == unknown.source_reference)
        .unwrap();
    assert!(absent.occurred_on.is_none() && absent.amount_yen.is_none());

    use evidence_application::observation_node_batch_query::{
        ObservationNodeBatchInput, ObservationNodeBatchQuery as _,
    };
    let requested = [date, start, unknown].into_iter().collect();
    let nodes =
        evidence_postgres::observation_node_batch_query::PostgresObservationNodeBatchQuery::new(
            pool.clone(),
        )
        .query(ObservationNodeBatchInput {
            household_ids: vec![household],
            requested,
        })
        .await
        .unwrap();
    assert_eq!(nodes.len(), 3);
    for expected in [date_only, zero, absent] {
        let actual = nodes
            .iter()
            .find(|node| node.source_reference == expected.source_reference)
            .unwrap();
        assert_eq!(
            (actual.occurred_at, actual.occurred_on, actual.amount_yen),
            (
                expected.occurred_at,
                expected.occurred_on,
                expected.amount_yen
            )
        );
    }

    let mut conn = pool.get().await.unwrap();
    diesel::update(household_members::table)
        .filter(household_members::household_id.eq(household))
        .filter(household_members::member_id.eq(member))
        .set(household_members::left_at.eq(Utc::now()))
        .execute(&mut conn)
        .await
        .unwrap();
    drop(conn);
    assert!(call("register_observations", rows).await.is_err());
    assert!(call("register_observations", no_original).await.is_err());
    let revoked = crate::purchase_evidence_representation(pool, member, purchase).await;
    assert_eq!(revoked.status(), axum::http::StatusCode::NOT_FOUND);
}
