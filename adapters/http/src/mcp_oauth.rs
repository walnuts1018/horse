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
use tokio::sync::Mutex;
use url::{Host, Url};

const JWKS_CACHE_AGE: Duration = Duration::from_secs(300);
const MAX_JWKS_BYTES: usize = 128 * 1024;
pub(crate) const READ_SCOPE: &str = "horse:read";
pub(crate) const LINK_SCOPE: &str = "horse:link";

#[derive(Clone)]
pub struct McpOAuth(Arc<Config>);

struct Config {
    pub issuer: String,
    pub resource: Url,
    pub metadata: Url,
    pub backend_host: String,
    jwks_url: Url,
    client: reqwest::Client,
    cache: Mutex<Option<(Instant, JwkSet)>>,
}

#[derive(Clone, Copy)]
pub(crate) enum OAuthError {
    InvalidToken,
    InsufficientScope,
    Unavailable,
}

#[derive(Deserialize)]
struct AccessTokenClaims {
    sub: String,
    aud: Audience,
    scope: Option<String>,
    client_id: Option<String>,
    azp: Option<String>,
    cnf: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VerifiedOAuthIdentity {
    pub issuer: String,
    pub subject: String,
    pub client_id: String,
    scopes: Vec<String>,
}

impl VerifiedOAuthIdentity {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|value| value == scope)
    }

    #[cfg(feature = "mcp-pending-write")]
    pub(crate) fn scopes(&self) -> &[String] {
        &self.scopes
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    Single(String),
    Multiple(Vec<String>),
}

impl Audience {
    fn matches_exactly(&self, expected: &str) -> bool {
        match self {
            Self::Single(value) => value == expected,
            Self::Multiple(values) => values.len() == 1 && values[0] == expected,
        }
    }
}

impl McpOAuth {
    pub fn new(
        public_origin: &str,
        issuer: &str,
        jwks_url: &str,
        backend_host: &str,
    ) -> Result<Self, Error> {
        let backend_host = Host::parse(backend_host)
            .ok()
            .filter(
                |host| !matches!(host, Host::Domain(name) if name.is_empty() || name.contains('*')),
            )
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Invalid MCP backend hostname"))?
            .to_string();
        let parse = |value| {
            parse_https(value)
                .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Invalid MCP OAuth HTTPS URL"))
        };
        let mut resource = parse(public_origin)?;
        if resource.path() != "/" {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "MCP public origin cannot have a path",
            ));
        }
        let issuer_url = parse(issuer)?;
        let jwks_url = parse(jwks_url)?;
        if jwks_url.origin() != issuer_url.origin() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "MCP JWKS must be hosted by the MCP OAuth issuer",
            ));
        }
        resource.set_path("/mcp");
        let mut metadata = resource.clone();
        metadata.set_path("/.well-known/oauth-protected-resource/mcp");
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(Error::other)?;
        Ok(Self(Arc::new(Config {
            issuer: issuer.to_owned(),
            resource,
            metadata,
            backend_host,
            jwks_url,
            client,
            cache: Mutex::new(None),
        })))
    }

    pub(crate) fn issuer(&self) -> &str {
        &self.0.issuer
    }
    pub(crate) fn resource(&self) -> &Url {
        &self.0.resource
    }
    pub(crate) fn backend_host(&self) -> &str {
        &self.0.backend_host
    }
    pub(crate) fn metadata(&self) -> &Url {
        &self.0.metadata
    }

    pub(crate) async fn verify_read_token(
        &self,
        token: &str,
    ) -> Result<VerifiedOAuthIdentity, OAuthError> {
        let identity = self.verify_access_token(token).await?;
        if identity.has_scope(READ_SCOPE) && !identity.has_scope(LINK_SCOPE) {
            Ok(identity)
        } else {
            Err(OAuthError::InsufficientScope)
        }
    }

    pub(crate) async fn verify_link_token(
        &self,
        token: &str,
        client_id: &str,
    ) -> Result<VerifiedOAuthIdentity, OAuthError> {
        let identity = self.verify_access_token(token).await?;
        if identity.client_id == client_id && identity.scopes == [LINK_SCOPE] {
            Ok(identity)
        } else {
            Err(OAuthError::InvalidToken)
        }
    }

    async fn verify_access_token(&self, token: &str) -> Result<VerifiedOAuthIdentity, OAuthError> {
        let header = decode_header(token).map_err(|_| OAuthError::InvalidToken)?;
        let kid = header.kid.as_deref().ok_or(OAuthError::InvalidToken)?;
        if kid.is_empty()
            || header.alg != Algorithm::ES256
            || header.crit.is_some()
            || !header.typ.as_deref().is_some_and(|value| {
                value.eq_ignore_ascii_case("at+jwt")
                    || value.eq_ignore_ascii_case("application/at+jwt")
            })
        {
            return Err(OAuthError::InvalidToken);
        }

        // 未確認のkidを受け取るたびに外部フェッチすると過負荷になるため、鍵は一定時間再利用する。
        let key = {
            let mut cache = self.0.cache.lock().await;
            if cache
                .as_ref()
                .is_none_or(|(fetched_at, _)| fetched_at.elapsed() >= JWKS_CACHE_AGE)
            {
                let jwks = self.fetch_jwks().await?;
                *cache = Some((Instant::now(), jwks));
            }
            let mut keys = cache
                .as_ref()
                .unwrap()
                .1
                .keys
                .iter()
                .filter(|key| key.common.key_id.as_deref() == Some(kid));
            let key = keys.next().ok_or(OAuthError::InvalidToken)?;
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
                return Err(OAuthError::InvalidToken);
            }
            DecodingKey::from_jwk(key).map_err(|_| OAuthError::InvalidToken)?
        };
        verify_claims(token, &key, self.issuer(), self.resource().as_str())
    }

    async fn fetch_jwks(&self) -> Result<JwkSet, OAuthError> {
        let offline = |_| OAuthError::Unavailable;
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
                return Err(OAuthError::Unavailable);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| OAuthError::Unavailable)
    }
}

fn verify_claims(
    token: &str,
    key: &DecodingKey,
    issuer: &str,
    resource: &str,
) -> Result<VerifiedOAuthIdentity, OAuthError> {
    let mut validation = Validation::new(Algorithm::ES256);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[resource]);
    validation.validate_nbf = true;
    validation.leeway = 5;
    let claims = decode::<AccessTokenClaims>(token, key, &validation)
        .map_err(|_| OAuthError::InvalidToken)?
        .claims;
    if !claims.aud.matches_exactly(resource) || claims.sub.is_empty() || claims.cnf.is_some() {
        return Err(OAuthError::InvalidToken);
    }
    let client_id = match (claims.client_id, claims.azp) {
        (Some(client_id), Some(azp)) if client_id == azp && !client_id.trim().is_empty() => {
            client_id
        }
        (Some(client_id), None) | (None, Some(client_id)) if !client_id.trim().is_empty() => {
            client_id
        }
        _ => return Err(OAuthError::InvalidToken),
    };
    Ok(VerifiedOAuthIdentity {
        issuer: issuer.to_owned(),
        subject: claims.sub,
        client_id,
        scopes: claims
            .scope
            .unwrap_or_default()
            .split_ascii_whitespace()
            .map(str::to_owned)
            .collect(),
    })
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

#[cfg(test)]
pub(super) async fn with_test_keys(oauth: &McpOAuth, jwks: JwkSet) {
    *oauth.0.cache.lock().await = Some((Instant::now(), jwks));
}
