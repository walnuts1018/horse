mod category_colors;
mod household_export;
mod mcp;
mod member_allocation_schedule;
mod merchant_aliases;
mod observation_review;
mod purchase_audit;
mod purchase_correction_approvals;
mod purchase_correction_baseline;
mod purchase_memo;
mod transfer_revision;
pub use mcp::gateway::{McpGatewayConfig, router as mcp_gateway_router};

use async_graphql::{Data, http::ALL_WEBSOCKET_PROTOCOLS};
use async_graphql_axum::{GraphQLProtocol, GraphQLWebSocket};
use axum::response::sse::{Event, Sse};
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Multipart, Path, RawQuery, State, ws::WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, Request, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, NullableExpressionMethods,
    OptionalExtension, QueryDsl,
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use futures_util::{Stream, StreamExt, stream};
use horse_auth::{AuthService, Cookie, OidcError, origins_match, resolve_cookie, revoke_cookie};
use horse_graphql_api::{
    Actor, Schema as GraphqlSchema, subscriptions::SessionTokenHash, viewer_query::ViewerIdentity,
};
use horse_object_storage::ObjectStore;
use horse_postgres_common::{PgPool, schema::public::households};
use serde_json::{Value, json};
use std::convert::Infallible;
use std::sync::Arc;
use url::Url;

#[derive(Clone, Default)]
pub struct Config {
    pub public_origin: String,
    pub frontend_origin: String,
    pub auth: Option<AuthService>,
    pub object_store: Option<Arc<ObjectStore>>,
    pub shutdown: Option<tokio::sync::watch::Receiver<bool>>,
}

#[derive(Clone)]
struct ApiState {
    pool: PgPool,
    config: Config,
    graphql_schema: GraphqlSchema,
}

pub fn router(pool: PgPool, config: Config, graphql_schema: GraphqlSchema) -> Router {
    let state = ApiState {
        pool,
        config,
        graphql_schema,
    };
    // Origin検証をルート定義側で強制し、状態変更ルートを追加したときに各ハンドラで呼び忘れないようにする。
    let same_origin = axum::middleware::from_fn_with_state(state.clone(), require_same_origin);
    Router::new()
        .route(
            "/graphql",
            get(graphql_ws).post(graphql).layer(same_origin.clone()),
        )
        .route("/healthz", get(health))
        .route("/readyz", get(ready))
        .route("/auth/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/auth/me", get(me))
        .route(
            "/auth/logout",
            axum::routing::post(logout).layer(same_origin.clone()),
        )
        .route(
            "/documents",
            get(list_documents)
                .merge(post(upload_document).route_layer(same_origin.clone()))
                .layer(axum::extract::DefaultBodyLimit::max(42 << 20)),
        )
        .route(
            "/documents/inline",
            post(mcp::observation_tools::register_inline_evidence)
                .layer::<_, Infallible>(same_origin.clone())
                .layer(axum::extract::DefaultBodyLimit::max(128 * 1024)),
        )
        .route(
            mcp::receipt_upload::PATH,
            axum::routing::put(mcp::receipt_upload::upload),
        )
        .route("/documents/{id}/content", get(document_content))
        .route(
            "/documents/{id}/memo",
            axum::routing::put(update_document_memo)
                .layer::<_, Infallible>(same_origin.clone())
                .layer(axum::extract::DefaultBodyLimit::max(128 * 1024)),
        )
        .route("/documents/{id}/matches", get(document_matches))
        .route(
            "/documents/{id}",
            get(read_document)
                .merge(axum::routing::delete(delete_document).route_layer(same_origin.clone())),
        )
        .route(
            "/documents/{id}/confirm",
            post(confirm_document_evidence).layer(same_origin.clone()),
        )
        .route(
            "/purchases/{id}/evidence/attach",
            post(mcp::observation_tools::attach_evidence)
                .layer::<_, Infallible>(same_origin.clone())
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/purchases/merge/preview",
            post(mcp::purchase_merge_tools::http_preview).layer(same_origin.clone()),
        )
        .route(
            "/purchases/merge",
            post(mcp::purchase_merge_tools::http_apply).layer(same_origin.clone()),
        )
        .route(
            "/purchases/correction-proposals/list",
            post(purchase_correction_approvals::list_web).layer(same_origin.clone()),
        )
        .route(
            "/purchases/correction-proposals/draft-times",
            post(mcp::update_purchase_tool::propose_web_times)
                .layer::<_, Infallible>(same_origin.clone())
                .layer(axum::extract::DefaultBodyLimit::max(96 * 1024)),
        )
        .route(
            "/purchases/correction-proposals/preview",
            post(purchase_correction_approvals::preview_web).layer(same_origin.clone()),
        )
        .route(
            "/purchases/correction-proposals/apply",
            post(purchase_correction_approvals::apply_web).layer(same_origin.clone()),
        )
        .route(
            "/purchases/category-colors/{household}",
            get(category_colors::list)
                .merge(post(category_colors::change).route_layer(same_origin.clone())),
        )
        .route(
            "/purchases/member-allocation-schedule/{household}",
            get(member_allocation_schedule::list)
                .merge(post(member_allocation_schedule::change).route_layer(same_origin.clone())),
        )
        .route(
            "/purchases/merchant-aliases/{household}",
            get(merchant_aliases::list)
                .merge(post(merchant_aliases::change).layer::<_, Infallible>(same_origin.clone())),
        )
        .route(
            "/purchases/merchant-spending/{household}",
            get(merchant_aliases::spending),
        )
        .route(
            "/purchases/observation-review/{household}",
            get(observation_review::list)
                .merge(post(observation_review::unlink).route_layer(same_origin.clone())),
        )
        .route("/events", get(events))
        .route(
            "/exports/purchase-audit/{household}",
            get(purchase_audit::download),
        )
        .route(
            "/exports/households/{household}",
            get(household_export::download),
        )
        .route(
            "/purchases/{id}/correction-baseline",
            get(purchase_correction_baseline::read),
        )
        .route(
            "/purchases/{id}/correction-draft",
            post(purchase_correction_baseline::draft).layer(same_origin.clone()),
        )
        .route(
            "/transfers/{id}/revision",
            post(transfer_revision::apply).layer(same_origin.clone()),
        )
        .route(
            "/purchases/{id}/memo",
            get(purchase_memo::read)
                .merge(axum::routing::put(purchase_memo::update).route_layer(same_origin.clone()))
                .layer(axum::extract::DefaultBodyLimit::max(128 * 1024)),
        )
        .route(
            "/purchases/{id}/evidence",
            get(read_purchase_evidence)
                .merge(post(link_purchase_evidence).route_layer(same_origin.clone())),
        )
        .route(
            "/purchases/{id}/evidence/{link_id}/rationale",
            axum::routing::put(update_purchase_evidence_rationale)
                .layer::<_, Infallible>(same_origin)
                .layer(axum::extract::DefaultBodyLimit::max(24 * 1024)),
        )
        .with_state(state)
}

/// 状態変更を伴うリクエストのOriginを検証するミドルウェア。
async fn require_same_origin(
    State(state): State<ApiState>,
    request: Request<Body>,
    next: axum::middleware::Next,
) -> Response {
    if !same_origin(request.headers(), &state.config) {
        return (StatusCode::FORBIDDEN, "request origin rejected").into_response();
    }
    next.run(request).await
}

/// Cookieセッションから認証済み主体を取り出すExtractor。
/// ハンドラの引数で要求するため、認証解決を個別に呼び忘れない。
struct SessionPrincipal(horse_auth::Principal);

impl axum::extract::FromRequestParts<ApiState> for SessionPrincipal {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &ApiState,
    ) -> Result<Self, Self::Rejection> {
        require_session_principal(state, &parts.headers)
            .await
            .map(SessionPrincipal)
    }
}

async fn graphql_ws(
    State(state): State<ApiState>,
    headers: HeaderMap,
    protocol: GraphQLProtocol,
    websocket: WebSocketUpgrade,
) -> Response {
    if state.config.auth.is_none() {
        return unauthenticated_graphql();
    }
    let cookie = cookie_header(&headers);
    let principal = match resolve_cookie(&state.pool, &cookie).await {
        Ok(Some(principal)) => principal,
        Ok(None) => return unauthenticated_graphql(),
        Err(error) => {
            tracing::error!(error = ?error, "GraphQL session lookup failed");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "authentication unavailable",
            )
                .into_response();
        }
    };
    let session_token_hash = SessionTokenHash(principal.session_token_hash);

    let mut data = Data::default();
    data.insert(Actor(principal.member_id));
    data.insert(session_token_hash);
    data.insert(ViewerIdentity {
        member_id: principal.member_id,
        subject: principal.subject,
        display_name: principal.display_name,
    });
    websocket
        .protocols(ALL_WEBSOCKET_PROTOCOLS)
        .on_upgrade(move |stream| async move {
            let serve = GraphQLWebSocket::new(stream, state.graphql_schema, protocol)
                .with_data(data)
                .serve();
            // WebSocketが残っているとGraceful Shutdownがタイムアウトまで待ってしまうため、終了シグナルで接続を閉じる。
            tokio::select! {
                () = serve => {}
                () = wait_for_shutdown(state.config.shutdown.clone()) => {}
            }
        })
        .into_response()
}

async fn graphql(State(state): State<ApiState>, request: Request<Body>) -> Response {
    if state.config.auth.is_none() {
        return unauthenticated_graphql();
    }
    let cookie = cookie_header(request.headers());
    let principal = match resolve_cookie(&state.pool, &cookie).await {
        Ok(Some(principal)) => principal,
        Ok(None) => return unauthenticated_graphql(),
        Err(error) => {
            tracing::error!(error = ?error, "GraphQL session lookup failed");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "errors": [{
                        "message": "service unavailable",
                        "extensions": {"code": "SERVICE_UNAVAILABLE"}
                    }]
                })),
            )
                .into_response();
        }
    };
    let session_token_hash = SessionTokenHash(principal.session_token_hash);

    let accepts_event_stream = request
        .headers()
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.split(',').any(|media_type| {
                media_type.split(';').next().is_some_and(|media_type| {
                    media_type.trim().eq_ignore_ascii_case("text/event-stream")
                })
            })
        });
    let is_json = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.split(';').next().is_some_and(|media_type| {
                media_type.trim().eq_ignore_ascii_case("application/json")
            })
        });
    if !is_json {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }

    let body = match to_bytes(request.into_body(), 2 << 20).await {
        Ok(body) => body,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };
    let request = match serde_json::from_slice::<async_graphql::Request>(&body) {
        Ok(request) => request,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let request = request
        .data(Actor(principal.member_id))
        .data(session_token_hash)
        .data(ViewerIdentity {
            member_id: principal.member_id,
            subject: principal.subject,
            display_name: principal.display_name,
        });
    if accepts_event_stream {
        let responses = state.graphql_schema.execute_stream(request);
        let events = responses
            .map(|response| {
                let payload = serde_json::to_string(&response).unwrap_or_else(|_| {
                    "{\"errors\":[{\"message\":\"internal server error\"}]}".to_owned()
                });
                Ok::<_, Infallible>(Event::default().event("next").data(payload))
            })
            .chain(stream::once(async {
                Ok::<_, Infallible>(Event::default().event("complete"))
            }));
        return Sse::new(events.take_until(wait_for_shutdown(state.config.shutdown)))
            .keep_alive(
                axum::response::sse::KeepAlive::new().interval(std::time::Duration::from_secs(15)),
            )
            .into_response();
    }
    let response = GraphqlSchema::execute(&state.graphql_schema, request).await;
    Json(response).into_response()
}

fn unauthenticated_graphql() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({
            "errors": [{
                "message": "authentication required",
                "extensions": {"code": "UNAUTHENTICATED"}
            }]
        })),
    )
        .into_response()
}

async fn login(State(state): State<ApiState>, RawQuery(query): RawQuery) -> Response {
    let Some(auth) = &state.config.auth else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    let return_to = query.as_deref().and_then(|query| {
        url::form_urlencoded::parse(query.as_bytes())
            .find(|(key, _)| key == "returnTo")
            .map(|(_, value)| value.into_owned())
    });
    match auth.login(return_to.as_deref()).await {
        Ok(start) => {
            let mut response = StatusCode::FOUND.into_response();
            response.headers_mut().insert(
                header::LOCATION,
                HeaderValue::from_str(&start.authorization_url)
                    .unwrap_or_else(|_| HeaderValue::from_static("/")),
            );
            set_cookie(&mut response, &start.state_cookie);
            with_no_store(response)
        }
        Err(error) => {
            tracing::error!(error = ?error, "OIDC login initialization failed");
            with_no_store(StatusCode::SERVICE_UNAVAILABLE.into_response())
        }
    }
}

async fn callback(
    State(state): State<ApiState>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let Some(auth) = &state.config.auth else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    let values: std::collections::HashMap<String, String> = query
        .as_deref()
        .map(|query| {
            url::form_urlencoded::parse(query.as_bytes())
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect()
        })
        .unwrap_or_default();
    let state_value = values.get("state").map(String::as_str).unwrap_or_default();
    let code = values.get("code").map(String::as_str).unwrap_or_default();
    let cookie = cookie_header(&headers);
    let state_cookie = cookie_value(&cookie, "horse_oidc_state");
    let result = auth.callback(state_value, code, state_cookie).await;
    let state_clear = auth.state_cookie_clear();
    match result {
        Ok(result) => {
            let mut response = StatusCode::FOUND.into_response();
            response.headers_mut().insert(
                header::LOCATION,
                HeaderValue::from_str(&result.redirect_to)
                    .unwrap_or_else(|_| HeaderValue::from_static("/")),
            );
            set_cookie(&mut response, &result.session_cookie);
            set_cookie(&mut response, &state_clear);
            with_no_store(response)
        }
        Err(error) => with_no_store(callback_error_response(error, &state_clear)),
    }
}

