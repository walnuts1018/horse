use std::{
    io::{Error, ErrorKind},
    sync::Arc,
    time::{Duration, Instant},
};

use jsonwebtoken::{
    Algorithm, DecodingKey, Validation, decode, decode_header,
    jwk::{AlgorithmParameters, EllipticCurve, JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse},
};
use serde::Deserialize;
use tokio::sync::{Mutex, RwLock};
use url::{Host, Url};

const JWKS_CACHE_AGE: Duration = Duration::from_secs(300);
const JWKS_UNKNOWN_KID_COOLDOWN: Duration = Duration::from_secs(30);
// 取得失敗が続くたびにJWKSエンドポイントへ再試行すると障害時の負荷を増やすため、失敗後は一定時間取得しない。
const JWKS_FETCH_FAILURE_COOLDOWN: Duration = Duration::from_secs(30);
// 署名・期限検証の時刻リーウェイ。発行元と検証側の時計のずれが1秒でもあると期限直後の正当な表明を拒否するため、
// 時計ずれとして許容できる範囲を取る。
const ASSERTION_CLOCK_LEEWAY_SECONDS: u64 = 30;
const MAX_JWKS_BYTES: usize = 128 * 1024;
const MAX_SUBJECT_BYTES: usize = 512;

#[derive(Clone)]
pub(super) struct PomeriumAssertion(Arc<Config>);

struct Config {
    issuer: String,
    audience: String,
    jwks_url: Url,
    client: reqwest::Client,
    cache: RwLock<Option<(Instant, JwkSet)>>,
    last_fetch_failure: RwLock<Option<Instant>>,
    refresh_lock: Mutex<()>,
}

#[derive(Clone, Copy)]
pub(super) enum AssertionError {
    Invalid,
    Unavailable,
}

#[derive(Deserialize)]
struct Claims {
    aud: ClaimValue,
    horse_zitadel_subject: ClaimValue,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ClaimValue {
    Single(String),
    Multiple(Vec<String>),
}

impl ClaimValue {
    fn into_single(self) -> Option<String> {
        match self {
            Self::Single(value) => Some(value),
            Self::Multiple(mut values) if values.len() == 1 => values.pop(),
            Self::Multiple(_) => None,
        }
    }
}

impl PomeriumAssertion {
    pub(super) fn new(issuer: &str, audience: &str, jwks_url: &str) -> Result<Self, Error> {
        let issuer_url = parse_https(issuer)
            .filter(|url| url.path() == "/" && issuer.ends_with('/'))
            .ok_or_else(|| {
                Error::new(ErrorKind::InvalidInput, "Invalid Pomerium assertion issuer")
            })?;
        if issuer_url.host_str() != Some(audience)
            || !matches!(Host::parse(audience), Ok(Host::Domain(_)))
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Pomerium assertion audience must be the issuer hostname",
            ));
        }
        let jwks_url = parse_https(jwks_url).ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidInput,
                "Invalid Pomerium assertion JWKS URL",
            )
        })?;
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(Error::other)?;
        Ok(Self(Arc::new(Config {
            issuer: issuer.to_owned(),
            audience: audience.to_owned(),
            jwks_url,
            client,
            cache: RwLock::new(None),
            last_fetch_failure: RwLock::new(None),
            refresh_lock: Mutex::new(()),
        })))
    }

    pub(super) async fn verify(&self, assertion: &str) -> Result<String, AssertionError> {
        let header = decode_header(assertion).map_err(|_| AssertionError::Invalid)?;
        let kid = header.kid.as_deref().ok_or(AssertionError::Invalid)?;
        if !(1..=128).contains(&kid.len())
            || header.alg != Algorithm::ES256
            || header.crit.is_some()
            || header
                .typ
                .as_deref()
                .is_some_and(|value| !value.eq_ignore_ascii_case("JWT"))
        {
            return Err(AssertionError::Invalid);
        }

        let key = self.find_decoding_key(kid).await?;
        verify_claims(assertion, &key, &self.0.issuer, &self.0.audience)
    }

    async fn find_decoding_key(&self, kid: &str) -> Result<DecodingKey, AssertionError> {
        {
            let cache = self.0.cache.read().await;
            if !should_refresh_jwks(cache.as_ref(), kid, Instant::now())
                && let Some((_, jwks)) = cache.as_ref()
            {
                return decoding_key_from_jwks(jwks, kid);
            }
        }
        if fetch_failure_is_cooling_down(*self.0.last_fetch_failure.read().await, Instant::now()) {
            return Err(AssertionError::Unavailable);
        }

        let _refresh_guard = self.0.refresh_lock.lock().await;
        {
            let cache = self.0.cache.read().await;
            if !should_refresh_jwks(cache.as_ref(), kid, Instant::now())
                && let Some((_, jwks)) = cache.as_ref()
            {
                return decoding_key_from_jwks(jwks, kid);
            }
        }
        // ロック待ちの間に別のリクエストが失敗を記録している可能性があるため、取得前に再確認する。
        if fetch_failure_is_cooling_down(*self.0.last_fetch_failure.read().await, Instant::now()) {
            return Err(AssertionError::Unavailable);
        }

        let jwks = match self.fetch_jwks().await {
            Ok(jwks) => jwks,
            Err(error) => {
                *self.0.last_fetch_failure.write().await = Some(Instant::now());
                return Err(error);
            }
        };
        *self.0.last_fetch_failure.write().await = None;
        let key_result = decoding_key_from_jwks(&jwks, kid);
        *self.0.cache.write().await = Some((Instant::now(), jwks));
        key_result
    }

    async fn fetch_jwks(&self) -> Result<JwkSet, AssertionError> {
        let offline = |_| AssertionError::Unavailable;
        let mut response = self
            .0
            .client
            .get(self.0.jwks_url.clone())
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(offline)?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(offline)? {
            if chunk.len() > MAX_JWKS_BYTES - bytes.len() {
                return Err(AssertionError::Unavailable);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| AssertionError::Unavailable)
    }
}

