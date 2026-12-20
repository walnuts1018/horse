use std::{
    io::{Error, ErrorKind},
    sync::Arc,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use horse_object_storage::ObjectStore;
use horse_postgres_common::PgPool;
use household_postgres::household_query::list_households_for_oidc_subject;
use url::{Host, Url};

use super::jwt_assertion::{AssertionError, JwtAssertionVerifier, parse_https};
const MAX_ASSERTION_BYTES: usize = 8192;

#[derive(Clone)]
pub struct McpGatewayConfig {
    origin: Url,
    backend_host: String,
    header_name: HeaderName,
    assertion: JwtAssertionVerifier,
}

impl McpGatewayConfig {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        origin: &str,
        backend_host: Option<&str>,
        header_name: &str,
        issuer: &str,
        audience: &str,
        jwks_url: &str,
        user_id_claim: &str,
    ) -> Result<Self, Error> {
        let origin = parse_https(origin)
            .filter(|url| url.path() == "/")
            .ok_or_else(|| {
                Error::new(ErrorKind::InvalidInput, "Invalid MCP gateway public origin")
            })?;
        let host = backend_host.unwrap_or_else(|| origin.host_str().expect("HTTPS URL has a host"));
        let backend_host = Host::parse(host)
            .ok()
            .filter(
                |host| !matches!(host, Host::Domain(name) if name.is_empty() || name.contains('*')),
            )
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Invalid MCP gateway backend host"))?
            .to_string();
        Ok(Self {
            origin,
            backend_host,
            header_name: parse_assertion_header(header_name)?,
            assertion: JwtAssertionVerifier::new(issuer, audience, jwks_url, user_id_claim)?,
        })
    }
}

fn parse_assertion_header(value: &str) -> Result<HeaderName, Error> {
    let name = HeaderName::try_from(value.trim())
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "Invalid MCP JWT header name"))?;
    // CookieやHostをアサーション用に取り除くと、後続の処理が本来のリクエスト情報を失う。
    if name == header::COOKIE || name == header::HOST {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "MCP JWT header must not be Cookie or Host",
        ));
    }
    Ok(name)
}

#[derive(Clone)]
struct GatewayState {
    pool: PgPool,
    header_name: HeaderName,
    assertion: JwtAssertionVerifier,
}

pub fn router(
    pool: PgPool,
    config: McpGatewayConfig,
    schema: horse_graphql_api::Schema,
    object_store: Option<Arc<ObjectStore>>,
) -> Router {
    let host = config.origin.host_str().expect("HTTPS URL has a host");
    let service = super::tool_service_router(
        pool.clone(),
        schema,
        [host, &config.backend_host],
        config.origin.clone(),
        object_store,
    );
    service.route_layer(middleware::from_fn_with_state(
        GatewayState {
            pool,
            header_name: config.header_name,
            assertion: config.assertion,
        },
        authenticate,
    ))
}

