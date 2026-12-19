use std::{
    io::{Error, ErrorKind},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use jsonwebtoken::{
    Algorithm, DecodingKey, Validation, decode, decode_header,
    jwk::{AlgorithmParameters, EllipticCurve, JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse},
};
use serde_json::{Map, Value};
use tokio::sync::{Mutex, RwLock};
use url::Url;

const JWKS_REFRESH_AGE: Duration = Duration::from_secs(240);
const JWKS_MAX_AGE: Duration = Duration::from_secs(300);
const JWKS_UNKNOWN_KID_COOLDOWN: Duration = Duration::from_secs(30);
// 取得失敗が続くたびにJWKSエンドポイントへ再試行すると障害時の負荷を増やすため、失敗後は指数バックオフで間隔を空ける。
const JWKS_FETCH_FAILURE_BASE_BACKOFF: Duration = Duration::from_secs(1);
const JWKS_FETCH_FAILURE_MAX_BACKOFF: Duration = Duration::from_secs(30);
// 署名・期限検証の時刻リーウェイ。発行元と検証側の時計のずれが1秒でもあると期限直後の正当な表明を拒否するため、
// 時計ずれとして許容できる範囲を取る。
const ASSERTION_CLOCK_LEEWAY_SECONDS: u64 = 30;
const MAX_JWKS_BYTES: usize = 128 * 1024;
const MAX_SUBJECT_BYTES: usize = 512;

#[derive(Clone)]
pub(super) struct JwtAssertionVerifier(Arc<Config>);

struct Config {
    issuer: String,
    audience: String,
    jwks_url: Url,
    user_id_claim: String,
    client: reqwest::Client,
    cache: RwLock<Option<(Instant, JwkSet)>>,
    fetch_failure: RwLock<FetchFailure>,
    refresh_lock: Mutex<()>,
}

#[derive(Default)]
struct FetchFailure {
    attempts: u32,
    retry_at: Option<Instant>,
}

impl FetchFailure {
    fn is_cooling_down(&self, now: Instant) -> bool {
        self.retry_at.is_some_and(|retry_at| now < retry_at)
    }

    fn record(&mut self, now: Instant) {
        self.attempts = self.attempts.saturating_add(1);
        let exponent = self.attempts.saturating_sub(1).min(5);
        let backoff = JWKS_FETCH_FAILURE_BASE_BACKOFF
            .saturating_mul(1_u32 << exponent)
            .min(JWKS_FETCH_FAILURE_MAX_BACKOFF);
        // 同時に失敗した多数のリクエストが一斉に再試行しないよう、短いジッタを加える。
        let jitter_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| u64::from(elapsed.subsec_millis()) % 250)
            .unwrap_or(0);
        self.retry_at = Some(now + backoff + Duration::from_millis(jitter_ms));
    }

    fn reset(&mut self) {
        self.attempts = 0;
        self.retry_at = None;
    }
}

#[derive(Clone, Copy)]
pub(super) enum AssertionError {
    Invalid,
    Unavailable,
}