fn verify_claims(
    token: &str,
    key: &DecodingKey,
    issuer: &str,
    audience: &str,
) -> Result<String, AssertionError> {
    let mut validation = Validation::new(Algorithm::ES256);
    validation.set_required_spec_claims(&["exp", "iss", "aud"]);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[audience]);
    validation.validate_nbf = true;
    validation.leeway = ASSERTION_CLOCK_LEEWAY_SECONDS;
    let claims = decode::<Claims>(token, key, &validation)
        .map_err(|_| AssertionError::Invalid)?
        .claims;
    if claims.aud.into_single().as_deref() != Some(audience) {
        return Err(AssertionError::Invalid);
    }
    // 標準subはPomeriumの内部IDなので、ZITADELから投影された所有者識別子だけを家計簿の照合に使う。
    claims
        .horse_zitadel_subject
        .into_single()
        .filter(|subject| {
            (1..=MAX_SUBJECT_BYTES).contains(&subject.len())
                && subject
                    .bytes()
                    .all(|byte| byte.is_ascii_graphic() && byte != b',')
        })
        .ok_or(AssertionError::Invalid)
}

pub(super) fn parse_https(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn fetch_failure_is_cooling_down(last_failure: Option<Instant>, now: Instant) -> bool {
    last_failure.is_some_and(|failed_at| {
        now.saturating_duration_since(failed_at) < JWKS_FETCH_FAILURE_COOLDOWN
    })
}

fn should_refresh_jwks(cache: Option<&(Instant, JwkSet)>, kid: &str, now: Instant) -> bool {
    match cache {
        None => true,
        Some((fetched_at, jwks)) => {
            let elapsed = now.saturating_duration_since(*fetched_at);
            if elapsed >= JWKS_CACHE_AGE {
                return true;
            }
            let has_kid = jwks
                .keys
                .iter()
                .any(|key| key.common.key_id.as_deref() == Some(kid));
            !has_kid && elapsed >= JWKS_UNKNOWN_KID_COOLDOWN
        }
    }
}

fn decoding_key_from_jwks(jwks: &JwkSet, kid: &str) -> Result<DecodingKey, AssertionError> {
    let mut keys = jwks
        .keys
        .iter()
        .filter(|key| key.common.key_id.as_deref() == Some(kid));
    let key = keys.next().ok_or(AssertionError::Invalid)?;
    if keys.next().is_some()
        || !matches!(&key.algorithm, AlgorithmParameters::EllipticCurve(params) if params.curve == EllipticCurve::P256)
        || key
            .common
            .key_algorithm
            .is_some_and(|value| value != KeyAlgorithm::ES256)
        || key
            .common
            .public_key_use
            .as_ref()
            .is_some_and(|usage| usage != &PublicKeyUse::Signature)
        || key
            .common
            .key_operations
            .as_ref()
            .is_some_and(|operations| !operations.contains(&KeyOperations::Verify))
    {
        return Err(AssertionError::Invalid);
    }
    DecodingKey::from_jwk(key).map_err(|_| AssertionError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::jwk::{CommonParameters, Jwk};

    fn empty_jwks_with_kid(kid: &str) -> JwkSet {
        JwkSet {
            keys: vec![Jwk {
                common: CommonParameters {
                    key_id: Some(kid.to_owned()),
                    ..Default::default()
                },
                algorithm: AlgorithmParameters::EllipticCurve(
                    jsonwebtoken::jwk::EllipticCurveKeyParameters {
                        key_type: jsonwebtoken::jwk::EllipticCurveKeyType::EC,
                        curve: EllipticCurve::P256,
                        x: String::new(),
                        y: String::new(),
                    },
                ),
            }],
        }
    }

    #[tokio::test]
    async fn assertions_require_the_expected_signature_issuer_audience_deadline_and_alias() {
        let verifier = PomeriumAssertion::new(
            "https://horse.example/",
            "horse.example",
            "https://auth.example/.well-known/pomerium/jwks.json",
        )
        .unwrap();
        let fixtures: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/pomerium_assertions.json")).unwrap();
        let jwks = serde_json::from_value(fixtures["jwks"].clone()).unwrap();
        *verifier.0.cache.write().await = Some((Instant::now(), jwks));

        assert_eq!(
            verifier
                .verify(fixtures["valid"].as_str().unwrap())
                .await
                .ok()
                .as_deref(),
            Some("000123456789")
        );
        for name in [
            "wrong_issuer",
            "wrong_audience",
            "extra_audience",
            "expired",
            "ambiguous_alias",
            "missing_alias",
        ] {
            assert!(
                matches!(
                    verifier.verify(fixtures[name].as_str().unwrap()).await,
                    Err(AssertionError::Invalid)
                ),
                "{name}"
            );
        }
        let valid = fixtures["valid"].as_str().unwrap();
        let (message, signature) = valid.rsplit_once('.').unwrap();
        let first = if signature.starts_with('A') { 'B' } else { 'A' };
        let invalid_signature = format!("{message}.{first}{}", &signature[1..]);
        assert!(matches!(
            verifier.verify(&invalid_signature).await,
            Err(AssertionError::Invalid)
        ));
    }

    #[test]
    fn jwks_refresh_respects_cache_age_and_unknown_kid_cooldown() {
        let now = Instant::now();
        let jwks = empty_jwks_with_kid("kid-1");

        assert!(should_refresh_jwks(None, "kid-1", now));
        assert!(!should_refresh_jwks(
            Some(&(now, jwks.clone())),
            "kid-1",
            now
        ));
        assert!(!should_refresh_jwks(
            Some(&(now, jwks.clone())),
            "kid-2",
            now + Duration::from_secs(10)
        ));
        assert!(should_refresh_jwks(
            Some(&(now, jwks.clone())),
            "kid-2",
            now + JWKS_UNKNOWN_KID_COOLDOWN
        ));
        assert!(should_refresh_jwks(
            Some(&(now, jwks)),
            "kid-1",
            now + JWKS_CACHE_AGE
        ));
    }

    #[test]
    fn failed_jwks_fetch_is_not_retried_during_cooldown() {
        let now = Instant::now();
        assert!(!fetch_failure_is_cooling_down(None, now));
        assert!(fetch_failure_is_cooling_down(Some(now), now));
        assert!(fetch_failure_is_cooling_down(
            Some(now),
            now + JWKS_FETCH_FAILURE_COOLDOWN - Duration::from_secs(1)
        ));
        assert!(!fetch_failure_is_cooling_down(
            Some(now),
            now + JWKS_FETCH_FAILURE_COOLDOWN
        ));
    }
}
