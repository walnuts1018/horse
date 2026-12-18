use super::*;
use axum::body::{Body, to_bytes};
use diesel::{ExpressionMethods, insert_into, update};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{household_members, households, members};
use serde_json::Value;
use tower::ServiceExt;

const CONTEXT_TOOL: &str = "get_household_context";

#[tokio::test]
async fn mcp_enforces_oauth_and_existing_active_household_membership() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    for (subject, name) in [
        ("first-subject", "First household"),
        ("second-subject", "Second household"),
    ] {
        let (member_id, household_id) = (Uuid::now_v7(), Uuid::now_v7());
        insert_into(members::table)
            .values((
                members::id.eq(member_id),
                members::oidc_subject.eq(format!("zitadel-{subject}")),
                members::display_name.eq(subject),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(households::table)
            .values((households::id.eq(household_id), households::name.eq(name)))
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
        diesel::sql_query(
            "INSERT INTO mcp_oauth_subject_links (issuer, subject, member_id) VALUES ($1, $2, $3)",
        )
        .bind::<diesel::sql_types::Text, _>("https://id.example/realms/households")
        .bind::<diesel::sql_types::Text, _>(subject)
        .bind::<diesel::sql_types::Uuid, _>(member_id)
        .execute(&mut conn)
        .await
        .unwrap();
        diesel::sql_query(
            "INSERT INTO mcp_oauth_grants (id, household_id, issuer, subject, client_id, owner_member_id, can_read, can_write_pending, can_write_document) VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, true, false, false)",
        )
        .bind::<diesel::sql_types::Uuid, _>(household_id)
        .bind::<diesel::sql_types::Text, _>("https://id.example/realms/households")
        .bind::<diesel::sql_types::Text, _>(subject)
        .bind::<diesel::sql_types::Text, _>("test-mcp")
        .bind::<diesel::sql_types::Uuid, _>(member_id)
        .execute(&mut conn)
        .await
        .unwrap();
    }

    // 公開テスト鍵とサンプルトークンのみを使い、署名の検証はモックしない。
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/mcp_oauth_tokens.json")).unwrap();
    let oauth = McpOAuth::new(
        "https://horse.example",
        "https://id.example/realms/households",
        "https://id.example/realms/households/certs",
        "horse-api.horse.svc.cluster.local",
    )
    .unwrap();
    oauth::with_test_keys(
        &oauth,
        serde_json::from_value(fixtures["jwks"].clone()).unwrap(),
    )
    .await;
    let graphql = async_graphql::Schema::build(
        horse_graphql_api::QueryRoot,
        horse_graphql_api::MutationRoot,
        horse_graphql_api::subscriptions::SubscriptionRoot,
    )
    .finish();
    assert!(!pending_write_enabled(None));
    assert!(!pending_write_enabled(Some("1")));
    assert_eq!(
        pending_write_enabled(Some("true")),
        cfg!(feature = "mcp-pending-write")
    );
    let gateway_config = gateway::McpGatewayConfig::new(
        "https://id.example/realms/households",
        "https://horse.example",
        Some("horse-mcp.horse.svc.cluster.local"),
    )
    .unwrap();
    let gateway_app = gateway::router(pool.clone(), gateway_config, graphql.clone());
    let web_app = crate::router(pool.clone(), crate::Config::default(), graphql.clone());
    for route in ["/mcp", "/.well-known/oauth-protected-resource/mcp"] {
        let request = Request::builder().uri(route).body(Body::empty()).unwrap();
        assert_eq!(
            web_app.clone().oneshot(request).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        gateway_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/oauth-protected-resource/mcp")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND,
    );
    let gateway_call = |subject: &str, client: &str, scopes: Option<&str>, message: Value| {
        let mut request = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::HOST, "horse-mcp.horse.svc.cluster.local:8081")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-06-18")
            .header("x-horse-mcp-issuer", "https://id.example/realms/households")
            .header("x-horse-mcp-subject", subject)
            .header("x-horse-mcp-client", client);
        if let Some(scopes) = scopes {
            request = request.header("x-horse-mcp-scope", scopes);
        }
        gateway_app
            .clone()
            .oneshot(request.body(Body::from(message.to_string())).unwrap())
    };
    let list = || json!({"jsonrpc":"2.0","method":"tools/list","id":1,"params":{}});
    let call = |name: &str| json!({"jsonrpc":"2.0","method":"tools/call","id":2,"params":{"name":name,"arguments":{}}});
    assert_eq!(
        gateway_call("first-subject", "test-mcp", None, list())
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN,
    );
    let initialized = gateway_call(
        "unlinked-subject",
        "test-mcp",
        Some("horse:read"),
        json!({"jsonrpc":"2.0","method":"initialize","id":0,"params":{
            "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}
        }}),
    ).await.unwrap();
    assert_eq!(initialized.status(), StatusCode::OK);
    assert!(read_response(initialized).await["result"]["serverInfo"].is_object());
    let response = gateway_call("unlinked-subject", "test-mcp", Some("horse:read"), list())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = read_response(response).await;
    let tools = response["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], PAIR_TOOL);
    let blocked = gateway_call(
        "unlinked-subject",
        "test-mcp",
        Some("horse:read"),
        call(CONTEXT_TOOL),
    )
    .await
    .unwrap();
    assert!(read_response(blocked).await["error"].is_object());
    let link = gateway_call(
        "unlinked-subject",
        "test-mcp",
        Some("horse:read"),
        call(PAIR_TOOL),
    )
    .await
    .unwrap();
    assert_eq!(
        read_response(link).await["result"]["structuredContent"]["status"],
        "connection_code_required"
    );
    let linked = gateway_call(
        "first-subject",
        "new-client",
        Some("horse:read"),
        call(PAIR_TOOL),
    )
    .await
    .unwrap();
    assert_eq!(
        read_response(linked).await["result"]["structuredContent"]["status"],
        "household_access_required"
    );
    let listed = read_response(
        gateway_call(
            "first-subject",
            "test-mcp",
            Some("horse:read horse:write_pending"),
            list(),
        )
        .await
        .unwrap(),
    )
    .await;
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), read_tools::READ_TOOLS.len());
    assert!(
        !tools
            .iter()
            .any(|tool| tool["name"] == "create_purchase_draft")
    );

    let app = router_with_pending_write(pool.clone(), Some(oauth.clone()), graphql.clone(), false);
    #[cfg(feature = "mcp-pending-write")]
    let write_app = router_with_pending_write(pool.clone(), Some(oauth), graphql, true);

    let metadata = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/oauth-protected-resource/mcp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(metadata.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let metadata = read_response(metadata).await;
    assert_eq!(metadata["resource"], "https://horse.example/mcp");
    assert_eq!(
        metadata["authorization_servers"],
        json!(["https://id.example/realms/households"])
    );
    assert_eq!(metadata["scopes_supported"], json!([READ_SCOPE]));

    let call_host = |method: &str,
                     params: Value,
                     bearer: Option<&str>,
                     protocol_version: Option<&str>,
                     host: &str| {
        let mut request = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        if let Some(protocol_version) = protocol_version {
            request = request.header("mcp-protocol-version", protocol_version);
        }
        let mut message = json!({"jsonrpc":"2.0","method":method,"params":params});
        if method != "notifications/initialized" {
            message["id"] = json!(1);
        }
        if let Some(bearer) = bearer {
            request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        app.clone()
            .oneshot(request.body(Body::from(message.to_string())).unwrap())
    };
    let call = |method, params, bearer, protocol_version| {
        call_host(method, params, bearer, protocol_version, "horse.example")
    };
    for (host, status) in [
        ("horse-api.horse.svc.cluster.local:8080", StatusCode::OK),
        ("unexpected.example", StatusCode::FORBIDDEN),
    ] {
        let response = call_host(
            "tools/list",
            json!({}),
            fixtures["valid"].as_str(),
            Some("2025-06-18"),
            host,
        )
        .await
        .unwrap();
        assert_eq!(response.status(), status, "{host}");
    }
    let call_context = |token, arguments| {
        call(
            "tools/call",
            json!({"name": CONTEXT_TOOL, "arguments":arguments}),
            token,
            Some("2025-06-18"),
        )
    };
    let absent = call_context(None, json!({})).await.unwrap();
    assert_eq!(absent.status(), StatusCode::UNAUTHORIZED);
    let challenge = absent.headers()[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert!(challenge.contains(
        r#"resource_metadata="https://horse.example/.well-known/oauth-protected-resource/mcp""#
    ));
    assert!(challenge.contains(r#"scope="horse:read""#));

    let malformed = call_context(Some("horse_agent_not_oauth"), json!({}))
        .await
        .unwrap();
    assert_eq!(malformed.status(), StatusCode::UNAUTHORIZED);

    for token in [
        "id_token",
        "wrong_issuer",
        "wrong_algorithm",
        "bound_token",
        "wrong_audience",
        "extra_audience",
        "expired",
        "invalid_signature",
        "missing_client",
        "client_mismatch",
        "client_empty",
    ] {
        let response = call_context(fixtures[token].as_str(), json!({}))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{token}");
    }
    for token in ["no_read", "no_member", "different_client"] {
        let response = call_context(fixtures[token].as_str(), json!({}))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{token}");
    }
    for protocol_version in ["2025-06-18", "2025-11-25"] {
        let response = call(
            "initialize",
            json!({
                "protocolVersion": protocol_version,
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"},
            }),
            fixtures["valid"].as_str(),
            None,
        )
        .await
        .unwrap();
        assert!(!response.headers().contains_key("mcp-session-id"));
        let result = read_response(response).await;
        assert_eq!(result["result"]["serverInfo"]["name"], "horse");
        assert_eq!(result["result"]["protocolVersion"], protocol_version);

        let response = call(
            "notifications/initialized",
            json!({}),
            fixtures["valid"].as_str(),
            Some(protocol_version),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert!(
            to_bytes(response.into_body(), 1024)
                .await
                .unwrap()
                .is_empty()
        );

        let result = read_response(
            call(
                "tools/list",
                json!({}),
                fixtures["valid"].as_str(),
                Some(protocol_version),
            )
            .await
            .unwrap(),
        )
        .await;
        assert_eq!(
            result["result"]["tools"][0]["_meta"]["securitySchemes"],
            json!([{"type":"oauth2","scopes":[READ_SCOPE]}])
        );
        assert_eq!(
            result["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tool| tool["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "get_household_context",
                "search_purchases",
                "get_purchase",
                "list_unmatched_observations",
                "get_settlement",
                "search_items",
                "find_duplicate_candidates",
                "list_pending_reviews",
            ]
        );

        for (token, name) in [
            ("valid", "First household"),
            ("client_id_only", "First household"),
            ("client_both", "First household"),
            ("both_scopes", "First household"),
            ("valid_second", "Second household"),
        ] {
            let result = read_response(
                call(
                    "tools/call",
                    json!({"name": CONTEXT_TOOL, "arguments": {}}),
                    fixtures[token].as_str(),
                    Some(protocol_version),
                )
                .await
                .unwrap(),
            )
            .await;
            let result = result["result"]["structuredContent"]["households"]
                .as_array()
                .unwrap();
            assert_eq!(result.len(), 1);
            assert_eq!(result[0]["name"], name);
        }
    }
    #[cfg(feature = "mcp-pending-write")]
    {
        use diesel::QueryDsl;

        let scoped = fixtures["both_scopes"].as_str().unwrap();
        let read_only = fixtures["valid"].as_str().unwrap();
        let household_id = households::table
            .filter(households::name.eq("First household"))
            .select(households::id)
            .first::<Uuid>(&mut conn)
            .await
            .unwrap();
        let other_household_id = households::table
            .filter(households::name.eq("Second household"))
            .select(households::id)
            .first::<Uuid>(&mut conn)
            .await
            .unwrap();
        let call_gate = |app: Router, method, params: Value, token: &str| {
            let request = Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::HOST, "horse.example")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .header("mcp-protocol-version", "2025-06-18")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(
                    json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string(),
                ))
                .unwrap();
            async move { read_response(app.oneshot(request).await.unwrap()).await }
        };
        let purchase_args = |household_id| {
            json!({
                "name":"create_purchase_draft",
                "arguments":{
                    "household_id":household_id,
                    "occurred_on":"2026-12-18",
                    "merchant":"Fixture shop",
                    "items":[{"name":"Item","amount_yen":100}],
                    "document_id":Uuid::now_v7(),
                    "source_reference":"row 1",
                    "rationale":"Matching amount",
                    "confidence":"high",
                    "idempotency_key":"test-draft"
                }
            })
        };

        let has_write = |listed: Value| {
            listed["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == "create_purchase_draft")
        };
        assert!(!has_write(
            call_gate(write_app.clone(), "tools/list", json!({}), scoped).await
        ));
        let no_grant = call_gate(
            write_app.clone(),
            "tools/call",
            purchase_args(household_id),
            scoped,
        )
        .await;
        assert_eq!(no_grant["error"]["code"], -32602);
        assert!(
            no_grant["error"]["message"]
                .as_str()
                .unwrap()
                .contains("cannot create")
        );

        diesel::sql_query(
            "UPDATE mcp_oauth_grants SET can_write_pending = true WHERE household_id = $1",
        )
        .bind::<diesel::sql_types::Uuid, _>(household_id)
        .execute(&mut conn)
        .await
        .unwrap();

        assert!(!has_write(
            call_gate(app.clone(), "tools/list", json!({}), scoped).await
        ));
        let disabled = call_gate(
            app.clone(),
            "tools/call",
            purchase_args(household_id),
            scoped,
        )
        .await;
        assert_eq!(disabled["error"]["message"], "Unknown tool");

        assert!(!has_write(
            call_gate(write_app.clone(), "tools/list", json!({}), read_only).await
        ));
        let no_scope = call_gate(
            write_app.clone(),
            "tools/call",
            purchase_args(household_id),
            read_only,
        )
        .await;
        assert_eq!(no_scope["error"]["code"], -32602);
        assert!(
            no_scope["error"]["message"]
                .as_str()
                .unwrap()
                .contains("cannot create")
        );

        assert!(has_write(
            call_gate(write_app.clone(), "tools/list", json!({}), scoped).await
        ));
        let other_household = call_gate(
            write_app,
            "tools/call",
            purchase_args(other_household_id),
            scoped,
        )
        .await;
        assert_eq!(other_household["error"]["code"], -32602);
        assert!(
            other_household["error"]["message"]
                .as_str()
                .unwrap()
                .contains("cannot create")
        );
    }

    let unavailable = read_response(
        call(
            "tools/call",
            json!({"name": "search_purchases", "arguments": {"household_id": Uuid::now_v7()}}),
            fixtures["valid"].as_str(),
            Some("2025-06-18"),
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(unavailable["error"]["code"], -32602);
    assert!(
        unavailable["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not available")
    );
    let result = read_response(
        call_context(
            fixtures["valid"].as_str(),
            json!({"household_id":Uuid::now_v7()}),
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(result["error"]["code"], -32602);

    diesel::sql_query("UPDATE mcp_oauth_grants SET revoked_at = now() WHERE subject = $1")
        .bind::<diesel::sql_types::Text, _>("first-subject")
        .execute(&mut conn)
        .await
        .unwrap();
    let revoked = call_context(fixtures["valid"].as_str(), json!({}))
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::FORBIDDEN);
    diesel::sql_query("UPDATE mcp_oauth_grants SET revoked_at = NULL WHERE subject = $1")
        .bind::<diesel::sql_types::Text, _>("first-subject")
        .execute(&mut conn)
        .await
        .unwrap();

    update(household_members::table)
        .set(household_members::left_at.eq(diesel::dsl::now))
        .execute(&mut conn)
        .await
        .unwrap();
    let former_member = call_context(fixtures["valid"].as_str(), json!({}))
        .await
        .unwrap();
    assert_eq!(former_member.status(), StatusCode::FORBIDDEN);

    drop(app);
    drop(conn);
    postgres.terminate().await.unwrap();
}

async fn read_response(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_slice(&to_bytes(response.into_body(), 64 * 1024).await.unwrap()).unwrap()
}
