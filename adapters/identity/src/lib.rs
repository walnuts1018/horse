use chrono::Utc;
use diesel::{
    ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl, result::Error as DieselError,
};
use diesel_async::{AsyncPgConnection, RunQueryDsl, pooled_connection::bb8::Pool};
use horse_postgres_common::schema::public::{members, oidc_sessions};
use sha2::{Digest, Sha256};
use uuid::Uuid;

mod oidc;

pub use oidc::{
    AuthConfig, AuthConfigError, AuthService, Cookie, LoginStart, OidcError, OidcResult,
};

pub fn origins_match(actual: &str, expected: &str) -> bool {
    fn parse_origin(value: &str) -> Option<url::Url> {
        let url = url::Url::parse(value).ok()?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        Some(url)
    }

    let Some(actual) = parse_origin(actual) else {
        return false;
    };
    let Some(expected) = parse_origin(expected) else {
        return false;
    };
    actual.origin() == expected.origin()
}

pub const SESSION_COOKIE_NAME: &str = "horse_session";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub member_id: Uuid,
    pub subject: String,
    pub display_name: String,
    pub session_token_hash: [u8; 32],
}

#[derive(Debug)]
pub enum ResolveError {
    Pool(String),
    Database(DieselError),
}

pub async fn resolve_cookie(
    pool: &Pool<AsyncPgConnection>,
    cookie_header: &str,
) -> Result<Option<Principal>, ResolveError> {
    let Some(token) = cookie_value(cookie_header, SESSION_COOKIE_NAME) else {
        return Ok(None);
    };
    resolve_session(pool, token).await
}

pub async fn resolve_session(
    pool: &Pool<AsyncPgConnection>,
    token: &str,
) -> Result<Option<Principal>, ResolveError> {
    if token.is_empty() {
        return Ok(None);
    }
    let token_hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    let mut conn = pool
        .get()
        .await
        .map_err(|error| ResolveError::Pool(error.to_string()))?;
    let result = oidc_sessions::table
        .inner_join(members::table.on(members::id.eq(oidc_sessions::member_id)))
        .filter(oidc_sessions::token_hash.eq(token_hash.as_slice()))
        .filter(oidc_sessions::expiry.gt(Utc::now()))
        .select((members::id, members::oidc_subject, members::display_name))
        .first::<(Uuid, String, String)>(&mut conn)
        .await
        .optional()
        .map_err(ResolveError::Database)?;
    Ok(result.map(|(member_id, subject, display_name)| Principal {
        member_id,
        subject,
        display_name,
        session_token_hash: token_hash,
    }))
}

pub async fn is_session_valid(
    pool: &Pool<AsyncPgConnection>,
    token_hash: &[u8; 32],
) -> Result<bool, ResolveError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|error| ResolveError::Pool(error.to_string()))?;
    let exists = oidc_sessions::table
        .filter(oidc_sessions::token_hash.eq(token_hash.as_slice()))
        .filter(oidc_sessions::expiry.gt(Utc::now()))
        .select(oidc_sessions::member_id)
        .first::<Uuid>(&mut conn)
        .await
        .optional()
        .map_err(ResolveError::Database)?;
    Ok(exists.is_some())
}

pub async fn revoke_cookie(
    pool: &Pool<AsyncPgConnection>,
    cookie_header: &str,
) -> Result<(), ResolveError> {
    let Some(token) = cookie_value(cookie_header, SESSION_COOKIE_NAME) else {
        return Ok(());
    };
    if token.is_empty() {
        return Ok(());
    }

    let token_hash = Sha256::digest(token.as_bytes()).to_vec();
    let mut conn = pool
        .get()
        .await
        .map_err(|error| ResolveError::Pool(error.to_string()))?;
    diesel::delete(oidc_sessions::table.filter(oidc_sessions::token_hash.eq(token_hash)))
        .execute(&mut conn)
        .await
        .map_err(ResolveError::Database)?;
    Ok(())
}

fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key.trim() == name).then_some(value.trim())
    })
}

#[cfg(test)]
mod tests {
    use super::origins_match;

    #[test]
    fn origins_match_after_scheme_host_and_default_port_normalization() {
        assert!(origins_match(
            "HTTPS://Example.COM",
            "https://example.com:443/"
        ));
        assert!(origins_match(
            "http://example.com:80",
            "http://EXAMPLE.com/"
        ));
        assert!(!origins_match(
            "https://example.com:444",
            "https://example.com"
        ));
    }

    #[test]
    fn origins_reject_non_origin_urls() {
        assert!(!origins_match(
            "https://example.com/path",
            "https://example.com"
        ));
        assert!(!origins_match(
            "https://user@example.com",
            "https://example.com"
        ));
        assert!(!origins_match("null", "https://example.com"));
    }
}
