use axum::http::{HeaderMap, header};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(super) fn issue() -> String {
    Uuid::new_v4().simple().to_string()
}

pub(super) fn digest(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub(super) fn credential(headers: &HeaderMap, expected_scheme: &str) -> Option<String> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, token) = values.next()?.to_str().ok()?.split_once(' ')?;
    if values.next().is_some()
        || !scheme.eq_ignore_ascii_case(expected_scheme)
        || token.len() != 32
        || !token.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    Some(digest(token))
}
