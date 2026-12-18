use std::io::{Error, ErrorKind};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use horse_postgres_common::PgPool;
use household_postgres::mcp_grants::OAuthIdentity;
use url::{Host, Url};

const ISSUER_HEADER: &str = "x-horse-mcp-issuer";
const SUBJECT_HEADER: &str = "x-horse-mcp-subject";
const CLIENT_HEADER: &str = "x-horse-mcp-client";
const SCOPE_HEADER: &str = "x-horse-mcp-scope";
const MAX_IDENTITY_BYTES: usize = 512;
#[derive(Clone)]
pub(super) struct GatewayIdentity {
    issuer: String,
    subject: String,
    client_id: String,
}

impl GatewayIdentity {
    pub(super) fn oauth_identity(&self) -> OAuthIdentity<'_> {
        OAuthIdentity {
            issuer: &self.issuer,
            subject: &self.subject,
            client_id: &self.client_id,
        }
    }
}

#[derive(Clone)]
pub struct McpGatewayConfig {
    issuer: String,
    origin: Url,
    backend_host: String,
}

impl McpGatewayConfig {
    pub fn new(issuer: &str, origin: &str, backend_host: Option<&str>) -> Result<Self, Error> {
        if !valid_claim(issuer) || super::oauth::parse_https(issuer).is_none() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Invalid MCP gateway issuer",
            ));
        }
        let origin = super::oauth::parse_https(origin)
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
            issuer: issuer.to_owned(),
            origin,
            backend_host,
        })
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }
}

#[derive(Clone)]
pub(super) struct GatewayOnboarding {
    pub(super) linked: bool,
    pub(super) app_url: Url,
}

#[derive(Clone)]
struct GatewayState {
    pool: PgPool,
    config: McpGatewayConfig,
}

pub fn router(pool: PgPool, config: McpGatewayConfig, schema: horse_graphql_api::Schema) -> Router {
    let host = config.origin.host_str().expect("HTTPS URL has a host");
    super::tool_service_router(pool.clone(), schema, [host, &config.backend_host], false)
        .route_layer(middleware::from_fn_with_state(
            GatewayState { pool, config },
            authenticate,
        ))
}

async fn authenticate(
    State(state): State<GatewayState>,
    mut request: Request,
    next: Next,
) -> Response {
    // JWTはGatewayが検証し、検証済みのクレームを専用リスナーへ転送する。クライアントがリスナーへ直接到達できるとヘッダーの発行元を区別できないため、接続元はネットワークでGatewayに限定する。
    let Some(identity) = gateway_identity(request.headers(), state.config.issuer()) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !has_read_scope(request.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let households = match super::granted_households(&state.pool, &identity.oauth_identity()).await
    {
        Ok(households) if !households.is_empty() => super::AuthorizedHouseholds(households),
        Ok(_) => {
            let linked = match household_postgres::mcp_grants::observe_client(
                &state.pool,
                &identity.oauth_identity(),
            )
            .await
            {
                Ok(linked) => linked,
                Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            };
            request.extensions_mut().insert(GatewayOnboarding {
                linked,
                app_url: state.config.origin.clone(),
            });
            super::AuthorizedHouseholds(Vec::new())
        }
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    for header in [ISSUER_HEADER, SUBJECT_HEADER, CLIENT_HEADER, SCOPE_HEADER] {
        request.headers_mut().remove(header);
    }
    request.extensions_mut().insert(identity);
    super::run_authorized(request, next, households).await
}

fn gateway_identity(headers: &HeaderMap, expected_issuer: &str) -> Option<GatewayIdentity> {
    let issuer = single_claim(headers, ISSUER_HEADER)?;
    let subject = single_claim(headers, SUBJECT_HEADER)?;
    let client_id = single_claim(headers, CLIENT_HEADER)?;
    (issuer == expected_issuer).then(|| GatewayIdentity {
        issuer: issuer.to_owned(),
        subject: subject.to_owned(),
        client_id: client_id.to_owned(),
    })
}

fn single_claim<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a str> {
    header_value(headers, name).filter(|value| valid_claim(value))
}

fn header_value<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    (values.next().is_none() && (1..=MAX_IDENTITY_BYTES).contains(&value.len())).then_some(value)
}

fn has_read_scope(headers: &HeaderMap) -> bool {
    let Some(value) = header_value(headers, SCOPE_HEADER) else {
        return false;
    };
    let mut read = false;
    for scope in value.split(' ') {
        if !valid_claim(scope) || scope.contains(['"', '\\']) || scope == super::oauth::LINK_SCOPE {
            return false;
        }
        read |= scope == super::oauth::READ_SCOPE;
    }
    read
}

fn valid_claim(value: &str) -> bool {
    (1..=MAX_IDENTITY_BYTES).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b',')
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const ISSUER: &str = "https://auth.example/issuer";

    fn verified_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(ISSUER_HEADER, HeaderValue::from_static(ISSUER));
        headers.insert(SUBJECT_HEADER, HeaderValue::from_static("subject-1"));
        headers.insert(
            CLIENT_HEADER,
            HeaderValue::from_static("https://client.example/metadata.json"),
        );
        headers
    }

    #[test]
    fn only_an_exact_issuer_and_one_value_per_required_header_is_accepted() {
        let good = verified_headers();
        let identity = gateway_identity(&good, ISSUER).unwrap();
        let identity = identity.oauth_identity();
        assert_eq!(identity.issuer, ISSUER);
        assert_eq!(identity.subject, "subject-1");
        assert_eq!(identity.client_id, "https://client.example/metadata.json");
        assert!(gateway_identity(&good, "https://wrong.example").is_none());
        for header in [ISSUER_HEADER, SUBJECT_HEADER, CLIENT_HEADER] {
            let mut missing = good.clone();
            missing.remove(header);
            assert!(gateway_identity(&missing, ISSUER).is_none());
            let mut duplicate = good.clone();
            duplicate.append(header, good[header].clone());
            assert!(gateway_identity(&duplicate, ISSUER).is_none());
        }
        for value in [
            "",
            "subject1,subject2",
            " subject",
            "subject ",
            "subject name",
        ] {
            let mut malformed = good.clone();
            malformed.insert(SUBJECT_HEADER, HeaderValue::from_static(value));
            assert!(gateway_identity(&malformed, ISSUER).is_none());
        }
        let mut too_long = good.clone();
        too_long.insert(
            CLIENT_HEADER,
            HeaderValue::from_str(&"x".repeat(513)).unwrap(),
        );
        assert!(gateway_identity(&too_long, ISSUER).is_none());
    }

    #[test]
    fn read_scope_is_exact_and_rejects_ambiguous_headers_and_link_tokens() {
        let mut headers = verified_headers();
        assert!(!has_read_scope(&headers));
        for value in [
            "",
            "horse:read:write",
            "horse:read,horse:write_pending",
            "horse:read  horse:write_pending",
            "horse:read horse:link",
        ] {
            headers.insert(SCOPE_HEADER, HeaderValue::from_static(value));
            assert!(!has_read_scope(&headers));
        }
        headers.insert(SCOPE_HEADER, HeaderValue::from_static("openid horse:read"));
        assert!(has_read_scope(&headers));
        headers.append(SCOPE_HEADER, HeaderValue::from_static("horse:read"));
        assert!(!has_read_scope(&headers));
    }
}