impl JwtAssertionVerifier {
    pub(super) fn new(
        issuer: &str,
        audience: &str,
        jwks_url: &str,
        user_id_claim: &str,
    ) -> Result<Self, Error> {
        let issuer = issuer.trim();
        // issuerはOIDCプロバイダのURLそのままなので、パス付きでも受け入れる。
        if parse_https(issuer).is_none() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Invalid MCP JWT issuer",
            ));
        }
        let audience = audience.trim();
        if audience.is_empty() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "MCP JWT audience must not be empty",
            ));
        }
        let jwks_url = parse_https(jwks_url)
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Invalid MCP JWKS URL"))?;
        let user_id_claim = user_id_claim.trim();
        if user_id_claim.is_empty() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "MCP JWT user ID claim must not be empty",
            ));
        }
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
            user_id_claim: user_id_claim.to_owned(),
            client,
            cache: RwLock::new(None),
            fetch_failure: RwLock::new(FetchFailure::default()),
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
        self.verify_claims(assertion, &key)
    }

    async fn find_decoding_key(&self, kid: &str) -> Result<DecodingKey, AssertionError> {
        self.find_decoding_key_with(kid, || self.fetch_jwks()).await
    }

    async fn find_decoding_key_with(
        &self,
        kid: &str,
        fetch: impl AsyncFnOnce() -> Result<JwkSet, AssertionError>,
    ) -> Result<DecodingKey, AssertionError> {
        if let Some(result) = self.cached_decision(kid).await {
            return result;
        }
        let _refresh_guard = self.0.refresh_lock.lock().await;
        if let Some(result) = self.cached_decision(kid).await {
            return result;
        }
        if self
            .0
            .fetch_failure
            .read()
            .await
            .is_cooling_down(Instant::now())
        {
            return self.cached_during_outage(kid).await;
        }
        match fetch().await {
            Ok(jwks) => {
                self.0.fetch_failure.write().await.reset();
                let key = decoding_key_from_jwks(&jwks, kid);
                // 更新に成功したJWKSから鍵が消えていた場合、古い鍵へは戻さない。
                *self.0.cache.write().await = Some((Instant::now(), jwks));
                key
            }
            Err(AssertionError::Unavailable) => {
                self.0.fetch_failure.write().await.record(Instant::now());
                self.cached_during_outage(kid).await
            }
            Err(error) => Err(error),
        }
    }

    async fn cached_decision(&self, kid: &str) -> Option<Result<DecodingKey, AssertionError>> {
        let cache = self.0.cache.read().await;
        let (fetched_at, jwks) = cache.as_ref()?;
        let age = fetched_at.elapsed();
        if has_kid(jwks, kid) && age < JWKS_REFRESH_AGE {
            Some(decoding_key_from_jwks(jwks, kid))
        } else if age < JWKS_UNKNOWN_KID_COOLDOWN {
            // 未知kidのたびに取得すると未認証のリクエストで取得回数が増えるため、再取得間隔を設ける。
            Some(Err(AssertionError::Invalid))
        } else {
            None
        }
    }

    async fn cached_during_outage(&self, kid: &str) -> Result<DecodingKey, AssertionError> {
        let cache = self.0.cache.read().await;
        let (fetched_at, jwks) = cache.as_ref().ok_or(AssertionError::Unavailable)?;
        // JWKSを長時間取得できない間は鍵の失効を確認できないため、通常更新から最長1分だけ再利用する。
        if fetched_at.elapsed() >= JWKS_MAX_AGE {
            return Err(AssertionError::Unavailable);
        }
        decoding_key_from_jwks(jwks, kid).map_err(|_| AssertionError::Unavailable)
    }

    async fn fetch_jwks(&self) -> Result<JwkSet, AssertionError> {
        let offline = |error: reqwest::Error| {
            tracing::warn!(error = %error, "failed to fetch MCP JWKS");
            AssertionError::Unavailable
        };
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
                tracing::warn!("MCP JWKS response exceeded the size limit");
                return Err(AssertionError::Unavailable);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|error| {
            tracing::warn!(error = %error, "failed to parse MCP JWKS");
            AssertionError::Unavailable
        })
    }

    fn verify_claims(&self, token: &str, key: &DecodingKey) -> Result<String, AssertionError> {
        let mut validation = Validation::new(Algorithm::ES256);
        validation.set_required_spec_claims(&["exp", "iss", "aud"]);
        validation.set_issuer(&[self.0.issuer.as_str()]);
        validation.set_audience(&[self.0.audience.as_str()]);
        validation.validate_nbf = true;
        validation.leeway = ASSERTION_CLOCK_LEEWAY_SECONDS;
        let claims = decode::<Map<String, Value>>(token, key, &validation)
            .map_err(|_| AssertionError::Invalid)?
            .claims;
        // aud に別のクライアントが並ぶトークンは、本来の宛先を取り違えている可能性があるため受け入れない。
        match claims.get("aud") {
            Some(Value::String(value)) if value == &self.0.audience => {}
            Some(Value::Array(values))
                if values.len() == 1
                    && values.first().and_then(Value::as_str) == Some(self.0.audience.as_str()) => {
            }
            _ => return Err(AssertionError::Invalid),
        }
        // 標準subはプロキシ内部のIDであり、家計簿の照合には指定クレームの所有者識別子だけを使う。
        // 指定クレームが無いときにsubへフォールバックすると、別の主体として誤認されるため行わない。
        subject_from_claims(&claims, &self.0.user_id_claim).ok_or(AssertionError::Invalid)
    }
}

