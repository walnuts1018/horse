use std::io::{Error, ErrorKind};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use horse_postgres_common::PgPool;
use household_postgres::household_query::list_households_for_oidc_subject;
use url::{Host, Url};

use super::pomerium_assertion::{AssertionError, PomeriumAssertion, parse_https};
const ASSERTION_HEADER: &str = "x-pomerium-jwt-assertion";
const MAX_ASSERTION_BYTES: usize = 8192;

#[derive(Clone)]
pub struct McpGatewayConfig {
    origin: Url,
    backend_host: String,
    assertion: PomeriumAssertion,
}

impl McpGatewayConfig {
    pub fn new(
        origin: &str,
        backend_host: Option<&str>,
        issuer: &str,
        audience: &str,
        jwks_url: &str,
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
            assertion: PomeriumAssertion::new(issuer, audience, jwks_url)?,
        })
    }
}

#[derive(Clone)]
struct GatewayState {
    pool: PgPool,
    assertion: PomeriumAssertion,
}

pub fn router(pool: PgPool, config: McpGatewayConfig, schema: horse_graphql_api::Schema) -> Router {
    let host = config.origin.host_str().expect("HTTPS URL has a host");
    super::tool_service_router(pool.clone(), schema, [host, &config.backend_host]).route_layer(
        middleware::from_fn_with_state(
            GatewayState {
                pool,
                assertion: config.assertion,
            },
            authenticate,
        ),
    )
}

async fn authenticate(
    State(state): State<GatewayState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(assertion) = assertion_header(request.headers()) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let subject = match state.assertion.verify(assertion).await {
        Ok(subject) => subject,
        Err(AssertionError::Invalid) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(AssertionError::Unavailable) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let rows = match list_households_for_oidc_subject(&state.pool, &subject).await {
        Ok(rows) if rows.is_empty() => return StatusCode::FORBIDDEN.into_response(),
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
    request.headers_mut().remove(ASSERTION_HEADER);
    request
        .extensions_mut()
        .insert(super::VerifiedMcpActor(subject));
    super::run_authorized(request, next, households).await
}

fn assertion_header(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(ASSERTION_HEADER).iter();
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
    fn only_one_assertion_header_is_accepted() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-horse-zitadel-sub",
            HeaderValue::from_static("unsigned-subject"),
        );
        headers.insert(
            "x-pomerium-claim-email",
            HeaderValue::from_static("user@example.com"),
        );
        assert!(assertion_header(&headers).is_none());
        for subject in ["", "one,two", " one", "one ", "one two"] {
            headers.insert(ASSERTION_HEADER, HeaderValue::from_static(subject));
            assert!(assertion_header(&headers).is_none());
        }
        headers.insert(
            ASSERTION_HEADER,
            HeaderValue::from_str(&"x".repeat(8193)).unwrap(),
        );
        assert!(assertion_header(&headers).is_none());
        headers.insert(ASSERTION_HEADER, HeaderValue::from_static("000123456789"));
        assert_eq!(assertion_header(&headers), Some("000123456789"));
        headers.append(ASSERTION_HEADER, HeaderValue::from_static("000123456789"));
        assert!(assertion_header(&headers).is_none());
    }
}