fn callback_error_response(error: OidcError, state_clear: &Cookie) -> Response {
    let status = match &error {
        OidcError::InvalidGrant { redirect_to } => {
            tracing::warn!(
                status = StatusCode::SEE_OTHER.as_u16(),
                "OIDC authorization code rejected; restarting login"
            );
            return restart_login_response(redirect_to, state_clear);
        }
        OidcError::InvalidResponse | OidcError::InvalidState => StatusCode::BAD_REQUEST,
        OidcError::AuthenticationFailed | OidcError::SessionExpired => StatusCode::UNAUTHORIZED,
        OidcError::TransientProvider(_) => {
            tracing::error!(error = ?error, "OIDC callback provider request failed");
            StatusCode::BAD_GATEWAY
        }
        OidcError::IncompleteConfiguration(_) => StatusCode::SERVICE_UNAVAILABLE,
        OidcError::Provider(_) | OidcError::Database(_) | OidcError::Pool(_) => {
            tracing::error!(error = ?error, "OIDC callback failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    };
    if matches!(
        &error,
        OidcError::AuthenticationFailed | OidcError::SessionExpired
    ) {
        tracing::warn!(error = ?error, status = status.as_u16(), "OIDC callback rejected");
    }
    let mut response = status.into_response();
    set_cookie(&mut response, state_clear);
    response
}

fn restart_login_response(return_to: &str, state_clear: &Cookie) -> Response {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("returnTo", return_to)
        .finish();
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(&format!("/auth/login?{query}"))
            .unwrap_or_else(|_| HeaderValue::from_static("/auth/login?returnTo=%2F")),
    );
    set_cookie(&mut response, state_clear);
    response
}

#[cfg(test)]
mod auth_callback_tests {
    use super::callback_error_response;
    use axum::http::{StatusCode, header};
    use horse_auth::{Cookie, OidcError};

    #[test]
    fn invalid_grant_restarts_login_with_the_local_return_path() {
        let state_clear = Cookie {
            name: "horse_oidc_state",
            value: String::new(),
            path: "/auth/callback",
            expires_at: None,
            max_age_seconds: Some(-1),
            http_only: true,
            secure: true,
            same_site_lax: true,
        };

        let response = callback_error_response(
            OidcError::InvalidGrant {
                redirect_to: "/households/abc/ledger?tab=accounts".to_owned(),
            },
            &state_clear,
        );

        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers().get(header::LOCATION).unwrap(),
            "/auth/login?returnTo=%2Fhouseholds%2Fabc%2Fledger%3Ftab%3Daccounts"
        );
        assert_eq!(
            response
                .headers()
                .get_all(header::SET_COOKIE)
                .iter()
                .next()
                .unwrap(),
            "horse_oidc_state=; Path=/auth/callback; Max-Age=-1; HttpOnly; Secure; SameSite=Lax"
        );
    }
}

async fn health() -> StatusCode {
    StatusCode::OK
}

/// 世帯メンバーであることを確認する。
/// 構文上有効なhouseholdIdに対してのみ呼ばれるため、404は未所属または世帯の不存在を表し、DB障害は503にする。
async fn require_household_member(
    connection: &mut diesel_async::AsyncPgConnection,
    household_id: uuid::Uuid,
    member_id: uuid::Uuid,
) -> Result<(), Response> {
    use horse_postgres_common::schema::public::household_members;
    let member = household_members::table
        .filter(household_members::household_id.eq(household_id))
        .filter(household_members::member_id.eq(member_id))
        .filter(household_members::left_at.is_null())
        .select(household_members::member_id)
        .first::<uuid::Uuid>(connection)
        .await;
    match member {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => {
            Err((StatusCode::NOT_FOUND, "household not found").into_response())
        }
        Err(error) => {
            tracing::error!(error = ?error, "Household membership lookup failed");
            Err(StatusCode::SERVICE_UNAVAILABLE.into_response())
        }
    }
}

async fn upload_document(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    mut multipart: Multipart,
) -> Response {
    let Some(store) = &state.config.object_store else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "document storage unavailable",
        )
            .into_response();
    };

    let mut household_id = None;
    let mut source_kind = None;
    let mut filename = String::new();
    let mut content_type = String::new();
    let mut data = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => return (StatusCode::BAD_REQUEST, "invalid document upload").into_response(),
        };
        let name = field.name().unwrap_or_default().to_owned();
        match name.as_str() {
            "householdId" => match field.text().await {
                Ok(value) => household_id = Some(value),
                Err(_) => {
                    return (StatusCode::BAD_REQUEST, "invalid household id").into_response();
                }
            },
            "sourceKind" => match field.text().await {
                Ok(value) => source_kind = Some(value),
                Err(_) => return (StatusCode::BAD_REQUEST, "invalid source kind").into_response(),
            },
            "file" => {
                filename = field.file_name().unwrap_or_default().to_owned();
                content_type = field.content_type().unwrap_or_default().to_owned();
                data = match field.bytes().await {
                    Ok(bytes) if !bytes.is_empty() && bytes.len() <= 20 << 20 => {
                        Some(bytes.to_vec())
                    }
                    _ => return (StatusCode::BAD_REQUEST, "invalid document size").into_response(),
                };
            }
            _ => {}
        }
    }
    let household_id = match parse_household_id(household_id.as_deref()) {
        Ok(id) => id,
        Err((status, message)) => return (status, message).into_response(),
    };
    let source_kind = match source_kind.as_deref() {
        Some("receipt" | "order" | "email" | "card" | "bank") => source_kind.unwrap_or_default(),
        _ => return (StatusCode::BAD_REQUEST, "invalid source kind").into_response(),
    };
    let Some(data) = data else {
        return (StatusCode::BAD_REQUEST, "document file is required").into_response();
    };
    let mime_type = match document_mime(&filename, &content_type, &data) {
        Some(mime_type) => mime_type,
        None => return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response(),
    };
    let mut pooled = match state.pool.get().await {
        Ok(pooled) => pooled,
        Err(error) => {
            tracing::error!(error = ?error, "Document database connection unavailable");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    if let Err(response) =
        require_household_member(&mut pooled, household_id, principal.member_id).await
    {
        return response;
    }
    drop(pooled);
    let (object_key, sha256) = match store.put(household_id, mime_type, &data).await {
        Ok(stored) => stored,
        Err(error) => {
            tracing::error!(error = ?error, "Document object storage write failed");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    let cleanup_object_key = object_key.clone();
    let result = evidence_postgres::document_registration::register_document(
        &state.pool,
        evidence_application::RegisterDocumentCommand {
            household_id,
            created_by: principal.member_id,
            source_kind: source_kind.clone(),
            original_filename: filename.clone(),
            mime_type: mime_type.to_owned(),
            sha256: sha256.clone(),
            object_key,
            metadata: json!({}),
        },
    )
    .await;
    match result {
        Ok(document) => {
            if document.duplicate {
                delete_unreferenced_object(&state.pool, store, cleanup_object_key.as_str()).await;
                return document_representation(
                    &state.pool,
                    principal.member_id,
                    document.document_id,
                    true,
                )
                .await;
            }
            let response = json!({
                "id": document.document_id,
                "householdId": household_id,
                "name": filename,
                "sha256": sha256,
                "mimeType": mime_type,
                "sourceKind": source_kind,
                "duplicate": false,
                "createdAt": document.created_at,
                "confirmations": [],
                "hasEvidence": false
            });
            (StatusCode::ACCEPTED, Json(response)).into_response()
        }
        Err(error) => {
            tracing::error!(error = ?error, "Document registration failed");
            delete_unreferenced_object(&state.pool, store, cleanup_object_key.as_str()).await;
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

async fn delete_unreferenced_object(pool: &PgPool, store: &ObjectStore, object_key: &str) {
    use horse_postgres_common::schema::public::source_documents;
    let Ok(mut connection) = pool.get().await else {
        return;
    };
    let referenced = source_documents::table
        .filter(
            source_documents::object_key
                .eq(object_key)
                .or(source_documents::analysis_object_key.eq(Some(object_key.to_owned()))),
        )
        .select(source_documents::id)
        .first::<uuid::Uuid>(&mut *connection)
        .await
        .optional();
    if let Ok(None) = referenced
        && let Err(error) = store.delete(object_key).await
    {
        tracing::warn!(error = ?error, "Unreferenced document object cleanup failed");
    }
}

async fn list_documents(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let household_id = match parse_household_id(query.get("householdId").map(String::as_str)) {
        Ok(id) => id,
        Err(response) => return response.into_response(),
    };
    let first = match query.get("first") {
        None => 50,
        Some(value) if value.is_empty() => 50,
        Some(value) => match value.parse::<i64>() {
            Ok(value) if (1..=100).contains(&value) => value,
            _ => {
                return (StatusCode::BAD_REQUEST, "first must be between 1 and 100")
                    .into_response();
            }
        },
    };
    let source_kind = query.get("sourceKind").filter(|value| !value.is_empty());
    if source_kind.is_some_and(|value| {
        !matches!(
            value.as_str(),
            "receipt" | "order" | "email" | "card" | "bank"
        )
    }) {
        return (StatusCode::BAD_REQUEST, "invalid source kind").into_response();
    }
    let from = match parse_document_date(query.get("from"), false) {
        Ok(value) => value,
        Err(_) => return (StatusCode::BAD_REQUEST, "invalid from date").into_response(),
    };
    let to = match parse_document_date(query.get("to"), true) {
        Ok(value) => value,
        Err(_) => return (StatusCode::BAD_REQUEST, "invalid to date").into_response(),
    };
    if from.zip(to).is_some_and(|(from, to)| from >= to) {
        return (StatusCode::BAD_REQUEST, "invalid date range").into_response();
    }
    let confirmed = match query
        .get("confirmed")
        .filter(|value| !value.is_empty())
        .map(String::as_str)
    {
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => return (StatusCode::BAD_REQUEST, "invalid confirmation filter").into_response(),
        None => None,
    };
    let store_filter = query
        .get("store")
        .map(|value| value.trim())
        .unwrap_or_default()
        .to_owned();
    let filter_identity = document_filter_identity(
        household_id,
        &store_filter,
        source_kind.map(String::as_str).unwrap_or_default(),
        from,
        to,
        confirmed,
    );
    let cursor = match query.get("after").filter(|value| !value.is_empty()) {
        Some(value) => match decode_document_cursor(value, &filter_identity) {
            Some(cursor) => Some(cursor),
            None => return (StatusCode::BAD_REQUEST, "invalid cursor").into_response(),
        },
        None => None,
    };
    use horse_postgres_common::schema::public::source_documents;
    let mut pooled = match state.pool.get().await {
        Ok(pooled) => pooled,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    if let Err(response) =
        require_household_member(&mut pooled, household_id, principal.member_id).await
    {
        return response;
    }
    let mut documents_query = source_documents::table
        .filter(source_documents::household_id.eq(household_id))
        .into_boxed();
    if let Some(source_kind) = source_kind {
        documents_query = documents_query.filter(source_documents::source_kind.eq(source_kind));
    }
    if let Some(from) = from {
        documents_query = documents_query.filter(source_documents::created_at.ge(from));
    }
    if let Some(to) = to {
        documents_query = documents_query.filter(source_documents::created_at.lt(to));
    }
    if !store_filter.is_empty() {
        use diesel::PgTextExpressionMethods;
        let escaped = store_filter
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        documents_query = documents_query
            .filter(source_documents::original_filename.ilike(format!("%{escaped}%")));
    }
    if let Some((cursor_created_at, cursor_id)) = cursor {
        documents_query = documents_query.filter(
            source_documents::created_at
                .lt(cursor_created_at)
                .or(source_documents::created_at
                    .eq(cursor_created_at)
                    .and(source_documents::id.lt(cursor_id))),
        );
    }
    if let Some(confirmed) = confirmed {
        use horse_postgres_common::schema::public::source_confirmations;
        let later_confirmation = diesel::alias!(source_confirmations as later_confirmation);
        let has_confirmation = diesel::dsl::exists(
            source_confirmations::table
                .filter(source_confirmations::household_id.eq(household_id))
                .filter(source_confirmations::source_document_id.eq(source_documents::id))
                .filter(source_confirmations::status.eq("confirmed"))
                .filter(diesel::dsl::not(diesel::dsl::exists(
                    later_confirmation
                        .filter(
                            later_confirmation
                                .field(source_confirmations::household_id)
                                .eq(source_confirmations::household_id),
                        )
                        .filter(
                            later_confirmation
                                .field(source_confirmations::source_document_id)
                                .eq(source_confirmations::source_document_id),
                        )
                        .filter(
                            later_confirmation
                                .field(source_confirmations::source_reference)
                                .eq(source_confirmations::source_reference),
                        )
                        .filter(
                            later_confirmation
                                .field(source_confirmations::changed_at)
                                .gt(source_confirmations::changed_at)
                                .or(later_confirmation
                                    .field(source_confirmations::changed_at)
                                    .eq(source_confirmations::changed_at)
                                    .and(
                                        later_confirmation
                                            .field(source_confirmations::id)
                                            .gt(source_confirmations::id),
                                    )),
                        )
                        .select(later_confirmation.field(source_confirmations::id)),
                ))),
        );
        documents_query = if confirmed {
            documents_query.filter(has_confirmation)
        } else {
            documents_query.filter(diesel::dsl::not(has_confirmation))
        };
    }
    let documents = documents_query
        .order_by(source_documents::created_at.desc())
        .then_order_by(source_documents::id.desc())
        .limit(first + 1)
        .select((
            source_documents::id,
            source_documents::sha256,
            source_documents::mime_type,
            source_documents::source_kind,
            source_documents::original_filename,
            source_documents::created_at,
        ))
        .load::<(
            uuid::Uuid,
            String,
            String,
            String,
            String,
            chrono::DateTime<chrono::Utc>,
        )>(&mut *pooled)
        .await;
    let mut documents = match documents {
        Ok(documents) => documents,
        Err(error) => {
            tracing::error!(error = ?error, "Document list lookup failed");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let has_more = documents.len() > first as usize;
    if has_more {
        documents.truncate(first as usize);
    }
    let doc_ids: Vec<uuid::Uuid> = documents.iter().map(|row| row.0).collect();
    let batch = match load_document_list_batch(&mut pooled, household_id, &doc_ids).await {
        Ok(batch) => batch,
        Err(error) => {
            tracing::error!(error = ?error, "Document list batch lookup failed");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let results: Vec<Value> = documents
        .into_iter()
        .map(|(id, sha256, mime_type, source_kind, name, created_at)| {
            let has_evidence = batch.evidence_doc_ids.contains(&id);
            let confirmations = batch
                .confirmations_by_doc
                .get(&id)
                .cloned()
                .unwrap_or_default();
            let attachments = batch
                .attachments_by_doc
                .get(&id)
                .cloned()
                .unwrap_or_default();
            let attachment_parent = batch.parent_by_doc.get(&id).cloned();
            json!({
                "id": id,
                "householdId": household_id,
                "name": name,
                "sha256": sha256,
                "mimeType": mime_type,
                "sourceKind": source_kind,
                "createdAt": created_at,
                "confirmations": confirmations,
                "hasEvidence": has_evidence,
                "attachments": attachments,
                "attachmentParent": attachment_parent
            })
        })
        .collect();
    let next_cursor = if has_more {
        results.last().and_then(|last| {
            let id = last
                .get("id")?
                .as_str()
                .and_then(|value| uuid::Uuid::parse_str(value).ok())?;
            let created_at = last
                .get("createdAt")?
                .as_str()
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())?
                .with_timezone(&chrono::Utc);
            Some(encode_document_cursor(id, created_at, &filter_identity))
        })
    } else {
        None
    };
    Json(json!({"documents": results, "nextCursor": next_cursor})).into_response()
}

struct DocumentListBatch {
    evidence_doc_ids: std::collections::HashSet<uuid::Uuid>,
    confirmations_by_doc: std::collections::HashMap<uuid::Uuid, Vec<Value>>,
    attachments_by_doc: std::collections::HashMap<uuid::Uuid, Vec<Value>>,
    parent_by_doc: std::collections::HashMap<uuid::Uuid, Value>,
}

struct SourceConfirmationRow {
    document_id: uuid::Uuid,
    source_reference: String,
    purchase_id: Option<uuid::Uuid>,
    correction_id: Option<uuid::Uuid>,
    account_movement_id: Option<uuid::Uuid>,
    account_income_id: Option<uuid::Uuid>,
    transfer_id: Option<uuid::Uuid>,
}

type SourceConfirmationTuple = (
    uuid::Uuid,
    String,
    Option<uuid::Uuid>,
    Option<uuid::Uuid>,
    Option<uuid::Uuid>,
    Option<uuid::Uuid>,
    Option<uuid::Uuid>,
    String,
    chrono::DateTime<chrono::Utc>,
    uuid::Uuid,
);

/// 文書・参照ごとに最新の確認行だけを残し、確定済みのものだけを返す。
/// 同じ参照は取り消しなどで後から上書きされるため、古い確定行をそのまま返すと無効な紐付けが残る。
async fn load_latest_confirmed_sources(
    connection: &mut diesel_async::AsyncPgConnection,
    household_id: uuid::Uuid,
    doc_ids: &[uuid::Uuid],
) -> Result<Vec<SourceConfirmationRow>, diesel::result::Error> {
    use horse_postgres_common::schema::public::source_confirmations;
    if doc_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = source_confirmations::table
        .filter(source_confirmations::household_id.eq(household_id))
        .filter(source_confirmations::source_document_id.eq_any(doc_ids))
        .select((
            source_confirmations::source_document_id,
            source_confirmations::source_reference,
            source_confirmations::purchase_id,
            source_confirmations::correction_id,
            source_confirmations::account_movement_id,
            source_confirmations::account_income_id,
            source_confirmations::transfer_id,
            source_confirmations::status,
            source_confirmations::changed_at,
            source_confirmations::id,
        ))
        .load::<SourceConfirmationTuple>(connection)
        .await?;
    let mut latest =
        std::collections::HashMap::<(uuid::Uuid, String), SourceConfirmationTuple>::new();
    for row in rows {
        let key = (row.0, row.1.clone());
        let replaces = latest
            .get(&key)
            .is_none_or(|current| (row.8, row.9) > (current.8, current.9));
        if replaces {
            latest.insert(key, row);
        }
    }
    let mut rows = latest
        .into_values()
        .filter(|row| row.7 == "confirmed")
        .map(
            |(
                document_id,
                source_reference,
                purchase_id,
                correction_id,
                account_movement_id,
                account_income_id,
                transfer_id,
                _,
                _,
                _,
            )| SourceConfirmationRow {
                document_id,
                source_reference,
                purchase_id,
                correction_id,
                account_movement_id,
                account_income_id,
                transfer_id,
            },
        )
        .collect::<Vec<_>>();
    rows.sort_by(|left, right| {
        (left.document_id, &left.source_reference)
            .cmp(&(right.document_id, &right.source_reference))
    });
    Ok(rows)
}

async fn load_document_list_batch(
    connection: &mut diesel_async::AsyncPgConnection,
    household_id: uuid::Uuid,
    doc_ids: &[uuid::Uuid],
) -> Result<DocumentListBatch, diesel::result::Error> {
    use horse_postgres_common::schema::public::{
        evidence_links, purchase_corrections, source_document_attachments, source_documents,
    };
    use std::collections::{HashMap, HashSet};

    if doc_ids.is_empty() {
        return Ok(DocumentListBatch {
            evidence_doc_ids: HashSet::new(),
            confirmations_by_doc: HashMap::new(),
            attachments_by_doc: HashMap::new(),
            parent_by_doc: HashMap::new(),
        });
    }

    let evidence_doc_ids: HashSet<uuid::Uuid> = evidence_links::table
        .filter(evidence_links::household_id.eq(household_id))
        .filter(evidence_links::source_document_id.eq_any(doc_ids))
        .select(evidence_links::source_document_id)
        .distinct()
        .load::<uuid::Uuid>(connection)
        .await?
        .into_iter()
        .collect();

    let confirmation_rows =
        load_latest_confirmed_sources(connection, household_id, doc_ids).await?;

    let correction_ids: Vec<uuid::Uuid> = confirmation_rows
        .iter()
        .filter_map(|row| row.correction_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let corrections_by_id: HashMap<uuid::Uuid, uuid::Uuid> = if correction_ids.is_empty() {
        HashMap::new()
    } else {
        purchase_corrections::table
            .filter(purchase_corrections::household_id.eq(household_id))
            .filter(purchase_corrections::id.eq_any(&correction_ids))
            .select((purchase_corrections::id, purchase_corrections::purchase_id))
            .load::<(uuid::Uuid, uuid::Uuid)>(connection)
            .await?
            .into_iter()
            .collect()
    };

    let mut confirmations_by_doc: HashMap<uuid::Uuid, Vec<Value>> = HashMap::new();
    for source in confirmation_rows {
        let resolved_purchase = source.purchase_id.or_else(|| {
            source
                .correction_id
                .and_then(|id| corrections_by_id.get(&id).copied())
        });
        let mut confirmation = json!({
            "sourceReference": source.source_reference,
            "purchaseId": resolved_purchase.map(|id| id.to_string()).unwrap_or_default(),
        });
        if let Some(id) = source.correction_id {
            confirmation["correctionId"] = json!(id);
        }
        if let Some(id) = source.account_movement_id {
            confirmation["accountMovementId"] = json!(id);
        }
        if let Some(id) = source.account_income_id {
            confirmation["accountIncomeId"] = json!(id);
        }
        if let Some(id) = source.transfer_id {
            confirmation["transferId"] = json!(id);
        }
        confirmations_by_doc
            .entry(source.document_id)
            .or_default()
            .push(confirmation);
    }

    let attachment_rows = source_document_attachments::table
        .filter(source_document_attachments::household_id.eq(household_id))
        .filter(
            source_document_attachments::parent_document_id
                .eq_any(doc_ids)
                .or(source_document_attachments::child_document_id.eq_any(doc_ids)),
        )
        .order_by((
            source_document_attachments::parent_document_id.asc(),
            source_document_attachments::attachment_index.asc(),
        ))
        .select((
            source_document_attachments::parent_document_id,
            source_document_attachments::child_document_id,
            source_document_attachments::filename,
            source_document_attachments::mime_type,
            source_document_attachments::attachment_index,
        ))
        .load::<(uuid::Uuid, uuid::Uuid, String, String, i32)>(connection)
        .await?;

    let mut related_doc_ids = HashSet::new();
    for (parent_id, child_id, _, _, _) in &attachment_rows {
        related_doc_ids.insert(*parent_id);
        related_doc_ids.insert(*child_id);
    }
    let related_doc_ids: Vec<uuid::Uuid> = related_doc_ids.into_iter().collect();
    let doc_names: HashMap<uuid::Uuid, String> = if related_doc_ids.is_empty() {
        HashMap::new()
    } else {
        source_documents::table
            .filter(source_documents::household_id.eq(household_id))
            .filter(source_documents::id.eq_any(&related_doc_ids))
            .select((source_documents::id, source_documents::original_filename))
            .load::<(uuid::Uuid, String)>(connection)
            .await?
            .into_iter()
            .collect()
    };

    let doc_id_set: HashSet<uuid::Uuid> = doc_ids.iter().copied().collect();
    let mut attachments_by_doc: HashMap<uuid::Uuid, Vec<Value>> = HashMap::new();
    let mut parent_by_doc: HashMap<uuid::Uuid, Value> = HashMap::new();
    for (parent_id, child_id, filename, mime_type, index) in attachment_rows {
        if doc_id_set.contains(&parent_id)
            && let Some(child_name) = doc_names.get(&child_id)
        {
            attachments_by_doc
                .entry(parent_id)
                .or_default()
                .push(json!({
                    "id": child_id,
                    "name": child_name,
                    "filename": filename,
                    "mimeType": mime_type
                }));
        }
        if doc_id_set.contains(&child_id)
            && !parent_by_doc.contains_key(&child_id)
            && let Some(parent_name) = doc_names.get(&parent_id)
        {
            parent_by_doc.insert(
                child_id,
                json!({
                    "id": parent_id,
                    "name": parent_name,
                    "filename": filename,
                    "index": index
                }),
            );
        }
    }

    Ok(DocumentListBatch {
        evidence_doc_ids,
        confirmations_by_doc,
        attachments_by_doc,
        parent_by_doc,
    })
}

fn parse_document_date(
    value: Option<&String>,
    exclusive_end: bool,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, ()> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| ())?;
    let date = if exclusive_end {
        date.succ_opt().ok_or(())?
    } else {
        date
    };
    Ok(Some(
        date.and_hms_opt(0, 0, 0).ok_or(())?.and_utc() - chrono::Duration::hours(9),
    ))
}

fn document_filter_identity(
    household_id: uuid::Uuid,
    store: &str,
    source_kind: &str,
    from: Option<chrono::DateTime<chrono::Utc>>,
    to: Option<chrono::DateTime<chrono::Utc>>,
    confirmed: Option<bool>,
) -> String {
    use sha2::{Digest, Sha256};
    let parts = [
        household_id.to_string(),
        store.to_owned(),
        source_kind.to_owned(),
        from.map(|date| date.to_rfc3339()).unwrap_or_default(),
        to.map(|date| date.to_rfc3339()).unwrap_or_default(),
        confirmed.map(|value| value.to_string()).unwrap_or_default(),
    ];
    let hash = Sha256::digest(parts.join("\0").as_bytes());
    hex::encode(hash)
}

fn encode_document_cursor(
    id: uuid::Uuid,
    created_at: chrono::DateTime<chrono::Utc>,
    filter_hash: &str,
) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(format!("{id}|{}|{filter_hash}", created_at.to_rfc3339()))
}

fn decode_document_cursor(
    value: &str,
    expected_filter_hash: &str,
) -> Option<(chrono::DateTime<chrono::Utc>, uuid::Uuid)> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let decoded = URL_SAFE_NO_PAD.decode(value).ok()?;
    let text = std::str::from_utf8(&decoded).ok()?;
    let mut parts = text.split('|');
    let id = uuid::Uuid::parse_str(parts.next()?).ok()?;
    let created_at = chrono::DateTime::parse_from_rfc3339(parts.next()?)
        .ok()?
        .with_timezone(&chrono::Utc);
    if parts.next()? != expected_filter_hash || parts.next().is_some() {
        return None;
    }
    Some((created_at, id))
}

async fn read_document(
    State(state): State<ApiState>,
    Path(raw_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
) -> Response {
    let Ok(document_id) = uuid::Uuid::parse_str(&raw_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    document_representation(&state.pool, principal.member_id, document_id, false).await
}

async fn document_representation(
    pool: &PgPool,
    member_id: uuid::Uuid,
    document_id: uuid::Uuid,
    duplicate: bool,
) -> Response {
    let mut pooled = match pool.get().await {
        Ok(pooled) => pooled,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let document = load_document_header(&mut pooled, member_id, document_id).await;
    let (household_id, sha256, mime_type, source_kind, name, created_at) = match document {
        Ok(Some(document)) => document,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    // 一覧と単一取得でJSONの形がずれないよう、関連情報は一覧と同じバッチ処理から取り出す。
    let batch = match load_document_list_batch(&mut pooled, household_id, &[document_id]).await {
        Ok(batch) => batch,
        Err(error) => {
            tracing::error!(error = ?error, "Document relationships lookup failed");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let has_evidence = batch.evidence_doc_ids.contains(&document_id);
    let confirmations = batch
        .confirmations_by_doc
        .get(&document_id)
        .cloned()
        .unwrap_or_default();
    let attachments = batch
        .attachments_by_doc
        .get(&document_id)
        .cloned()
        .unwrap_or_default();
    let attachment_parent = batch.parent_by_doc.get(&document_id).cloned();
    let mut document = json!({
        "id": document_id,
        "householdId": household_id,
        "name": name,
        "sha256": sha256,
        "mimeType": mime_type,
        "sourceKind": source_kind,
        "createdAt": created_at,
        "confirmations": confirmations,
        "hasEvidence": has_evidence,
        "attachments": attachments,
        "attachmentParent": attachment_parent
    });
    if duplicate {
        document["duplicate"] = json!(true);
    }
    Json(document).into_response()
}

async fn load_document_header(
    conn: &mut diesel_async::AsyncPgConnection,
    member_id: uuid::Uuid,
    document_id: uuid::Uuid,
) -> Result<
    Option<(
        uuid::Uuid,
        String,
        String,
        String,
        String,
        chrono::DateTime<chrono::Utc>,
    )>,
    diesel::result::Error,
> {
    use horse_postgres_common::schema::public::{household_members, source_documents};
    source_documents::table
        .inner_join(
            household_members::table
                .on(household_members::household_id.eq(source_documents::household_id)),
        )
        .filter(source_documents::id.eq(document_id))
        .filter(household_members::member_id.eq(member_id))
        .filter(household_members::left_at.is_null())
        .select((
            source_documents::household_id,
            source_documents::sha256,
            source_documents::mime_type,
            source_documents::source_kind,
            source_documents::original_filename,
            source_documents::created_at,
        ))
        .first::<(
            uuid::Uuid,
            String,
            String,
            String,
            String,
            chrono::DateTime<chrono::Utc>,
        )>(conn)
        .await
        .optional()
}

async fn delete_document(
    State(state): State<ApiState>,
    Path(raw_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
) -> Response {
    let Some(store) = &state.config.object_store else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Ok(document_id) = uuid::Uuid::parse_str(&raw_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    use horse_postgres_common::schema::public::{
        evidence_links, household_members, source_confirmations, source_document_attachments,
        source_documents,
    };
    let mut pooled = match state.pool.get().await {
        Ok(pooled) => pooled,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let pending = (*pooled)
        .transaction::<(String, Option<String>), diesel::result::Error, _>(async |conn| {
            let document = source_documents::table
                .filter(source_documents::id.eq(document_id))
                // 所属を確認する前に他世帯の行をロックしないよう、取得条件自体にメンバーシップを含める。
                .filter(diesel::dsl::exists(
                    household_members::table
                        .filter(household_members::household_id.eq(source_documents::household_id))
                        .filter(household_members::member_id.eq(principal.member_id))
                        .filter(household_members::left_at.is_null()),
                ))
                .for_update()
                .select((
                    source_documents::household_id,
                    source_documents::object_key,
                    source_documents::analysis_object_key,
                    source_documents::metadata,
                ))
                .first::<(uuid::Uuid, String, Option<String>, Value)>(conn)
                .await?;
            let household_id = document.0;
            let has_evidence = diesel::select(diesel::dsl::exists(
                evidence_links::table
                    .filter(evidence_links::household_id.eq(household_id))
                    .filter(evidence_links::source_document_id.eq(document_id)),
            ))
            .get_result::<bool>(conn)
            .await?;
            let has_confirmation = diesel::select(diesel::dsl::exists(
                source_confirmations::table
                    .filter(source_confirmations::household_id.eq(household_id))
                    .filter(source_confirmations::source_document_id.eq(document_id)),
            ))
            .get_result::<bool>(conn)
            .await?;
            let has_attachments = diesel::select(diesel::dsl::exists(
                source_document_attachments::table.filter(
                    source_document_attachments::parent_document_id
                        .eq(document_id)
                        .or(source_document_attachments::child_document_id.eq(document_id)),
                ),
            ))
            .get_result::<bool>(conn)
            .await?;
            if has_evidence || has_confirmation || has_attachments {
                return Err(diesel::result::Error::RollbackTransaction);
            }
            let deleted = diesel::delete(
                source_documents::table.filter(source_documents::id.eq(document_id)),
            )
            .execute(conn)
            .await?;
            if deleted != 1 {
                return Err(diesel::result::Error::NotFound);
            }
            Ok((document.1, document.2))
        })
        .await;
    let (object_key, analysis_key) = match pending {
        Ok(keys) => keys,
        Err(diesel::result::Error::NotFound) => return StatusCode::NOT_FOUND.into_response(),
        Err(diesel::result::Error::RollbackTransaction) => {
            return (StatusCode::CONFLICT, "document cannot be deleted").into_response();
        }
        Err(error) => {
            tracing::error!(error = ?error, "Document deletion failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    drop(pooled);
    let mut keys = vec![object_key];
    if let Some(key) = analysis_key
        && !keys.contains(&key)
    {
        keys.push(key);
    }
    for key in keys.iter().filter(|key| {
        !key.starts_with(evidence_postgres::observation_ingestion::INLINE_OBJECT_PREFIX)
    }) {
        let mut connection = match state.pool.get().await {
            Ok(connection) => connection,
            Err(error) => {
                tracing::warn!(error = ?error, key, "Document object reference check skipped after DB delete");
                continue;
            }
        };
        let referenced = source_documents::table
            .filter(
                source_documents::object_key
                    .eq(key)
                    .or(source_documents::analysis_object_key.eq(Some(key.as_str()))),
            )
            .select(source_documents::id)
            .first::<uuid::Uuid>(&mut *connection)
            .await
            .optional();
        drop(connection);
        match referenced {
            Ok(Some(_)) => continue,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(error = ?error, key, "Document object reference lookup failed after DB delete");
                continue;
            }
        }
        if let Err(error) = store.delete(key).await {
            tracing::warn!(error = ?error, key, "Document object deletion failed after DB delete");
        }
    }
    StatusCode::NO_CONTENT.into_response()
}

fn decode_household_id(value: &str) -> Option<uuid::Uuid> {
    horse_graphql_api::node_id::decode(value, horse_graphql_api::node_id::NodeKind::Household).ok()
}

/// householdIdを取り出す。
/// 欠落や形式不正はクライアントの入力不備なので400とし、存在しない世帯の404と区別する。
fn parse_household_id(value: Option<&str>) -> Result<uuid::Uuid, (StatusCode, &'static str)> {
    value
        .and_then(decode_household_id)
        .ok_or((StatusCode::BAD_REQUEST, "invalid household id"))
}

fn document_mime(filename: &str, declared: &str, data: &[u8]) -> Option<&'static str> {
    let lower = filename.to_ascii_lowercase();
    if declared == "message/rfc822"
        && (lower.ends_with(".eml") || lower.ends_with(".rfc822"))
        && !data.contains(&0)
    {
        Some("message/rfc822")
    } else if declared == "text/csv" && lower.ends_with(".csv") && !data.contains(&0) {
        Some("text/csv")
    } else if data.starts_with(b"%PDF-")
        && (declared == "application/pdf" || lower.ends_with(".pdf"))
    {
        Some("application/pdf")
    } else if data.starts_with(&[0xff, 0xd8, 0xff])
        && (declared == "image/jpeg" || lower.ends_with(".jpg") || lower.ends_with(".jpeg"))
    {
        Some("image/jpeg")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n")
        && (declared == "image/png" || lower.ends_with(".png"))
    {
        Some("image/png")
    } else if data.len() > 12
        && &data[..4] == b"RIFF"
        && &data[8..12] == b"WEBP"
        && (declared == "image/webp" || lower.ends_with(".webp"))
    {
        Some("image/webp")
    } else {
        None
    }
}

async fn document_content(
    State(state): State<ApiState>,
    Path(raw_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
) -> Response {
    let Ok(document_id) = uuid::Uuid::parse_str(&raw_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    use horse_postgres_common::schema::public::{household_members, source_documents};
    let mut pooled = match state.pool.get().await {
        Ok(pooled) => pooled,
        Err(error) => {
            tracing::error!(error = ?error, "Document database connection unavailable");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let document = source_documents::table
        .inner_join(
            household_members::table
                .on(household_members::household_id.eq(source_documents::household_id)),
        )
        .filter(source_documents::id.eq(document_id))
        .filter(household_members::member_id.eq(principal.member_id))
        .filter(household_members::left_at.is_null())
        .select((
            source_documents::object_key,
            source_documents::mime_type,
            source_documents::metadata,
        ))
        .first::<(String, String, Value)>(&mut *pooled)
        .await;
    let (object_key, mime_type, metadata) = match document {
        Ok(document) => document,
        Err(diesel::result::Error::NotFound) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::error!(error = ?error, "Document content lookup failed");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    drop(pooled);
    if object_key.starts_with(evidence_postgres::observation_ingestion::INLINE_OBJECT_PREFIX) {
        return match metadata.get("inlineText").and_then(Value::as_str) {
            Some(text) => build_document_content_response(text.as_bytes().to_vec(), "text/plain"),
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    let Some(store) = &state.config.object_store else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match store.get(&object_key, &mime_type).await {
        Ok(document) => build_document_content_response(document.data, &document.mime_type),
        Err(error) => {
            tracing::error!(error = ?error, "Document content storage read failed");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

fn build_document_content_response(data: Vec<u8>, mime_type: &str) -> Response {
    let (content_type, disposition) = match mime_type {
        "image/jpeg" | "image/png" | "image/webp" | "application/pdf" => (mime_type, "inline"),
        "text/csv" | "message/rfc822" => (mime_type, "attachment"),
        "text/plain" => ("text/plain; charset=utf-8", "inline"),
        _ => ("application/octet-stream", "attachment"),
    };
    let mut response = Response::new(axum::body::Body::from(data));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(content_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static(disposition),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        header::HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    response.headers_mut().insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    response
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DocumentMemoInput {
    expected_revision: i32,
    text: String,
}

async fn update_document_memo(
    State(state): State<ApiState>,
    Path(document_id): Path<uuid::Uuid>,
    SessionPrincipal(principal): SessionPrincipal,
    body: Result<Json<DocumentMemoInput>, axum::extract::rejection::JsonRejection>,
) -> Response {
    use evidence_postgres::document_memos::{Actor, Error, Update, update};

    let Ok(Json(body)) = body else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let result = update(
        &state.pool,
        None,
        Actor {
            member_id: principal.member_id,
            subject: &principal.subject,
        },
        vec![Update {
            document_id,
            expected_revision: body.expected_revision,
            text: body.text,
        }],
    )
    .await;
    match result {
        Ok(mut memos) => match memos.remove(&document_id) {
            Some(memo) => Json(memo.json()).into_response(),
            None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        Err(Error::Invalid) => StatusCode::BAD_REQUEST.into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(error) => {
            tracing::warn!(?error, "Evidence memo update failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdatePurchaseEvidenceRationale {
    expected_revision: i32,
    text: String,
}

async fn update_purchase_evidence_rationale(
    State(state): State<ApiState>,
    Path((raw_purchase_id, link_id)): Path<(String, uuid::Uuid)>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<UpdatePurchaseEvidenceRationale>,
) -> Response {
    use evidence_postgres::link_rationales::{Error, update};

    let Some(purchase_id) = decode_relay_uuid(&raw_purchase_id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let result = update(
        &state.pool,
        purchase_id,
        link_id,
        principal.member_id,
        input.expected_revision,
        input.text,
    )
    .await;
    let response = match result {
        Ok(rationale) => Json(rationale.json()).into_response(),
        Err(Error::Invalid) => StatusCode::BAD_REQUEST.into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(error) => {
            tracing::warn!(?error, "Evidence rationale update failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    };
    ([(header::CACHE_CONTROL, "private, no-store")], response).into_response()
}

async fn read_purchase_evidence(
    State(state): State<ApiState>,
    Path(raw_purchase_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&raw_purchase_id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    purchase_evidence_representation(&state.pool, principal.member_id, purchase_id).await
}

async fn purchase_evidence_representation(
    pool: &PgPool,
    member_id: uuid::Uuid,
    purchase_id: uuid::Uuid,
) -> Response {
    use horse_postgres_common::schema::public::{
        evidence_links, household_members, purchases, source_documents,
    };
    let mut pooled = match pool.get().await {
        Ok(pooled) => pooled,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let household_id = purchases::table
        .inner_join(
            household_members::table
                .on(household_members::household_id.eq(purchases::household_id)),
        )
        .filter(purchases::id.eq(purchase_id))
        .filter(household_members::member_id.eq(member_id))
        .filter(household_members::left_at.is_null())
        .select(purchases::household_id)
        .first::<uuid::Uuid>(&mut *pooled)
        .await;
    let household_id = match household_id {
        Ok(id) => id,
        Err(diesel::result::Error::NotFound) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let rows = evidence_links::table
        .inner_join(
            source_documents::table.on(source_documents::id
                .eq(evidence_links::source_document_id)
                .and(source_documents::household_id.eq(evidence_links::household_id))),
        )
        .inner_join(
            household_members::table
                .on(household_members::household_id.eq(evidence_links::household_id)),
        )
        .filter(evidence_links::household_id.eq(household_id))
        .filter(household_members::member_id.eq(member_id))
        .filter(household_members::left_at.is_null())
        .filter(evidence_links::entity_kind.eq("purchase"))
        .filter(evidence_links::entity_id.eq(purchase_id))
        .order_by(evidence_links::created_at.asc())
        .then_order_by(evidence_links::source_document_id.asc())
        .then_order_by(evidence_links::item_id.asc())
        .select((
            source_documents::id,
            evidence_links::item_id,
            source_documents::source_kind,
            source_documents::mime_type,
            source_documents::sha256,
            source_documents::original_filename,
            source_documents::object_key,
            source_documents::metadata,
            evidence_links::evidence_region,
            evidence_links::observation,
            evidence_links::created_at,
            evidence_links::id,
        ))
        .load::<(
            uuid::Uuid,
            Option<uuid::Uuid>,
            String,
            String,
            String,
            String,
            String,
            Value,
            Option<Value>,
            Value,
            chrono::DateTime<chrono::Utc>,
            uuid::Uuid,
        )>(&mut *pooled)
        .await;
    match rows {
        Ok(rows) => {
            let document_ids = rows.iter().map(|row| row.0).collect::<Vec<_>>();
            let memos = match evidence_postgres::document_memos::read(
                &mut pooled,
                household_id,
                member_id,
                &document_ids,
            )
            .await
            {
                Ok(memos) => memos,
                Err(error) => {
                    tracing::warn!(?error, "Evidence memo lookup failed");
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            };
            let link_ids = rows.iter().map(|row| row.11).collect::<Vec<_>>();
            let rationales = match evidence_postgres::link_rationales::read(
                &mut pooled,
                household_id,
                member_id,
                &link_ids,
            )
            .await
            {
                Ok(rationales) => rationales,
                Err(error) => {
                    tracing::warn!(?error, "Evidence rationale lookup failed");
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            };
            let evidence = rows
                .into_iter()
                .map(
                    |(
                        document_id,
                        item_id,
                        source_kind,
                        mime_type,
                        sha256,
                        filename,
                        object_key,
                        metadata,
                        region,
                        observation,
                        created_at,
                        link_id,
                    )| {
                        let mut transform = json!([1, 0, 0, 0, 1, 0, 0, 0, 1]);
                        if let Some(stored) = observation.get("transform") {
                            transform = stored.clone();
                        }
                        json!({
                            "documentId": document_id,
                            "linkId": link_id,
                            "rationale": rationales.get(&link_id).map(evidence_postgres::link_rationales::Rationale::json),
                            "memo": memos.get(&document_id).map(evidence_postgres::document_memos::Memo::json),
                            "itemId": item_id.map(|id| encode_relay_uuid("PurchaseItem", id)),
                            "sourceKind": source_kind,
                            "mimeType": mime_type,
                            "sha256": sha256,
                            "filename": filename,
                            "inline": inline_purchase_evidence(&object_key, &metadata),
                            "region": region,
                            "transform": transform,
                            "observation": observation,
                            "createdAt": created_at
                        })
                    },
                )
                .collect::<Vec<_>>();
            (
                [(header::CACHE_CONTROL, "private, no-store")],
                Json(json!({"evidence": evidence})),
            )
                .into_response()
        }
        Err(error) => {
            tracing::error!(error = ?error, "Purchase evidence lookup failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

fn inline_purchase_evidence(object_key: &str, metadata: &Value) -> Option<Value> {
    if !object_key.starts_with(evidence_postgres::observation_ingestion::INLINE_OBJECT_PREFIX) {
        return None;
    }
    let kind = metadata.get("source")?.get("kind")?.as_str()?;
    if !matches!(
        kind,
        "text" | "url" | "external_reference" | "personal_statement"
    ) {
        return None;
    }
    Some(json!({
        "kind": kind,
        "text": metadata.get("inlineText")?.as_str()?,
    }))
}

fn decode_relay_uuid(value: &str, expected_type: &str) -> Option<uuid::Uuid> {
    horse_graphql_api::node_id::decode_str(value, expected_type).ok()
}

fn encode_relay_uuid(type_name: &str, id: uuid::Uuid) -> String {
    horse_graphql_api::node_id::encode_str(type_name, id).0
}

/// JSONの任意文字列フィールドを読む。
/// 数値などの非文字列を未指定として扱うと、IDを落としたまま紐付けが成立してしまうためエラーにする。
fn optional_string_field<'a>(value: &'a Value, field: &str) -> Result<Option<&'a str>, ()> {
    match value.get(field) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(()),
    }
}

async fn confirm_document_evidence(
    State(state): State<ApiState>,
    Path(raw_document_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<Value>,
) -> Response {
    let Some(document_id) = uuid::Uuid::parse_str(&raw_document_id).ok() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(source_reference) = optional_string_field(&input, "sourceReference") else {
        return (StatusCode::BAD_REQUEST, "invalid evidence confirmation").into_response();
    };
    let Ok(item_id) = optional_string_field(&input, "itemId") else {
        return (StatusCode::BAD_REQUEST, "invalid evidence confirmation").into_response();
    };
    if source_reference.is_some_and(|reference| reference.len() > 256)
        || item_id.is_some_and(|id| decode_relay_uuid(id, "PurchaseItem").is_none())
        || input.get("observationJobId").is_some()
        || input.get("sourceItemIndex").is_some()
    {
        return (StatusCode::BAD_REQUEST, "invalid evidence confirmation").into_response();
    }
    let source = json!({
        "documentId": document_id,
        "sourceReference": source_reference.unwrap_or_default(),
        "itemId": item_id
    });
    let purchase_id = input
        .get("purchaseId")
        .and_then(Value::as_str)
        .and_then(|value| decode_relay_uuid(value, "Purchase"));
    let Some(purchase_id) = purchase_id else {
        return (StatusCode::BAD_REQUEST, "invalid evidence confirmation").into_response();
    };
    confirm_purchase_sources(&state, purchase_id, principal.member_id, vec![source]).await
}

#[derive(Clone)]
struct ReconciliationObservation {
    document_id: uuid::Uuid,
    source_reference: String,
    hash: String,
    source_kind: String,
    transaction_kind: String,
    order_id: String,
    transaction_id: String,
    merchant: String,
    occurred_at: Option<chrono::DateTime<chrono::Utc>>,
    amount: i64,
    // 金額がNULLの観測は近傍検索で任意の候補に一致し得るため、0円と区別できるようにする。
    amount_missing: bool,
    card_last4: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ReconciliationMatch {
    document_id: uuid::Uuid,
    source_reference: String,
    state: String,
    reasons: Vec<String>,
    #[serde(skip)]
    rank: (u8, u8, i64),
}

const RECONCILIATION_CANDIDATE_LIMIT: i64 = 500;
const RECONCILIATION_MATCH_LIMIT: usize = 20;

async fn document_matches(
    State(state): State<ApiState>,
    Path(raw_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let Ok(document_id) = uuid::Uuid::parse_str(&raw_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    use horse_postgres_common::schema::public::{
        household_members, source_documents, source_observations,
    };
    let mut pooled = match state.pool.get().await {
        Ok(pooled) => pooled,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let household_id = source_documents::table
        .inner_join(
            household_members::table
                .on(household_members::household_id.eq(source_documents::household_id)),
        )
        .filter(source_documents::id.eq(document_id))
        .filter(household_members::member_id.eq(principal.member_id))
        .filter(household_members::left_at.is_null())
        .select(source_documents::household_id)
        .first::<uuid::Uuid>(&mut *pooled)
        .await;
    let household_id = match household_id {
        Ok(id) => id,
        Err(diesel::result::Error::NotFound) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let mut incoming_query = source_observations::table
        .filter(source_observations::household_id.eq(household_id))
        .filter(source_observations::source_document_id.eq(document_id))
        .into_boxed();
    if let Some(source_reference) = query.get("sourceReference") {
        incoming_query =
            incoming_query.filter(source_observations::source_reference.eq(source_reference));
    }
    let incoming_rows = incoming_query
        .order_by(source_observations::source_reference.asc())
        .limit(101)
        .select((
            source_observations::source_document_id,
            source_observations::source_reference,
            source_observations::source_hash,
            source_observations::source_kind,
            source_observations::transaction_kind,
            source_observations::external_order_id,
            source_observations::external_transaction_id,
            source_observations::merchant,
            source_observations::occurred_at,
            source_observations::amount_yen,
            source_observations::card_last4,
        ))
        .load::<(
            uuid::Uuid,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            Option<chrono::DateTime<chrono::Utc>>,
            Option<i64>,
            String,
        )>(&mut *pooled)
        .await;
    let incoming_rows = match incoming_rows {
        Ok(rows) => rows,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let mut truncated = incoming_rows.len() > 100;
    let incoming = incoming_rows
        .into_iter()
        .take(100)
        .map(reconciliation_observation)
        .collect::<Vec<_>>();
    if incoming.is_empty() {
        return Json(json!({"observations": [], "truncated": truncated})).into_response();
    }
    let observations = incoming
        .iter()
        .map(|candidate| json!({"sourceReference": candidate.source_reference, "matches": []}))
        .collect::<Vec<_>>();
    let mut observations = observations;
    let (candidate_rows, candidates_truncated) = match reconciliation_candidate_rows(
        &mut pooled,
        household_id,
        document_id,
        &incoming,
    )
    .await
    {
        Ok(value) => value,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    truncated |= candidates_truncated;
    for ((candidate, result), candidate_rows) in
        incoming.iter().zip(&mut observations).zip(candidate_rows)
    {
        let (mut matches, matches_truncated) = rank_reconciliation_candidates(
            candidate,
            candidate_rows,
            RECONCILIATION_CANDIDATE_LIMIT as usize,
        );
        truncated |= matches_truncated;
        if matches.len() > RECONCILIATION_MATCH_LIMIT {
            matches.truncate(RECONCILIATION_MATCH_LIMIT);
            truncated = true;
        }
        result["matches"] = json!(matches);
    }
    Json(json!({"observations": observations, "truncated": truncated})).into_response()
}

async fn reconciliation_candidate_rows(
    connection: &mut diesel_async::AsyncPgConnection,
    household_id: uuid::Uuid,
    document_id: uuid::Uuid,
    incoming: &[ReconciliationObservation],
) -> Result<(Vec<Vec<ReconciliationObservation>>, bool), diesel::result::Error> {
    use horse_postgres_common::schema::public::source_observations;
    // 候補ごとに同じ種類のクエリを繰り返すと観測数とクエリ数が比例するため、
    // 全候補が参照しうる観測をまとめて読み込み、各候補への割り当てはメモリ上で行う。
    let exact_hashes = incoming
        .iter()
        .filter(|candidate| !candidate.hash.is_empty())
        .map(|candidate| candidate.hash.clone())
        .collect::<Vec<_>>();
    let exact_order_ids = incoming
        .iter()
        .filter(|candidate| !candidate.order_id.is_empty())
        .map(|candidate| candidate.order_id.clone())
        .collect::<Vec<_>>();
    let exact_transaction_ids = incoming
        .iter()
        .filter(|candidate| !candidate.transaction_id.is_empty())
        .map(|candidate| candidate.transaction_id.clone())
        .collect::<Vec<_>>();
    let exact_rows = if exact_hashes.is_empty()
        && exact_order_ids.is_empty()
        && exact_transaction_ids.is_empty()
    {
        Vec::new()
    } else {
        source_observations::table
            .filter(source_observations::household_id.eq(household_id))
            .filter(source_observations::source_document_id.ne(document_id))
            .filter(
                source_observations::source_hash
                    .eq_any(&exact_hashes)
                    .or(source_observations::external_order_id.eq_any(&exact_order_ids))
                    .or(source_observations::external_transaction_id
                        .eq_any(&exact_transaction_ids)),
            )
            .select((
                source_observations::source_document_id,
                source_observations::source_reference,
                source_observations::source_hash,
                source_observations::source_kind,
                source_observations::transaction_kind,
                source_observations::external_order_id,
                source_observations::external_transaction_id,
                source_observations::merchant,
                source_observations::occurred_at,
                source_observations::amount_yen,
                source_observations::card_last4,
            ))
            .load::<ReconciliationObservationRow>(&mut *connection)
            .await?
            .into_iter()
            .map(reconciliation_observation)
            .collect::<Vec<_>>()
    };
    let nearby_amounts = incoming
        .iter()
        .filter(|candidate| !normalize_reconciliation_merchant(&candidate.merchant).is_empty())
        .flat_map(|candidate| {
            let opposite = candidate.amount.checked_neg().unwrap_or(candidate.amount);
            [candidate.amount, opposite]
        })
        .collect::<Vec<_>>();
    let nearby_times = incoming
        .iter()
        .filter(|candidate| !normalize_reconciliation_merchant(&candidate.merchant).is_empty())
        .filter_map(|candidate| candidate.occurred_at)
        .collect::<Vec<_>>();
    let nearby_rows = if nearby_times.is_empty() {
        Vec::new()
    } else {
        // 候補ごとの時間窓は異なるため、全候補の窓を含む範囲と金額の集合で先に絞り、
        // 各候補の厳密な条件はメモリ上で適用する。
        let earliest =
            *nearby_times.iter().min().expect("times is not empty") - chrono::Duration::hours(73);
        let latest =
            *nearby_times.iter().max().expect("times is not empty") + chrono::Duration::hours(73);
        source_observations::table
            .filter(source_observations::household_id.eq(household_id))
            .filter(source_observations::source_document_id.ne(document_id))
            .filter(
                source_observations::amount_yen
                    .eq_any(&nearby_amounts)
                    .or(source_observations::amount_yen.is_null()),
            )
            .filter(source_observations::occurred_at.gt(earliest))
            .filter(source_observations::occurred_at.lt(latest))
            .select((
                source_observations::source_document_id,
                source_observations::source_reference,
                source_observations::source_hash,
                source_observations::source_kind,
                source_observations::transaction_kind,
                source_observations::external_order_id,
                source_observations::external_transaction_id,
                source_observations::merchant,
                source_observations::occurred_at,
                source_observations::amount_yen,
                source_observations::card_last4,
            ))
            .load::<ReconciliationObservationRow>(&mut *connection)
            .await?
            .into_iter()
            .map(reconciliation_observation)
            .collect::<Vec<_>>()
    };
    let mut truncated = false;
    let mut candidates = Vec::with_capacity(incoming.len());
    for candidate in incoming {
        let mut rows = Vec::new();
        let mut keys = std::collections::HashSet::new();
        let (exact, exact_truncated) = exact_reconciliation_rows(
            candidate,
            &exact_rows,
            RECONCILIATION_CANDIDATE_LIMIT as usize,
        );
        truncated |= exact_truncated;
        for row in exact {
            if keys.insert((row.document_id, row.source_reference.clone())) {
                rows.push(row);
            }
        }
        let (nearby, nearby_truncated) = nearby_reconciliation_rows(
            candidate,
            &nearby_rows,
            RECONCILIATION_CANDIDATE_LIMIT as usize,
        );
        truncated |= nearby_truncated;
        for row in nearby {
            if keys.insert((row.document_id, row.source_reference.clone())) {
                rows.push(row);
            }
        }
        candidates.push(rows);
    }
    Ok((candidates, truncated))
}

type ReconciliationObservationRow = (
    uuid::Uuid,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<i64>,
    String,
);

fn reconciliation_observation(row: ReconciliationObservationRow) -> ReconciliationObservation {
    let (
        document_id,
        source_reference,
        hash,
        source_kind,
        transaction_kind,
        order_id,
        transaction_id,
        merchant,
        occurred_at,
        amount,
        card_last4,
    ) = row;
    ReconciliationObservation {
        document_id,
        source_reference,
        hash,
        source_kind,
        transaction_kind,
        order_id,
        transaction_id,
        merchant,
        occurred_at,
        amount: amount.unwrap_or_default(),
        amount_missing: amount.is_none(),
        card_last4,
    }
}

fn reconcile_observation(
    incoming: &ReconciliationObservation,
    existing: &[ReconciliationObservation],
) -> Vec<ReconciliationMatch> {
    let mut matches = Vec::new();
    for old in existing {
        if incoming.document_id == old.document_id {
            continue;
        }
        let mut candidate = ReconciliationMatch {
            document_id: old.document_id,
            source_reference: old.source_reference.clone(),
            state: "POSSIBLE".to_owned(),
            reasons: Vec::new(),
            rank: (0, 0, 0),
        };
        if !incoming.hash.is_empty() && incoming.hash == old.hash {
            candidate.state = "DUPLICATE".to_owned();
            candidate.reasons.push("同じ原本".to_owned());
            candidate.rank = (5, 0, 0);
            matches.push(candidate);
            continue;
        }
        if !reconcilable_pair(incoming, old) {
            continue;
        }
        let order_match = !incoming.order_id.is_empty() && incoming.order_id == old.order_id;
        let transaction_id_match = !incoming.transaction_id.is_empty()
            && incoming.transaction_id == old.transaction_id
            && incoming.source_kind != old.source_kind;
        let amount_match = reconciliation_amounts_equal(incoming, old);
        let incoming_merchant = normalize_reconciliation_merchant(&incoming.merchant);
        let old_merchant = normalize_reconciliation_merchant(&old.merchant);
        let merchant_match = !incoming_merchant.is_empty() && incoming_merchant == old_merchant;
        let merchant_conflict =
            !incoming_merchant.is_empty() && !old_merchant.is_empty() && !merchant_match;
        let card_conflict = !incoming.card_last4.is_empty()
            && !old.card_last4.is_empty()
            && incoming.card_last4 != old.card_last4;
        let near = incoming
            .occurred_at
            .zip(old.occurred_at)
            .is_some_and(|(left, right)| reconciliation_times_are_near(left, right));
        let card_match = !incoming.card_last4.is_empty() && incoming.card_last4 == old.card_last4;
        if order_match {
            candidate.reasons.push("同じ注文番号".to_owned());
            if !amount_match {
                candidate
                    .reasons
                    .push("分割発送・分割決済または金額相違".to_owned());
            }
        } else if transaction_id_match {
            candidate.reasons.push("同じ取引ID".to_owned());
            if !amount_match {
                candidate.state = "CONFLICT".to_owned();
                candidate.reasons.push("金額相違".to_owned());
            }
            if merchant_conflict {
                candidate.state = "CONFLICT".to_owned();
            }
            if card_conflict {
                candidate.state = "CONFLICT".to_owned();
            }
        } else if !amount_match || !merchant_match || !near {
            continue;
        }
        if amount_match {
            candidate.reasons.push("金額一致".to_owned());
        }
        if merchant_match {
            candidate.reasons.push("店舗一致".to_owned());
        }
        if merchant_conflict {
            candidate.reasons.push("店舗名相違".to_owned());
        }
        if near {
            candidate.reasons.push("購入日時が近い".to_owned());
        }
        if card_match {
            candidate.reasons.push("カード末尾一致".to_owned());
        }
        if !incoming.card_last4.is_empty() && !old.card_last4.is_empty() && !card_match {
            candidate.state = "CONFLICT".to_owned();
            candidate.reasons.push("カード末尾相違".to_owned());
        }
        candidate.rank = reconciliation_match_rank(&candidate, incoming, old);
        matches.push(candidate);
    }
    matches
}

fn reconciliation_times_are_near(
    left: chrono::DateTime<chrono::Utc>,
    right: chrono::DateTime<chrono::Utc>,
) -> bool {
    left.signed_duration_since(right).num_hours().abs() <= 72
}

fn cap_reconciliation_candidates<T>(rows: Vec<T>, limit: usize) -> (Vec<T>, bool) {
    let truncated = rows.len() > limit;
    (rows.into_iter().take(limit).collect(), truncated)
}

fn exact_reconciliation_rows(
    candidate: &ReconciliationObservation,
    rows: &[ReconciliationObservation],
    limit: usize,
) -> (Vec<ReconciliationObservation>, bool) {
    if candidate.hash.is_empty()
        && candidate.order_id.is_empty()
        && candidate.transaction_id.is_empty()
    {
        return (Vec::new(), false);
    }
    let mut matched = rows
        .iter()
        .filter(|row| {
            (!candidate.hash.is_empty() && row.hash == candidate.hash)
                || (!candidate.order_id.is_empty() && row.order_id == candidate.order_id)
                || (!candidate.transaction_id.is_empty()
                    && row.transaction_id == candidate.transaction_id)
        })
        .cloned()
        .collect::<Vec<_>>();
    // 一括取得では候補ごとのSQL順序とLIMITを適用できないため、同じ優先順位をメモリ上で再現する。
    matched.sort_by(|left, right| {
        exact_match_rank(candidate, right).cmp(&exact_match_rank(candidate, left))
    });
    cap_reconciliation_candidates(matched, limit)
}

fn exact_match_rank(
    candidate: &ReconciliationObservation,
    row: &ReconciliationObservation,
) -> (bool, bool, bool) {
    (
        row.hash == candidate.hash,
        row.order_id == candidate.order_id,
        row.transaction_id == candidate.transaction_id,
    )
}

fn nearby_reconciliation_rows(
    candidate: &ReconciliationObservation,
    rows: &[ReconciliationObservation],
    limit: usize,
) -> (Vec<ReconciliationObservation>, bool) {
    let Some(occurred_at) = candidate.occurred_at else {
        return (Vec::new(), false);
    };
    if normalize_reconciliation_merchant(&candidate.merchant).is_empty() {
        return (Vec::new(), false);
    }
    let lower = occurred_at - chrono::Duration::hours(73);
    let upper = occurred_at + chrono::Duration::hours(73);
    let opposite_amount = candidate.amount.checked_neg().unwrap_or(candidate.amount);
    let mut future = Vec::new();
    let mut past = Vec::new();
    for row in rows {
        let Some(row_time) = row.occurred_at else {
            continue;
        };
        if !row.amount_missing && row.amount != candidate.amount && row.amount != opposite_amount {
            continue;
        }
        if row_time <= lower || row_time >= upper {
            continue;
        }
        if row_time >= occurred_at {
            future.push(row.clone());
        } else {
            past.push(row.clone());
        }
    }
    future.sort_by(|left, right| {
        nearby_match_rank(candidate, right)
            .cmp(&nearby_match_rank(candidate, left))
            .then_with(|| left.occurred_at.cmp(&right.occurred_at))
    });
    past.sort_by(|left, right| {
        nearby_match_rank(candidate, right)
            .cmp(&nearby_match_rank(candidate, left))
            .then_with(|| right.occurred_at.cmp(&left.occurred_at))
    });
    let (mut future, future_truncated) = cap_reconciliation_candidates(future, limit);
    let (past, past_truncated) = cap_reconciliation_candidates(past, limit);
    future.extend(past);
    (future, future_truncated || past_truncated)
}

fn nearby_match_rank(
    candidate: &ReconciliationObservation,
    row: &ReconciliationObservation,
) -> (bool, bool) {
    (
        row.card_last4 == candidate.card_last4 || row.card_last4.is_empty(),
        row.merchant == candidate.merchant,
    )
}

fn rank_reconciliation_candidates(
    incoming: &ReconciliationObservation,
    candidates: Vec<ReconciliationObservation>,
    limit: usize,
) -> (Vec<ReconciliationMatch>, bool) {
    // 比較のたびに一致判定をやり直すと O(N log N)回の再計算になるため、
    // 各候補のランクと一致結果を1回だけ計算してからソートする(シュワルツ変換)。
    let mut ranked = candidates
        .into_iter()
        .map(|candidate| {
            let matched = reconcile_observation(incoming, std::slice::from_ref(&candidate))
                .into_iter()
                .next();
            let rank = matched
                .as_ref()
                .map(|matched| matched.rank)
                .unwrap_or((0, 0, 0));
            (rank, candidate, matched)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|(left_rank, left, _), (right_rank, right, _)| {
        right_rank
            .cmp(left_rank)
            .then_with(|| left.document_id.cmp(&right.document_id))
            .then_with(|| left.source_reference.cmp(&right.source_reference))
    });
    let truncated = ranked.len() > limit;
    ranked.truncate(limit);
    let matches = ranked
        .into_iter()
        .filter_map(|(_, _, matched)| matched)
        .collect();
    (matches, truncated)
}

fn reconciliation_match_rank(
    candidate: &ReconciliationMatch,
    incoming: &ReconciliationObservation,
    existing: &ReconciliationObservation,
) -> (u8, u8, i64) {
    if candidate.reasons.iter().any(|reason| reason == "同じ原本") {
        (5, 0, 0)
    } else if candidate
        .reasons
        .iter()
        .any(|reason| reason == "同じ注文番号")
    {
        (4, 0, 0)
    } else if candidate
        .reasons
        .iter()
        .any(|reason| reason == "同じ取引ID")
    {
        (3, 0, 0)
    } else if candidate.state == "CONFLICT" {
        (0, 0, 0)
    } else {
        let card_match = candidate
            .reasons
            .iter()
            .any(|reason| reason == "カード末尾一致");
        let distance_seconds = incoming
            .occurred_at
            .zip(existing.occurred_at)
            .map(|(left, right)| left.signed_duration_since(right).num_seconds().abs())
            .unwrap_or(i64::MAX);
        (if card_match { 2 } else { 1 }, 0, -distance_seconds)
    }
}

fn reconcilable_pair(left: &ReconciliationObservation, right: &ReconciliationObservation) -> bool {
    let left_is_bank = left.source_kind == "bank";
    let right_is_bank = right.source_kind == "bank";
    if left_is_bank && right_is_bank {
        return false;
    }
    if left_is_bank {
        (left.transaction_kind == "PURCHASE_PAYMENT"
            && is_purchase_transaction_kind(&right.transaction_kind))
            || (left.transaction_kind == "REFUND" && right.transaction_kind == "REFUND")
    } else if right_is_bank {
        (right.transaction_kind == "PURCHASE_PAYMENT"
            && is_purchase_transaction_kind(&left.transaction_kind))
            || (right.transaction_kind == "REFUND" && left.transaction_kind == "REFUND")
    } else {
        let left_is_purchase = is_purchase_transaction_kind(&left.transaction_kind);
        let right_is_purchase = is_purchase_transaction_kind(&right.transaction_kind);
        let left_is_refund = left.transaction_kind == "REFUND";
        let right_is_refund = right.transaction_kind == "REFUND";
        if left_is_purchase || right_is_purchase || left_is_refund || right_is_refund {
            (left_is_purchase && right_is_purchase) || (left_is_refund && right_is_refund)
        } else {
            true
        }
    }
}

fn is_purchase_transaction_kind(transaction_kind: &str) -> bool {
    matches!(
        transaction_kind,
        "RECEIPT_PURCHASE" | "CARD_PURCHASE" | "PURCHASE_PAYMENT"
    )
}

fn reconciliation_amounts_equal(
    left: &ReconciliationObservation,
    right: &ReconciliationObservation,
) -> bool {
    if left.source_kind == "bank"
        && left.transaction_kind == "PURCHASE_PAYMENT"
        && is_purchase_transaction_kind(&right.transaction_kind)
    {
        return left.amount < 0 && right.amount > 0 && left.amount == -right.amount;
    }
    if right.source_kind == "bank"
        && right.transaction_kind == "PURCHASE_PAYMENT"
        && is_purchase_transaction_kind(&left.transaction_kind)
    {
        return right.amount < 0 && left.amount > 0 && right.amount == -left.amount;
    }
    if left.source_kind == "bank"
        && left.transaction_kind == "REFUND"
        && right.transaction_kind == "REFUND"
    {
        return left.amount > 0 && right.amount < 0 && left.amount == -right.amount;
    }
    if right.source_kind == "bank"
        && right.transaction_kind == "REFUND"
        && left.transaction_kind == "REFUND"
    {
        return right.amount > 0 && left.amount < 0 && right.amount == -left.amount;
    }
    left.amount == right.amount
}

fn normalize_reconciliation_merchant(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn valid_evidence_source(source: &Value) -> bool {
    let Ok(source_reference) = optional_string_field(source, "sourceReference") else {
        return false;
    };
    let Ok(item_id) = optional_string_field(source, "itemId") else {
        return false;
    };
    source
        .get("documentId")
        .and_then(Value::as_str)
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .is_some()
        && source_reference.is_none_or(|reference| reference.len() <= 256)
        && item_id.is_none_or(|id| decode_relay_uuid(id, "PurchaseItem").is_some())
        && source.get("sourceItemIndex").is_none()
        && source.get("observationJobId").is_none()
}

async fn link_purchase_evidence(
    State(state): State<ApiState>,
    Path(raw_purchase_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<Value>,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&raw_purchase_id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(sources) = input.get("sources").and_then(Value::as_array) else {
        return (StatusCode::BAD_REQUEST, "invalid evidence sources").into_response();
    };
    if sources.is_empty() || sources.len() > 100 {
        return (StatusCode::BAD_REQUEST, "invalid evidence sources").into_response();
    }
    if sources.iter().any(|source| !valid_evidence_source(source)) {
        return (StatusCode::BAD_REQUEST, "invalid evidence source").into_response();
    }
    confirm_purchase_sources(&state, purchase_id, principal.member_id, sources.clone()).await
}

async fn confirm_purchase_sources(
    state: &ApiState,
    purchase_id: uuid::Uuid,
    member_id: uuid::Uuid,
    sources: Vec<Value>,
) -> Response {
    use horse_postgres_common::schema::public::{
        evidence_links, household_members, purchase_items, purchases, source_confirmations,
        source_documents, source_observations,
    };
    let mut pooled = match state.pool.get().await {
        Ok(pooled) => pooled,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let result = (*pooled)
        .transaction::<i64, diesel::result::Error, _>(async |conn| {
            let (household_id, revision) = purchases::table
                .filter(purchases::id.eq(purchase_id))
                // 所属を確認する前に他世帯の行をロックしないよう、取得条件自体にメンバーシップを含める。
                .filter(diesel::dsl::exists(
                    household_members::table
                        .filter(household_members::household_id.eq(purchases::household_id))
                        .filter(household_members::member_id.eq(member_id))
                        .filter(household_members::left_at.is_null()),
                ))
                .for_update()
                .select((purchases::household_id, purchases::revision))
                .first::<(uuid::Uuid, i64)>(conn)
                .await?;
            for source in &sources {
                let document_id = source
                    .get("documentId")
                    .and_then(Value::as_str)
                    .and_then(|value| uuid::Uuid::parse_str(value).ok())
                    .ok_or(diesel::result::Error::NotFound)?;
                let source_reference = source
                    .get("sourceReference")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if source_reference.len() > 256 {
                    return Err(diesel::result::Error::RollbackTransaction);
                }
                let source_household = source_documents::table
                    .filter(source_documents::id.eq(document_id))
                    .filter(source_documents::household_id.eq(household_id))
                    .for_key_share()
                    .select(source_documents::household_id)
                    .first::<uuid::Uuid>(conn)
                    .await?;
                if source_household != household_id {
                    return Err(diesel::result::Error::NotFound);
                }
                let item_id = match source.get("itemId").and_then(Value::as_str) {
                    Some(value) => Some(
                        decode_relay_uuid(value, "PurchaseItem")
                            .ok_or(diesel::result::Error::RollbackTransaction)?,
                    ),
                    None => None,
                };
                if let Some(item_id) = item_id {
                    let exists = diesel::select(diesel::dsl::exists(
                        purchase_items::table
                            .filter(purchase_items::id.eq(item_id))
                            .filter(purchase_items::purchase_id.eq(purchase_id))
                            .filter(purchase_items::household_id.eq(household_id)),
                    ))
                    .get_result::<bool>(conn)
                    .await?;
                    if !exists {
                        return Err(diesel::result::Error::NotFound);
                    }
                }
                let observation_id = if source_reference.is_empty() {
                    None
                } else {
                    let matches = source_observations::table
                        .filter(source_observations::household_id.eq(household_id))
                        .filter(source_observations::source_document_id.eq(document_id))
                        .filter(source_observations::source_reference.eq(source_reference))
                        .select(source_observations::id)
                        .limit(2)
                        .for_update()
                        .load::<uuid::Uuid>(conn)
                        .await?;
                    match matches.as_slice() {
                        [] => None,
                        [id] => Some(*id),
                        _ => return Err(diesel::result::Error::RollbackTransaction),
                    }
                };
                let observation = json!({});
                let region: Option<Value> = None;
                let confirmation_id = uuid::Uuid::now_v7();
                diesel::insert_into(source_confirmations::table)
                    .values((
                        source_confirmations::id.eq(confirmation_id),
                        source_confirmations::household_id.eq(household_id),
                        source_confirmations::source_document_id.eq(document_id),
                        source_confirmations::observation_id.eq(observation_id),
                        source_confirmations::source_reference.eq(source_reference),
                        source_confirmations::entity_kind.eq("purchase"),
                        source_confirmations::entity_id.eq(purchase_id),
                        source_confirmations::status.eq("confirmed"),
                        // 有効な紐付けは明細ごとに一意なので再送は競合として無視する。取消後の再紐付けは履歴を残すため別のIDを発行する。
                        source_confirmations::idempotency_key
                            .eq(format!("http-evidence:{confirmation_id}")),
                        source_confirmations::changed_by.eq(member_id),
                        source_confirmations::changed_at.eq(chrono::Utc::now()),
                    ))
                    .on_conflict_do_nothing()
                    .execute(conn)
                    .await?;
                let active_confirmation = source_confirmations::table
                    .filter(source_confirmations::household_id.eq(household_id))
                    .filter(source_confirmations::source_document_id.eq(document_id))
                    .filter(source_confirmations::source_reference.eq(source_reference))
                    .filter(source_confirmations::status.eq("confirmed"))
                    .select((
                        source_confirmations::entity_kind,
                        source_confirmations::entity_id,
                    ))
                    .first::<(String, uuid::Uuid)>(conn)
                    .await
                    .optional()?;
                if active_confirmation
                    .as_ref()
                    .map(|(kind, id)| (kind.as_str(), *id))
                    != Some(("purchase", purchase_id))
                {
                    return Err(diesel::result::Error::RollbackTransaction);
                }
                diesel::insert_into(evidence_links::table)
                    .values((
                        evidence_links::id.eq(uuid::Uuid::now_v7()),
                        evidence_links::household_id.eq(household_id),
                        evidence_links::source_document_id.eq(document_id),
                        evidence_links::observation_id.eq(observation_id),
                        evidence_links::source_reference.eq(source_reference),
                        evidence_links::entity_kind.eq("purchase"),
                        evidence_links::entity_id.eq(purchase_id),
                        evidence_links::item_id.eq(item_id),
                        evidence_links::evidence_region.eq(region),
                        evidence_links::observation.eq(observation),
                        evidence_links::created_by.eq(member_id),
                        evidence_links::created_at.eq(chrono::Utc::now()),
                    ))
                    .on_conflict_do_nothing()
                    .execute(conn)
                    .await?;
            }
            horse_postgres_common::insert_ui_change(
                conn,
                household_id,
                purchase_id,
                revision,
                member_id,
                chrono::Utc::now(),
                evidence_application::evidence_group_linked(sources.len()),
            )
            .await?;
            Ok(revision)
        })
        .await;
    match result {
        Ok(_) => Json(json!({"linked": true, "sourceCount": sources.len()})).into_response(),
        Err(diesel::result::Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(diesel::result::Error::RollbackTransaction) => (
            StatusCode::CONFLICT,
            "evidence source conflicts with an existing link",
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = ?error, "Purchase evidence confirmation failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

type EventRow = (
    i64,
    String,
    uuid::Uuid,
    i64,
    Vec<Option<String>>,
    chrono::DateTime<chrono::Utc>,
);

pub(crate) struct EventsStreamState {
    pool: PgPool,
    household_id: uuid::Uuid,
    member_id: uuid::Uuid,
    session_token_hash: [u8; 32],
    cursor: i64,
    pending: std::collections::VecDeque<EventRow>,
    retry_delay: std::time::Duration,
}

impl EventsStreamState {
    pub(crate) fn new(
        pool: PgPool,
        household_id: uuid::Uuid,
        member_id: uuid::Uuid,
        session_token_hash: [u8; 32],
        cursor: i64,
    ) -> Self {
        Self {
            pool,
            household_id,
            member_id,
            session_token_hash,
            cursor,
            pending: std::collections::VecDeque::new(),
            retry_delay: std::time::Duration::from_secs(1),
        }
    }

    #[cfg(test)]
    pub(crate) fn retry_delay(&self) -> std::time::Duration {
        self.retry_delay
    }

    fn reset_retry_delay(&mut self) {
        self.retry_delay = std::time::Duration::from_secs(1);
    }

    fn take_retry_delay(&mut self) -> std::time::Duration {
        let delay = self.retry_delay;
        // 一時的なDB障害で全接続が同じ間隔で再試行すると負荷が集中するため、上限付きで間隔を広げる。
        self.retry_delay = (self.retry_delay * 2).min(std::time::Duration::from_secs(5));
        delay
    }

    pub(crate) async fn next_event(&mut self) -> Option<Result<Event, Infallible>> {
        if self.pending.is_empty() {
            let pool = self.pool.clone();
            match pool.get().await {
                Ok(mut connection) => {
                    let events = load_event_batch(
                        &mut connection,
                        self.household_id,
                        self.member_id,
                        &self.session_token_hash,
                        self.cursor,
                    )
                    .await;
                    drop(connection);
                    match events {
                        // アクセス権がなくなっていれば行が返らないため、ストリームを終了する。
                        Ok((false, _)) => return None,
                        Ok((true, events)) => {
                            self.reset_retry_delay();
                            self.pending.extend(events);
                        }
                        Err(error) => {
                            // 一時的なDBエラーで切断すると全クライアントが再接続を繰り返すため、接続を維持して再試行する。
                            tracing::warn!(error = ?error, "Event stream polling failed; retrying");
                            tokio::time::sleep(self.take_retry_delay()).await;
                            return Some(Ok(Event::default().comment("keepalive")));
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(error = ?error, "Event stream connection unavailable; retrying");
                    tokio::time::sleep(self.take_retry_delay()).await;
                    return Some(Ok(Event::default().comment("keepalive")));
                }
            }
        }

        if let Some((event_cursor, event_type, entity_id, revision, changed_fields, created_at)) =
            self.pending.pop_front()
        {
            let event = json!({
                "cursor": event_cursor,
                "type": event_type,
                "entityId": entity_id,
                "revision": revision,
                "changedFields": changed_fields.iter().flatten().collect::<Vec<_>>(),
                "occurredAt": created_at,
            });
            let stream_event = Event::default()
                .id(event_cursor.to_string())
                .json_data(event)
                .unwrap_or_else(|_| Event::default().comment("event encoding failed"));
            self.cursor = event_cursor;
            return Some(Ok(stream_event));
        }

        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        Some(Ok(Event::default().comment("keepalive")))
    }
}

#[allow(clippy::result_large_err)]
async fn events(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    headers: HeaderMap,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Response, Response> {
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers, &state.config) {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    let household_id = parse_household_id(query.get("householdId").map(String::as_str))
        .map_err(|(status, message)| (status, message).into_response())?;
    match event_access_valid(
        &state.pool,
        household_id,
        principal.member_id,
        &principal.session_token_hash,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return Err((StatusCode::NOT_FOUND, "household not found").into_response());
        }
        Err(error) => {
            tracing::error!(error = ?error, "Event stream membership lookup failed");
            return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
        }
    }
    let last_event_id = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty());
    let after = query
        .get("after")
        .map(String::as_str)
        .filter(|value| !value.is_empty());
    let cursor = match (last_event_id, after) {
        (None, Some("latest")) => {
            match latest_household_event_cursor(&state.pool, household_id).await {
                Ok(cursor) => cursor,
                Err(error) => {
                    tracing::error!(?error, "Event stream cursor lookup failed");
                    return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
                }
            }
        }
        (Some(value), _) | (None, Some(value)) => match value.parse::<i64>() {
            Ok(cursor) => cursor,
            Err(_) => return Err((StatusCode::BAD_REQUEST, "invalid event cursor").into_response()),
        },
        (None, None) => 0,
    };
    if cursor < 0 {
        return Err((StatusCode::BAD_REQUEST, "invalid event cursor").into_response());
    }
    let initial_state = EventsStreamState::new(
        state.pool.clone(),
        household_id,
        principal.member_id,
        principal.session_token_hash,
        cursor,
    );
    let stream = stream::unfold(initial_state, |mut state| async move {
        state.next_event().await.map(|event| (event, state))
    });
    let stream: std::pin::Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> =
        Box::pin(stream);
    let response = Sse::new(stream.take_until(wait_for_shutdown(state.config.shutdown)))
        .keep_alive(
            axum::response::sse::KeepAlive::new().interval(std::time::Duration::from_secs(15)),
        )
        .into_response();
    Ok(event_stream_response(response))
}

async fn latest_household_event_cursor(
    pool: &PgPool,
    household_id: uuid::Uuid,
) -> Result<i64, horse_auth::ResolveError> {
    use horse_postgres_common::schema::public::household_events;
    let mut connection = pool
        .get()
        .await
        .map_err(|error| horse_auth::ResolveError::Pool(error.to_string()))?;
    let cursor = household_events::table
        .filter(household_events::household_id.eq(household_id))
        .select(diesel::dsl::max(household_events::stream_cursor))
        .first::<Option<i64>>(&mut connection)
        .await
        .map_err(horse_auth::ResolveError::Database)?;
    Ok(cursor.unwrap_or_default())
}

async fn wait_for_shutdown(shutdown: Option<tokio::sync::watch::Receiver<bool>>) {
    if let Some(mut signal) = shutdown {
        let _ = signal.wait_for(|stopping| *stopping).await;
    } else {
        std::future::pending::<()>().await;
    }
}

async fn event_access_valid(
    pool: &PgPool,
    household_id: uuid::Uuid,
    member_id: uuid::Uuid,
    token_hash: &[u8; 32],
) -> Result<bool, horse_auth::ResolveError> {
    use horse_postgres_common::schema::public::{household_members, oidc_sessions};
    let mut connection = pool
        .get()
        .await
        .map_err(|error| horse_auth::ResolveError::Pool(error.to_string()))?;
    diesel::select(diesel::dsl::exists(
        household_members::table
            .inner_join(
                oidc_sessions::table.on(oidc_sessions::member_id.eq(household_members::member_id)),
            )
            .filter(household_members::household_id.eq(household_id))
            .filter(household_members::member_id.eq(member_id))
            .filter(household_members::left_at.is_null())
            .filter(oidc_sessions::token_hash.eq(token_hash.as_slice()))
            .filter(oidc_sessions::expiry.gt(chrono::Utc::now())),
    ))
    .get_result::<bool>(&mut *connection)
    .await
    .map_err(horse_auth::ResolveError::Database)
}

/// アクセス権の確認と未配信イベントの取得を1つのクエリで行う。
/// アクセス権の判定にはメンバーシップとセッションの行が必要で、イベント取得を別クエリにすると
/// アイドル時のポーリングで接続取得も含めて2回の往復になるため、左外部結合で同時に読み取る。
async fn load_event_batch(
    connection: &mut horse_postgres_common::AsyncPgConnection,
    household_id: uuid::Uuid,
    member_id: uuid::Uuid,
    token_hash: &[u8; 32],
    cursor: i64,
) -> Result<(bool, Vec<EventRow>), diesel::result::Error> {
    use horse_postgres_common::schema::public::{
        household_events, household_members, oidc_sessions,
    };
    let rows = household_members::table
        .inner_join(
            oidc_sessions::table.on(oidc_sessions::member_id.eq(household_members::member_id)),
        )
        .left_join(
            household_events::table.on(household_events::household_id
                .eq(household_members::household_id)
                .and(household_events::stream_cursor.gt(cursor))),
        )
        .filter(household_members::household_id.eq(household_id))
        .filter(household_members::member_id.eq(member_id))
        .filter(household_members::left_at.is_null())
        .filter(oidc_sessions::token_hash.eq(token_hash.as_slice()))
        .filter(oidc_sessions::expiry.gt(chrono::Utc::now()))
        .order_by(household_events::stream_cursor.asc())
        .limit(100)
        .select((
            household_events::stream_cursor.nullable(),
            household_events::event_type.nullable(),
            household_events::entity_id.nullable(),
            household_events::revision.nullable(),
            household_events::changed_fields.nullable(),
            household_events::created_at.nullable(),
        ))
        .load::<(
            Option<i64>,
            Option<String>,
            Option<uuid::Uuid>,
            Option<i64>,
            Option<Vec<Option<String>>>,
            Option<chrono::DateTime<chrono::Utc>>,
        )>(connection)
        .await?;
    // アクセス権がなければ行自体が返らず、イベントがなければイベント列がNULLの行が1件返る。
    let access_valid = !rows.is_empty();
    let events = rows
        .into_iter()
        .filter_map(
            |(cursor, event_type, entity_id, revision, changed_fields, created_at)| {
                Some((
                    cursor?,
                    event_type?,
                    entity_id?,
                    revision?,
                    changed_fields?,
                    created_at?,
                ))
            },
        )
        .collect();
    Ok((access_valid, events))
}

fn event_stream_response(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-transform"),
    );
    response
        .headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

async fn ready(State(state): State<ApiState>) -> StatusCode {
    let Ok(mut connection) = state.pool.get().await else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };

    match households::table
        .count()
        .get_result::<i64>(&mut connection)
        .await
    {
        Ok(_) => StatusCode::OK,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn require_session_principal(
    state: &ApiState,
    headers: &HeaderMap,
) -> Result<horse_auth::Principal, Response> {
    if state.config.auth.is_none() {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    }
    let cookie = cookie_header(headers);
    match resolve_cookie(&state.pool, &cookie).await {
        Ok(Some(principal)) => Ok(principal),
        Ok(None) => Err(StatusCode::UNAUTHORIZED.into_response()),
        Err(error) => {
            tracing::error!(error = ?error, "Session lookup failed");
            Err(StatusCode::SERVICE_UNAVAILABLE.into_response())
        }
    }
}

fn with_no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn me(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let principal = if state.config.auth.is_some() {
        let cookie = cookie_header(&headers);
        resolve_cookie(&state.pool, &cookie).await
    } else {
        Ok(None)
    };
    let response = match principal {
        Ok(Some(principal)) => Json(json!({
            "authenticated": true,
            "viewer": {
                "id": principal.member_id.to_string(),
                "subject": principal.subject,
                "displayName": principal.display_name,
            },
        }))
        .into_response(),
        Ok(None) => Json(json!({
            "authenticated": false,
            "loginURL": "/auth/login",
        }))
        .into_response(),
        Err(error) => {
            tracing::error!(error = ?error, "OIDC session lookup failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "authentication unavailable",
            )
                .into_response()
        }
    };
    with_no_store(response)
}

async fn logout(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let cookie = cookie_header(&headers);
    if let Err(error) = revoke_cookie(&state.pool, &cookie).await {
        tracing::error!(error = ?error, "OIDC session revocation failed");
        return with_no_store(StatusCode::SERVICE_UNAVAILABLE.into_response());
    }

    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Some(auth) = &state.config.auth {
        set_cookie(&mut response, &auth.session_cookie_clear());
    } else {
        let secure =
            Url::parse(&state.config.public_origin).is_ok_and(|origin| origin.scheme() == "https");
        let clear = if secure {
            "horse_session=; Path=/; Max-Age=-1; HttpOnly; Secure; SameSite=Lax"
        } else {
            "horse_session=; Path=/; Max-Age=-1; HttpOnly; SameSite=Lax"
        };
        response
            .headers_mut()
            .insert(header::SET_COOKIE, HeaderValue::from_static(clear));
    }
    with_no_store(response)
}

/// HTTP/2ではCookieヘッダが複数行に分割され得るため、全行を1つのCookie文字列にまとめる。
fn cookie_header(headers: &HeaderMap) -> String {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect::<Vec<_>>()
        .join("; ")
}

fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key.trim() == name).then_some(value.trim())
    })
}

fn set_cookie(response: &mut Response, cookie: &Cookie) {
    let max_age = cookie.max_age_seconds.or_else(|| {
        cookie
            .expires_at
            .map(|expiry| (expiry - chrono::Utc::now()).num_seconds())
    });
    let mut value = format!("{}={}; Path={}", cookie.name, cookie.value, cookie.path);
    if let Some(max_age) = max_age {
        value.push_str(&format!("; Max-Age={max_age}"));
    }
    if cookie.http_only {
        value.push_str("; HttpOnly");
    }
    if cookie.secure {
        value.push_str("; Secure");
    }
    if cookie.same_site_lax {
        value.push_str("; SameSite=Lax");
    }
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

fn same_origin(headers: &HeaderMap, config: &Config) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    [&config.public_origin, &config.frontend_origin]
        .into_iter()
        .any(|expected| origins_match(origin, expected))
}

#[cfg(test)]
mod reconciliation_tests {
    use super::{
        ReconciliationObservation, cap_reconciliation_candidates, rank_reconciliation_candidates,
        reconcile_observation, reconciliation_times_are_near,
    };

    fn observation(
        document_id: u128,
        source_kind: &str,
        transaction_kind: &str,
        transaction_id: &str,
        merchant: &str,
        amount: i64,
    ) -> ReconciliationObservation {
        ReconciliationObservation {
            document_id: uuid::Uuid::from_u128(document_id),
            source_reference: "row:1".to_owned(),
            hash: format!("hash-{document_id}"),
            source_kind: source_kind.to_owned(),
            transaction_kind: transaction_kind.to_owned(),
            order_id: String::new(),
            transaction_id: transaction_id.to_owned(),
            merchant: merchant.to_owned(),
            occurred_at: None,
            amount,
            amount_missing: false,
            card_last4: String::new(),
        }
    }

    #[test]
    fn exact_transaction_id_adds_a_candidate_with_matching_amount() {
        let mut incoming = observation(1, "card", "CARD_PURCHASE", "txn-1", "Amazon", 4980);
        incoming.card_last4 = "1234".to_owned();
        let existing = [observation(
            2,
            "receipt",
            "RECEIPT_PURCHASE",
            "txn-1",
            "Amazon",
            4980,
        )];

        let matches = reconcile_observation(&incoming, &existing);

        assert_eq!(matches.len(), 1);
        assert!(
            matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "同じ取引ID")
        );
        assert_eq!(matches[0].state, "POSSIBLE");
    }

    #[test]
    fn exact_transaction_id_surfaces_amount_and_merchant_conflicts() {
        let incoming = observation(1, "card", "CARD_PURCHASE", "txn-1", "Amazon", 4980);
        let different_amount = [observation(
            2,
            "receipt",
            "RECEIPT_PURCHASE",
            "txn-1",
            "Amazon",
            3980,
        )];
        let different_merchant = [observation(
            3,
            "receipt",
            "RECEIPT_PURCHASE",
            "txn-1",
            "Different Store",
            4980,
        )];

        let amount_matches = reconcile_observation(&incoming, &different_amount);
        assert_eq!(amount_matches.len(), 1);
        assert_eq!(amount_matches[0].state, "CONFLICT");
        assert!(
            amount_matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "同じ取引ID")
        );
        assert!(
            amount_matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "金額相違")
        );

        let merchant_matches = reconcile_observation(&incoming, &different_merchant);
        assert_eq!(merchant_matches.len(), 1);
        assert_eq!(merchant_matches[0].state, "CONFLICT");
        assert!(
            merchant_matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "同じ取引ID")
        );
        assert!(
            merchant_matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "店舗名相違")
        );
    }

    #[test]
    fn exact_transaction_id_preserves_source_and_transaction_compatibility() {
        let same_source = [observation(
            2,
            "card",
            "CARD_PURCHASE",
            "txn-1",
            "Amazon",
            4980,
        )];
        let bank_card_payment = [observation(
            3,
            "bank",
            "CARD_BILL_PAYMENT",
            "txn-1",
            "Amazon",
            -4980,
        )];
        let mut incoming = observation(1, "card", "CARD_PURCHASE", "txn-1", "Amazon", 4980);
        incoming.card_last4 = "1234".to_owned();
        let mut different_card =
            observation(4, "receipt", "RECEIPT_PURCHASE", "txn-1", "Amazon", 4980);
        different_card.card_last4 = "9999".to_owned();

        assert!(reconcile_observation(&incoming, &same_source).is_empty());
        assert!(reconcile_observation(&incoming, &bank_card_payment).is_empty());
        let card_matches = reconcile_observation(&incoming, &[different_card]);
        assert_eq!(card_matches.len(), 1);
        assert_eq!(card_matches[0].state, "CONFLICT");
        assert!(
            card_matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "同じ取引ID")
        );
        assert!(
            card_matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "カード末尾相違")
        );
    }

    #[test]
    fn exact_transaction_id_matches_bank_purchase_payment_to_receipt() {
        let incoming = observation(1, "bank", "PURCHASE_PAYMENT", "txn-1", "Amazon", -4980);
        let existing = [observation(
            2,
            "receipt",
            "RECEIPT_PURCHASE",
            "txn-1",
            "Amazon",
            4980,
        )];

        let matches = reconcile_observation(&incoming, &existing);

        assert_eq!(matches.len(), 1);
        assert!(
            matches[0]
                .reasons
                .iter()
                .any(|reason| reason == "同じ取引ID")
        );
    }

    #[test]
    fn purchases_and_refunds_only_reconcile_with_their_own_kind() {
        let receipt = observation(1, "receipt", "RECEIPT_PURCHASE", "", "Amazon", 4980);
        let card_purchase = observation(2, "card", "CARD_PURCHASE", "", "Amazon", 4980);
        let refund = observation(3, "card", "REFUND", "txn-1", "Amazon", -4980);
        let receipt_refund = observation(4, "receipt", "REFUND", "txn-1", "Amazon", -4980);

        assert!(super::reconcilable_pair(&receipt, &card_purchase));
        assert!(!super::reconcilable_pair(&receipt, &refund));
        assert!(!super::reconcilable_pair(&refund, &card_purchase));
        assert!(super::reconcilable_pair(&refund, &receipt_refund));
        assert!(reconcile_observation(&receipt, std::slice::from_ref(&refund)).is_empty());
        assert_eq!(reconcile_observation(&receipt_refund, &[refund]).len(), 1);
    }

    #[test]
    fn bank_purchase_payment_reconciles_with_receipt_and_card_purchase() {
        let bank_purchase = observation(1, "bank", "PURCHASE_PAYMENT", "", "Amazon", -4980);
        let receipt = observation(2, "receipt", "RECEIPT_PURCHASE", "", "Amazon", 4980);
        let card_purchase = observation(3, "card", "CARD_PURCHASE", "", "Amazon", 4980);
        let bank_refund = observation(4, "bank", "REFUND", "", "Amazon", 4980);
        let receipt_refund = observation(5, "receipt", "REFUND", "", "Amazon", -4980);

        assert!(super::reconcilable_pair(&bank_purchase, &receipt));
        assert!(super::reconcilable_pair(&bank_purchase, &card_purchase));
        assert!(!super::reconcilable_pair(&bank_refund, &receipt));
        assert!(super::reconcilable_pair(&bank_refund, &receipt_refund));
        assert!(super::reconciliation_amounts_equal(
            &bank_purchase,
            &receipt
        ));
        assert!(super::reconciliation_amounts_equal(
            &bank_purchase,
            &card_purchase
        ));
        assert!(super::reconciliation_amounts_equal(
            &bank_refund,
            &receipt_refund
        ));
        assert!(super::reconciliation_amounts_equal(
            &receipt_refund,
            &bank_refund
        ));
    }

    #[test]
    fn reconciliation_time_window_matches_hour_bucket_boundaries() {
        let occurred_at = chrono::DateTime::parse_from_rfc3339("2026-10-17T12:00:00Z")
            .unwrap()
            .to_utc();

        assert!(reconciliation_times_are_near(
            occurred_at,
            occurred_at - chrono::Duration::hours(72) - chrono::Duration::minutes(59)
        ));
        assert!(!reconciliation_times_are_near(
            occurred_at,
            occurred_at - chrono::Duration::hours(73)
        ));
    }

    #[test]
    fn reconciliation_matches_rank_exact_ids_cards_and_time_proximity() {
        let occurred_at = chrono::DateTime::parse_from_rfc3339("2026-10-17T12:00:00Z")
            .unwrap()
            .to_utc();
        let mut incoming = observation(1, "card", "CARD_PURCHASE", "txn-1", "Amazon", 4980);
        incoming.card_last4 = "1234".to_owned();
        incoming.occurred_at = Some(occurred_at);

        let mut exact_transaction = observation(
            2,
            "receipt",
            "RECEIPT_PURCHASE",
            "txn-1",
            "Different Store",
            3980,
        );
        exact_transaction.occurred_at = Some(occurred_at - chrono::Duration::days(4));
        let mut close_card_match =
            observation(3, "receipt", "RECEIPT_PURCHASE", "", "Amazon", 4980);
        close_card_match.card_last4 = "1234".to_owned();
        close_card_match.occurred_at = Some(occurred_at - chrono::Duration::hours(1));
        let mut distant_card_match = close_card_match.clone();
        distant_card_match.document_id = uuid::Uuid::from_u128(4);
        distant_card_match.occurred_at = Some(occurred_at - chrono::Duration::hours(60));
        let mut card_conflict = close_card_match.clone();
        card_conflict.document_id = uuid::Uuid::from_u128(5);
        card_conflict.card_last4 = "9999".to_owned();
        let existing = [
            close_card_match,
            distant_card_match,
            card_conflict,
            exact_transaction,
        ];

        let mut matches = reconcile_observation(&incoming, &existing);
        matches.sort_by_key(|candidate| std::cmp::Reverse(candidate.rank));

        assert_eq!(
            matches
                .iter()
                .map(|candidate| candidate.document_id.as_u128())
                .collect::<Vec<_>>(),
            vec![2, 3, 4, 5]
        );

        let (top_candidates, truncated) =
            rank_reconciliation_candidates(&incoming, existing.to_vec(), 2);
        assert!(truncated);
        assert_eq!(
            top_candidates
                .iter()
                .map(|candidate| candidate.document_id.as_u128())
                .collect::<Vec<_>>(),
            vec![2, 3]
        );
    }

    #[test]
    fn reconciliation_candidate_limit_reports_truncation() {
        let (limited, truncated) = cap_reconciliation_candidates((0..501).collect(), 500);

        assert_eq!(limited.len(), 500);
        assert!(truncated);

        let (within_limit, truncated) = cap_reconciliation_candidates((0..500).collect(), 500);

        assert_eq!(within_limit.len(), 500);
        assert!(!truncated);
    }

    #[test]
    fn document_content_sets_security_headers_and_sanitizes_disposition_and_mime() {
        use axum::http::header;
        let pdf = super::build_document_content_response(b"%PDF-1.7".to_vec(), "application/pdf");
        assert_eq!(
            pdf.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/pdf"
        );
        assert_eq!(
            pdf.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "inline"
        );
        assert_eq!(
            pdf.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
        assert_eq!(
            pdf.headers().get("content-security-policy").unwrap(),
            "default-src 'none'; sandbox"
        );
        assert_eq!(
            pdf.headers().get("cross-origin-resource-policy").unwrap(),
            "same-origin"
        );

        let csv = super::build_document_content_response(b"a,b\n".to_vec(), "text/csv");
        assert_eq!(csv.headers().get(header::CONTENT_TYPE).unwrap(), "text/csv");
        assert_eq!(
            csv.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment"
        );

        let html = super::build_document_content_response(b"<script>".to_vec(), "text/html");
        assert_eq!(
            html.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/octet-stream"
        );
        assert_eq!(
            html.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment"
        );

        let svg = super::build_document_content_response(b"<svg/>".to_vec(), "image/svg+xml");
        assert_eq!(
            svg.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/octet-stream"
        );
        assert_eq!(
            svg.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment"
        );

        assert_eq!(
            super::document_mime("statement.csv", "text/csv", b"a,b\n"),
            Some("text/csv")
        );
        assert_eq!(
            super::document_mime("statement.csv", "text/csv", b"a\x00b"),
            None
        );
    }
}

#[cfg(test)]
#[path = "document_access_test.rs"]
mod document_access_test;

#[cfg(test)]
#[path = "event_access_test.rs"]
mod event_access_test;

#[cfg(test)]
#[path = "reconciliation_batch_test.rs"]
mod reconciliation_batch_test;

#[cfg(test)]
mod cookie_tests {
    use super::{cookie_header, cookie_value};
    use axum::http::{HeaderMap, HeaderValue, header};

    #[test]
    fn cookies_split_across_headers_are_joined() {
        // HTTP/2では1つのCookieが複数ヘッダ行に分割されるため、2行目以降の値も参照できる必要がある。
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("horse_oidc_state=state-1"),
        );
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("horse_session=session-1"),
        );

        let combined = cookie_header(&headers);

        assert_eq!(cookie_value(&combined, "horse_oidc_state"), Some("state-1"));
        assert_eq!(cookie_value(&combined, "horse_session"), Some("session-1"));
    }
}
