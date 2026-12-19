use std::io::{Error, ErrorKind};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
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
    let name = HeaderName::try_from(value.trim()).map_err(|_| {
        Error::new(
            ErrorKind::InvalidInput,
            "Invalid MCP JWT header name",
        )
    })?;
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

pub fn router(pool: PgPool, config: McpGatewayConfig, schema: horse_graphql_api::Schema) -> Router {
    let host = config.origin.host_str().expect("HTTPS URL has a host");
    let service = super::tool_service_router(pool.clone(), schema, [host, &config.backend_host]);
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
    request.headers_mut().remove(&state.header_name);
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
        headers.insert(name.clone(), HeaderValue::from_str(&"x".repeat(8193)).unwrap());
        assert!(assertion_header(&headers, &name).is_none());
        headers.insert(name.clone(), HeaderValue::from_static("000123456789"));
        assert_eq!(assertion_header(&headers, &name), Some("000123456789"));
        headers.append(name.clone(), HeaderValue::from_static("000123456789"));
        assert!(assertion_header(&headers, &name).is_none());
    }
}