async fn authenticate(
    State(state): State<GatewayState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(assertion) = assertion_header(request.headers(), &state.header_name) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let subject = match state.assertion.verify(assertion).await {
        Ok(subject) => subject,
        Err(AssertionError::Invalid) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(AssertionError::Unavailable) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    request.headers_mut().remove(&state.header_name);
    route_verified_subject(&state.pool, subject, request, next).await
}

async fn route_verified_subject(
    pool: &PgPool,
    subject: String,
    mut request: Request,
    next: Next,
) -> Response {
    let rows = match list_households_for_oidc_subject(pool, &subject).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(?error, "MCP household authorization unavailable");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let households = super::AuthorizedHouseholds(
        rows.into_iter()
            .map(|row| super::HouseholdContext {
                household_id: row.household_id,
                name: row.name,
                actor_id: row.actor_id,
            })
            .collect(),
    );
    request
        .extensions_mut()
        .insert(super::VerifiedMcpActor(subject));
    super::run_authorized(request, next, households).await
}

fn assertion_header<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    (values.next().is_none()
        && (1..=MAX_ASSERTION_BYTES).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b','))
    .then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn assertion_header_name_is_configurable_but_not_cookie_or_host() {
        assert_eq!(
            parse_assertion_header("X-Custom-Assertion").unwrap(),
            HeaderName::from_static("x-custom-assertion")
        );
        for invalid in ["", "cookie", "Host", "invalid header"] {
            assert!(parse_assertion_header(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn only_one_assertion_header_is_accepted() {
        let name = HeaderName::from_static("x-custom-assertion");
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-horse-zitadel-sub",
            HeaderValue::from_static("unsigned-subject"),
        );
        headers.insert(
            "x-pomerium-claim-email",
            HeaderValue::from_static("user@example.com"),
        );
        assert!(assertion_header(&headers, &name).is_none());
        for subject in ["", "one,two", " one", "one ", "one two"] {
            headers.insert(name.clone(), HeaderValue::from_static(subject));
            assert!(assertion_header(&headers, &name).is_none());
        }
        headers.insert(
            name.clone(),
            HeaderValue::from_str(&"x".repeat(8193)).unwrap(),
        );
        assert!(assertion_header(&headers, &name).is_none());
        headers.insert(name.clone(), HeaderValue::from_static("000123456789"));
        assert_eq!(assertion_header(&headers, &name), Some("000123456789"));
        headers.append(name.clone(), HeaderValue::from_static("000123456789"));
        assert!(assertion_header(&headers, &name).is_none());
    }

    #[tokio::test]
    async fn verified_user_without_households_can_connect_but_cannot_review_purchases() {
        use axum::body::{Body, to_bytes};
        use horse_graphql_api::{MutationRoot, QueryRoot, Schema, subscriptions::SubscriptionRoot};
        use serde_json::{Value, json};
        use tower::ServiceExt;
        use uuid::Uuid;

        let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
        horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
        let pool = horse_postgres_common::connect(postgres.connection_url())
            .await
            .unwrap();
        let schema = Schema::build(QueryRoot, MutationRoot, SubscriptionRoot).finish();
        let service = super::super::tool_service_router(
            pool.clone(),
            schema,
            ["horse.example", "horse.internal"],
            Url::parse("https://horse.example").unwrap(),
            None,
        )
        .route_layer(middleware::from_fn(move |request, next| {
            let pool = pool.clone();
            async move {
                route_verified_subject(&pool, "no-household-subject".to_owned(), request, next)
                    .await
            }
        }));
        let rpc = async |method: &str, params: Value| {
            let request = Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::HOST, "horse.example")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .header("mcp-protocol-version", "2025-11-25")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0", "id": 1, "method": method, "params": params,
                    })
                    .to_string(),
                ))
                .unwrap();
            let response = service.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            serde_json::from_slice::<Value>(
                &to_bytes(response.into_body(), 128 * 1024).await.unwrap(),
            )
            .unwrap()
        };

        let initialized = rpc(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name":"test", "version":"1"}
            }),
        )
        .await;
        assert!(
            initialized["result"]["serverInfo"]["name"] == "horse",
            "{initialized}"
        );
        let tools = rpc("tools/list", json!({})).await;
        assert!(
            tools["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == "get_household_context")
        );
        let household_list = rpc(
            "tools/call",
            json!({
                "name": "get_household_context", "arguments": {},
            }),
        )
        .await;
        assert_eq!(
            household_list["result"]["structuredContent"]["households"],
            json!([]),
            "{household_list}"
        );
        let forbidden = rpc(
            "tools/call",
            json!({
                "name": "preview_purchase_review", "arguments": {
                    "household_id": Uuid::from_u128(1), "action": "confirm",
                    "purchases": [{"purchase_id": Uuid::from_u128(2), "revision": 1}]
                }
            }),
        )
        .await;
        assert_eq!(
            forbidden["error"]["message"], "This user cannot review purchases in this household.",
            "{forbidden}"
        );
    }

    #[tokio::test]
    async fn merchant_tools_share_web_permissions_and_reporting_names() {
        use axum::body::{Body, to_bytes};
        use diesel_async::SimpleAsyncConnection;
        use horse_graphql_api::{MutationRoot, QueryRoot, Schema, subscriptions::SubscriptionRoot};
        use serde_json::{Value, json};
        use std::sync::Arc;
        use tower::ServiceExt;
        use uuid::Uuid;

        let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
        horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
        let pool = horse_postgres_common::connect(postgres.connection_url())
            .await
            .unwrap();
        {
            let mut conn = pool.get().await.unwrap();
            conn.batch_execute(
                r#"
                INSERT INTO households (id, name) VALUES
                  ('00000000-0000-0000-0000-000000000001', 'Home'),
                  ('00000000-0000-0000-0000-000000000009', 'Other');
                INSERT INTO members (id, oidc_subject, display_name) VALUES
                  ('00000000-0000-0000-0000-000000000002', 'owner', 'Owner'),
                  ('00000000-0000-0000-0000-000000000003', 'member', 'Member');
                INSERT INTO household_members (household_id, member_id, role) VALUES
                  ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER'),
                  ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'MEMBER');
                INSERT INTO purchases (id, household_id, occurred_at, created_by, status, review_status, allocation_rule_version, merchant)
                VALUES ('00000000-0000-0000-0000-000000000004',
                        '00000000-0000-0000-0000-000000000001',
                        '2026-04-30T15:00:00Z',
                        '00000000-0000-0000-0000-000000000002', 'POSTED', 'confirmed', 1, 'North branch'),
                       ('00000000-0000-0000-0000-000000000006',
                        '00000000-0000-0000-0000-000000000001',
                        '2026-05-02T01:00:00Z',
                        '00000000-0000-0000-0000-000000000002', 'DRAFT', 'pending', 1, 'North branch');
                INSERT INTO purchase_items (id, household_id, purchase_id, amount_yen, name)
                VALUES ('00000000-0000-0000-0000-000000000005',
                        '00000000-0000-0000-0000-000000000001',
                        '00000000-0000-0000-0000-000000000004', 300, 'Bread'),
                       ('00000000-0000-0000-0000-000000000007',
                        '00000000-0000-0000-0000-000000000001',
                        '00000000-0000-0000-0000-000000000006', 500, 'Cheese');
                "#,
            )
            .await
            .unwrap();
        }

        let search: Arc<dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery> =
            Arc::new(
                cross_context_postgres::purchase_search_query::PostgresPurchaseSearchQuery::new(
                    pool.clone(),
                ),
            );
        let schema = Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
            .data(search)
            .finish();
        let service = super::super::tool_service_router(
            pool.clone(),
            schema,
            ["horse.example", "horse.internal"],
            Url::parse("https://horse.example").unwrap(),
            None,
        );
        let call = async |subject: &'static str, name: &str, arguments: Value| {
            let pool = pool.clone();
            let router =
                service
                    .clone()
                    .route_layer(middleware::from_fn(move |request, next| {
                        let pool = pool.clone();
                        async move {
                            route_verified_subject(&pool, subject.to_owned(), request, next).await
                        }
                    }));
            let request = Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::HOST, "horse.example")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .header("mcp-protocol-version", "2025-11-25")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                        "params": {"name": name, "arguments": arguments},
                    })
                    .to_string(),
                ))
                .unwrap();
            let response = router.oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            serde_json::from_slice::<Value>(
                &to_bytes(response.into_body(), 128 * 1024).await.unwrap(),
            )
            .unwrap()
        };

        let household = Uuid::from_u128(1);
        let mapping = json!({
            "household_id": household, "action": "save",
            "alias_name": "North branch", "display_name": "Supermarket"
        });
        let rejected = call("member", "manage_merchant_aliases", mapping.clone()).await;
        assert_eq!(rejected["error"]["data"]["code"], "HOUSEHOLD_UNAVAILABLE");
        let rejected = call(
            "owner",
            "list_merchant_aliases",
            json!({"household_id": Uuid::from_u128(9)}),
        )
        .await;
        assert_eq!(rejected["error"]["data"]["code"], "HOUSEHOLD_UNAVAILABLE");

        let saved = call("owner", "manage_merchant_aliases", mapping.clone()).await;
        assert_eq!(
            saved["result"]["structuredContent"]["aliases"],
            json!([{"alias_name":"North branch","display_name":"Supermarket"}]),
            "{saved}"
        );
        let rejected = call("owner", "manage_merchant_aliases", mapping).await;
        assert_eq!(rejected["error"]["data"]["code"], "STALE_ALIAS");

        let spending = call(
            "member",
            "get_merchant_spending",
            json!({"household_id": household, "month": "2026-05"}),
        )
        .await;
        assert_eq!(
            spending["result"]["structuredContent"]["merchants"],
            json!([{"name":"Supermarket","amount_yen":300}]),
            "{spending}"
        );
        let purchases = call(
            "member",
            "search_purchases",
            json!({
                "household_id": household, "reporting_merchant": "Supermarket",
                "from": "2026-05-01T00:00:00+09:00", "to": "2026-06-01T00:00:00+09:00",
                "spending_scope": "CONFIRMED", "response_format": "snake_case"
            }),
        )
        .await;
        let payload = &purchases["result"]["structuredContent"];
        assert_eq!(payload["total_count"], 1, "{purchases}");
        assert_eq!(payload["purchases"][0]["merchant"], "North branch");
    }
}