fn subject_from_claims(claims: &Map<String, Value>, claim: &str) -> Option<String> {
    let subject = match claims.get(claim)? {
        Value::String(value) => value.as_str(),
        Value::Array(values) if values.len() == 1 => values.first()?.as_str()?,
        _ => return None,
    };
    ((1..=MAX_SUBJECT_BYTES).contains(&subject.len())
        && subject
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b','))
    .then(|| subject.to_owned())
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

fn has_kid(jwks: &JwkSet, kid: &str) -> bool {
    jwks.keys
        .iter()
        .any(|key| key.common.key_id.as_deref() == Some(kid))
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

    fn verifier(issuer: &str, audience: &str, claim: &str) -> JwtAssertionVerifier {
        JwtAssertionVerifier::new(
            issuer,
            audience,
            "https://auth.example/.well-known/jwks.json",
            claim,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn assertions_require_the_expected_signature_issuer_audience_deadline_and_alias() {
        let verifier = verifier(
            "https://horse.example/",
            "horse.example",
            "horse_zitadel_subject",
        );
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

    fn fixture_keys() -> JwkSet {
        let fixtures: Value =
            serde_json::from_str(include_str!("fixtures/pomerium_assertions.json")).unwrap();
        serde_json::from_value(fixtures["jwks"].clone()).unwrap()
    }

    #[tokio::test]
    async fn refreshed_keys_replace_a_removed_signing_key_without_fallback() {
        let verifier = verifier("https://horse.example/", "horse.example", "zitadel_sub");
        let keys = fixture_keys();
        let kid = keys.keys[0].common.key_id.clone().unwrap();
        *verifier.0.cache.write().await = Some((Instant::now() - JWKS_REFRESH_AGE, keys));
        let refreshed = verifier
            .find_decoding_key_with(&kid, async || Ok(JwkSet { keys: Vec::new() }))
            .await;
        assert!(matches!(refreshed, Err(AssertionError::Invalid)));
        assert!(
            verifier
                .0
                .cache
                .read()
                .await
                .as_ref()
                .unwrap()
                .1
                .keys
                .is_empty()
        );
    }

    #[tokio::test]
    async fn outage_uses_cached_keys_only_until_the_hard_expiry() {
        let verifier = verifier("https://horse.example/", "horse.example", "zitadel_sub");
        let keys = fixture_keys();
        let kid = keys.keys[0].common.key_id.clone().unwrap();
        *verifier.0.cache.write().await = Some((Instant::now() - JWKS_REFRESH_AGE, keys.clone()));
        assert!(
            verifier
                .find_decoding_key_with(&kid, async || { Err(AssertionError::Unavailable) })
                .await
                .is_ok()
        );

        *verifier.0.cache.write().await = Some((Instant::now() - JWKS_MAX_AGE, keys));
        assert!(matches!(
            verifier
                .find_decoding_key_with(&kid, async || {
                    panic!("requests during a fetch outage are rate limited")
                })
                .await,
            Err(AssertionError::Unavailable)
        ));
    }

    #[tokio::test]
    async fn unknown_key_refreshes_after_cooldown_before_known_keys_expire() {
        let verifier = verifier("https://horse.example/", "horse.example", "zitadel_sub");
        let old_keys = fixture_keys();
        let mut new_keys = old_keys.clone();
        let kid = "rotated";
        new_keys.keys[0].common.key_id = Some(kid.to_owned());
        *verifier.0.cache.write().await = Some((Instant::now(), old_keys.clone()));
        assert!(matches!(
            verifier
                .find_decoding_key_with(kid, async || {
                    panic!("unknown-key requests are rate limited")
                })
                .await,
            Err(AssertionError::Invalid)
        ));

        *verifier.0.cache.write().await =
            Some((Instant::now() - JWKS_UNKNOWN_KID_COOLDOWN, old_keys));
        assert!(
            verifier
                .find_decoding_key_with(kid, async || Ok(new_keys))
                .await
                .is_ok()
        );
    }

    #[test]
    fn configuration_accepts_non_host_audiences_and_issuers_with_paths() {
        assert!(
            JwtAssertionVerifier::new(
                "https://auth.example/realms/horse",
                "horse-mcp-client",
                "https://auth.example/realms/horse/protocol/openid-connect/certs",
                "zitadel_sub",
            )
            .is_ok()
        );
        for (issuer, audience, jwks, claim) in [
            ("", "audience", "https://auth.example/jwks", "sub"),
            (
                "http://auth.example",
                "audience",
                "https://auth.example/jwks",
                "sub",
            ),
            (
                "https://auth.example",
                "",
                "https://auth.example/jwks",
                "sub",
            ),
            (
                "https://auth.example",
                "audience",
                "http://auth.example/jwks",
                "sub",
            ),
            (
                "https://auth.example",
                "audience",
                "https://auth.example/jwks",
                "",
            ),
        ] {
            assert!(
                JwtAssertionVerifier::new(issuer, audience, jwks, claim).is_err(),
                "{issuer} {audience} {jwks} {claim}"
            );
        }
    }

    #[test]
    fn only_the_configured_claim_is_used_and_never_sub() {
        let claims = Map::from_iter([
            ("sub".to_owned(), Value::String("proxy-internal".to_owned())),
            ("zitadel_sub".to_owned(), Value::String("000123".to_owned())),
        ]);
        assert_eq!(
            subject_from_claims(&claims, "zitadel_sub").as_deref(),
            Some("000123")
        );
        assert_eq!(subject_from_claims(&claims, "absent"), None);
        assert_eq!(
            subject_from_claims(
                &Map::from_iter([("sub".to_owned(), Value::String("x".to_owned()))]),
                "zitadel_sub"
            ),
            None
        );
        let ambiguous = Map::from_iter([(
            "zitadel_sub".to_owned(),
            Value::Array(vec![
                Value::String("one".to_owned()),
                Value::String("two".to_owned()),
            ]),
        )]);
        assert_eq!(subject_from_claims(&ambiguous, "zitadel_sub"), None);
    }

    #[tokio::test]
    async fn cached_key_keeps_working_while_jwks_fetch_is_backing_off() {
        let verifier = verifier(
            "https://horse.example/",
            "horse.example",
            "horse_zitadel_subject",
        );
        let fixtures: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/pomerium_assertions.json")).unwrap();
        let jwks = serde_json::from_value(fixtures["jwks"].clone()).unwrap();
        let stale = Instant::now() - JWKS_REFRESH_AGE - Duration::from_secs(1);
        *verifier.0.cache.write().await = Some((stale, jwks));
        verifier
            .0
            .fetch_failure
            .write()
            .await
            .record(Instant::now());

        // 取得バックオフ中はJWKSを取りに行かず、古いキャッシュの鍵で正当な表明を検証できる。
        assert_eq!(
            verifier
                .verify(fixtures["valid"].as_str().unwrap())
                .await
                .ok()
                .as_deref(),
            Some("000123456789")
        );
    }

    #[test]
    fn fetch_failure_backoff_grows_and_resets() {
        let now = Instant::now();
        let mut failure = FetchFailure::default();
        assert!(!failure.is_cooling_down(now));
        failure.record(now);
        let first_retry = failure.retry_at.unwrap();
        assert!(first_retry >= now + JWKS_FETCH_FAILURE_BASE_BACKOFF);
        failure.record(now);
        assert!(failure.retry_at.unwrap() > first_retry);
        for _ in 0..10 {
            failure.record(now);
        }
        assert!(
            failure.retry_at.unwrap()
                <= now + JWKS_FETCH_FAILURE_MAX_BACKOFF + Duration::from_millis(250)
        );
        failure.reset();
        assert!(!failure.is_cooling_down(now));
    }
}
