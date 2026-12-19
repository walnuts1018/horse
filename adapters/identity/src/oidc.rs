use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{error::Error, fmt};

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use diesel::{ExpressionMethods, OptionalExtension, QueryDsl, result::Error as DieselError};
use diesel_async::{AsyncPgConnection, RunQueryDsl, pooled_connection::bb8::Pool};
use horse_postgres_common::schema::public::{members, oidc_sessions, oidc_states};
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, IssuerUrl, JsonWebKeySet, Nonce, OAuth2TokenResponse, PkceCodeChallenge,
    RedirectUrl, Scope, TokenResponse,
    core::{
        CoreAuthenticationFlow, CoreClient, CoreJsonWebKey, CoreProviderMetadata,
        CoreRequestTokenError,
    },
    reqwest,
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

use crate::SESSION_COOKIE_NAME;

const STATE_COOKIE_NAME: &str = "horse_oidc_state";
const STATE_LIFETIME: ChronoDuration = ChronoDuration::minutes(10);
const SESSION_LIFETIME: ChronoDuration = ChronoDuration::hours(24);
const JWKS_TTL: Duration = Duration::from_secs(3600);
const JWKS_REFRESH_COOLDOWN: Duration = Duration::from_secs(10);

type OidcClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
    EndpointMaybeSet,
>;

#[derive(Clone)]
pub struct AuthConfig {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_url: String,
    pub public_origin: String,
    pub frontend_origin: String,
    /// IDトークンの `aud` にクライアントID以外で許可する値。空ならクライアントID以外は拒否する。
    pub allowed_audiences: Vec<String>,
}

#[derive(Clone)]
pub struct AuthService {
    pool: Pool<AsyncPgConnection>,
    client: OidcClient,
    jwks: Arc<tokio::sync::Mutex<JwksCache>>,
    http_client: reqwest::Client,
    config: AuthConfig,
    secure_cookie: bool,
}

struct JwksCache {
    provider: CoreProviderMetadata,
    client: Arc<OidcClient>,
    fetched_at: Instant,
    last_attempt: Option<Instant>,
}

impl JwksCache {
    async fn verification_client(
        &mut self,
        rejected: Option<&Arc<OidcClient>>,
        http_client: &reqwest::Client,
        config: &AuthConfig,
    ) -> Result<Arc<OidcClient>, OidcError> {
        let expired = self.fetched_at.elapsed() >= JWKS_TTL;
        if !expired && rejected.is_none_or(|client| !Arc::ptr_eq(client, &self.client)) {
            return Ok(self.client.clone());
        }
        if self
            .last_attempt
            .is_some_and(|at| at.elapsed() < JWKS_REFRESH_COOLDOWN)
        {
            return if expired {
                Err(OidcError::TransientProvider(
                    "JWKS refresh temporarily unavailable".to_owned(),
                ))
            } else {
                Ok(self.client.clone())
            };
        }
        self.last_attempt = Some(Instant::now());
        let jwks =
            JsonWebKeySet::<CoreJsonWebKey>::fetch_async(self.provider.jwks_uri(), http_client)
                .await;
        self.last_attempt = Some(Instant::now());
        let jwks = jwks.map_err(|error| OidcError::TransientProvider(error.to_string()))?;
        let provider = self.provider.clone().set_jwks(jwks);
        let client = provider_client(provider.clone(), config)?;
        self.provider = provider;
        self.client = Arc::new(client);
        self.fetched_at = Instant::now();
        Ok(self.client.clone())
    }
}

fn provider_client(
    provider: CoreProviderMetadata,
    config: &AuthConfig,
) -> Result<OidcClient, OidcError> {
    let token_url = provider
        .token_endpoint()
        .cloned()
        .ok_or_else(|| OidcError::Provider("provider has no token endpoint".to_owned()))?;
    Ok(CoreClient::from_provider_metadata(
        provider,
        ClientId::new(config.client_id.clone()),
        (!config.client_secret.is_empty()).then(|| ClientSecret::new(config.client_secret.clone())),
    )
    .set_token_uri(token_url)
    .set_redirect_uri(
        RedirectUrl::new(config.redirect_url.clone())
            .map_err(|error| OidcError::Provider(error.to_string()))?,
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: &'static str,
    pub value: String,
    pub path: &'static str,
    pub expires_at: Option<DateTime<Utc>>,
    pub max_age_seconds: Option<i64>,
    pub http_only: bool,
    pub secure: bool,
    pub same_site_lax: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginStart {
    pub authorization_url: String,
    pub state_cookie: Cookie,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OidcResult {
    pub redirect_to: String,
    pub session_cookie: Cookie,
}

#[derive(Debug)]
pub enum OidcError {
    IncompleteConfiguration(Vec<&'static str>),
    Provider(String),
    TransientProvider(String),
    Database(DieselError),
    Pool(String),
    InvalidResponse,
    InvalidState,
    InvalidGrant { redirect_to: String },
    AuthenticationFailed,
    SessionExpired,
}

impl fmt::Display for OidcError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl Error for OidcError {}

/// 認証設定の検証エラー。
/// OIDC設定の欠落と、CookieのSecure属性を決めるPUBLIC_ORIGINの不正を区別する。
#[derive(Debug)]
pub enum AuthConfigError {
    IncompleteConfiguration(Vec<&'static str>),
    InvalidPublicOrigin(String),
    InsecurePublicOrigin(String),
    Oidc(OidcError),
}

impl fmt::Display for AuthConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteConfiguration(fields) => {
                write!(
                    formatter,
                    "incomplete authentication configuration: {fields:?}"
                )
            }
            Self::InvalidPublicOrigin(origin) => {
                write!(formatter, "invalid PUBLIC_ORIGIN: {origin}")
            }
            Self::InsecurePublicOrigin(origin) => write!(
                formatter,
                "PUBLIC_ORIGIN must use HTTPS unless it is localhost or 127.0.0.1: {origin}"
            ),
            Self::Oidc(error) => write!(formatter, "{error}"),
        }
    }
}

impl Error for AuthConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Oidc(error) => Some(error),
            _ => None,
        }
    }
}

impl From<OidcError> for AuthConfigError {
    fn from(error: OidcError) -> Self {
        Self::Oidc(error)
    }
}

/// PUBLIC_ORIGINはCookieのSecure属性とOrigin照合に使う。
/// 不正な値を非Secure Cookieへフォールバックさせると、本番でセッションCookieが平文経路に流れるため、
/// 起動時にURLとして妥当か、HTTPS(ローカル開発のHTTPを除く)かを検証する。
fn secure_cookie_for_public_origin(public_origin: &str) -> Result<bool, AuthConfigError> {
    let origin = Url::parse(public_origin)
        .map_err(|_| AuthConfigError::InvalidPublicOrigin(public_origin.to_owned()))?;
    match (origin.scheme(), origin.host_str()) {
        ("https", Some(_)) => Ok(true),
        ("http", Some("localhost" | "127.0.0.1")) => Ok(false),
        _ => Err(AuthConfigError::InsecurePublicOrigin(
            public_origin.to_owned(),
        )),
    }
}

impl AuthService {
    pub async fn new(
        pool: Pool<AsyncPgConnection>,
        config: AuthConfig,
    ) -> Result<Option<Self>, AuthConfigError> {
        let mut missing = Vec::new();
        if config.issuer_url.is_empty() {
            missing.push("issuer URL");
        }
        if config.client_id.is_empty() {
            missing.push("client ID");
        }
        if config.redirect_url.is_empty() {
            missing.push("redirect URL");
        }
        if missing.len() == 3 {
            return Ok(None);
        }
        if !missing.is_empty() {
            return Err(AuthConfigError::IncompleteConfiguration(missing));
        }
        let secure_cookie = secure_cookie_for_public_origin(&config.public_origin)?;

        let http_client = reqwest::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|error| OidcError::Provider(error.to_string()))?;
        let issuer = IssuerUrl::new(config.issuer_url.clone())
            .map_err(|error| OidcError::Provider(error.to_string()))?;
        let provider = CoreProviderMetadata::discover_async(issuer, &http_client)
            .await
            .map_err(|error| OidcError::Provider(error.to_string()))?;
        let client = provider_client(provider.clone(), &config)?;
        let jwks = Arc::new(tokio::sync::Mutex::new(JwksCache {
            provider,
            client: Arc::new(client.clone()),
            fetched_at: Instant::now(),
            last_attempt: None,
        }));

        Ok(Some(Self {
            pool,
            client,
            jwks,
            http_client,
            config,
            secure_cookie,
        }))
    }

    pub async fn login(&self, return_to: Option<&str>) -> Result<LoginStart, OidcError> {
        let now = Utc::now();
        let expires_at = now + STATE_LIFETIME;
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (authorization_url, state, nonce) = self
            .client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .add_scope(Scope::new("openid".to_owned()))
            .add_scope(Scope::new("profile".to_owned()))
            .add_scope(Scope::new("email".to_owned()))
            .set_pkce_challenge(challenge)
            .url();
        let redirect_to = safe_redirect(return_to.unwrap_or_default());
        let verifier = verifier.secret().to_owned();
        let nonce = nonce.secret().to_owned();
        let state_hash = hash(state.secret());
        let mut conn = self.connection().await?;
        use oidc_states::dsl as states;
        // 期限切れの掃除で保持ロック時間が伸びないよう、1回の削除件数を区切る。
        let expired_states = oidc_states::table
            .filter(states::expires_at.lt(now))
            .select(states::state_hash)
            .limit(100)
            .load::<Vec<u8>>(&mut conn)
            .await
            .map_err(OidcError::Database)?;
        if !expired_states.is_empty() {
            diesel::delete(oidc_states::table.filter(states::state_hash.eq_any(expired_states)))
                .execute(&mut conn)
                .await
                .map_err(OidcError::Database)?;
        }
        diesel::insert_into(oidc_states::table)
            .values((
                states::state_hash.eq(state_hash),
                states::nonce.eq(nonce),
                states::verifier.eq(verifier),
                states::redirect_to.eq(redirect_to),
                states::expires_at.eq(expires_at),
            ))
            .execute(&mut conn)
            .await
            .map_err(OidcError::Database)?;

        Ok(LoginStart {
            authorization_url: authorization_url.to_string(),
            state_cookie: Cookie {
                name: STATE_COOKIE_NAME,
                value: state.secret().to_owned(),
                path: "/auth/callback",
                expires_at: Some(expires_at),
                max_age_seconds: Some(600),
                http_only: true,
                secure: self.secure_cookie,
                same_site_lax: true,
            },
        })
    }

    pub async fn callback(
        &self,
        state: &str,
        code: &str,
        state_cookie: Option<&str>,
    ) -> Result<OidcResult, OidcError> {
        if state.is_empty() || code.is_empty() {
            return Err(OidcError::InvalidResponse);
        }
        let Some(state_cookie) = state_cookie else {
            return Err(OidcError::InvalidState);
        };
        if state_cookie.len() != state.len()
            || !bool::from(state_cookie.as_bytes().ct_eq(state.as_bytes()))
        {
            return Err(OidcError::InvalidState);
        }

        let now = Utc::now();
        let state_hash = hash(state);
        let mut conn = self.connection().await?;
        use oidc_states::dsl as states;
        let state_record = diesel::delete(
            oidc_states::table
                .filter(states::state_hash.eq(state_hash))
                .filter(states::expires_at.gt(now)),
        )
        .returning((states::nonce, states::verifier, states::redirect_to))
        .get_result::<(String, String, String)>(&mut conn)
        .await
        .optional()
        .map_err(OidcError::Database)?
        .ok_or(OidcError::InvalidState)?;
        drop(conn);
        let (nonce, verifier, redirect_to) = state_record;
        let redirect_to = safe_redirect(&redirect_to);

        let token = self
            .client
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .set_pkce_verifier(openidconnect::PkceCodeVerifier::new(verifier));
        let token = token
            .request_async(&self.http_client)
            .await
            .map_err(|error| match error {
                CoreRequestTokenError::ServerResponse(response)
                    if response.error().to_string() == "invalid_grant" =>
                {
                    OidcError::InvalidGrant {
                        redirect_to: redirect_to.clone(),
                    }
                }
                error => OidcError::TransientProvider(error.to_string()),
            })?;
        let id_token = token.id_token().ok_or_else(|| {
            tracing::warn!(reason = "missing_id_token", "OIDC callback rejected");
            OidcError::AuthenticationFailed
        })?;
        let nonce = Nonce::new(nonce);
        let client = self.verification_client(None).await?;
        let verify = |client: &OidcClient| {
            let allowed_audiences = self.config.allowed_audiences.clone();
            let verifier = client
                .id_token_verifier()
                // 追加audを無条件に許可すると別クライアント向けのトークンを受け入れるため、設定された値だけを許可する。
                .set_other_audience_verifier_fn(move |audience| {
                    allowed_audiences
                        .iter()
                        .any(|allowed| allowed.as_str() == **audience)
                });
            id_token.claims(&verifier, &nonce)
        };
        let claims = match verify(&client) {
            Err(error) if should_refresh_for_claims_error(&error) => {
                let refreshed = self.verification_client(Some(&client)).await?;
                verify(&refreshed)
            }
            result => result,
        }
        .map_err(|error| {
            tracing::warn!(
                reason = claims_error_reason(&error),
                "OIDC callback rejected"
            );
            OidcError::AuthenticationFailed
        })?;
        if !valid_authorized_party(
            claims.audiences(),
            claims.authorized_party(),
            &openidconnect::ClientId::new(self.config.client_id.clone()),
        ) {
            tracing::warn!(
                reason = "invalid_authorized_party",
                "OIDC callback rejected"
            );
            return Err(OidcError::AuthenticationFailed);
        }
        let subject = claims.subject().as_str().to_owned();
        if subject.is_empty() {
            tracing::warn!(reason = "empty_subject", "OIDC callback rejected");
            return Err(OidcError::AuthenticationFailed);
        }
        let display_name = claims
            .name()
            .and_then(|name| name.get(None))
            .map(|name| name.as_str())
            .filter(|name| !name.is_empty())
            .or_else(|| claims.preferred_username().map(|name| name.as_str()))
            .filter(|name| !name.is_empty())
            .or_else(|| claims.email().map(|email| email.as_str()))
            .filter(|name| !name.is_empty())
            .unwrap_or(&subject)
            .to_owned();

        let id_token_expiry = claims.expiration();
        let token_expiry = token
            .expires_in()
            .and_then(|ttl| ChronoDuration::from_std(ttl).ok())
            .map(|ttl| Utc::now() + ttl);
        let mut expiry = std::cmp::min(Utc::now() + SESSION_LIFETIME, id_token_expiry);
        if let Some(token_expiry) = token_expiry {
            expiry = std::cmp::min(expiry, token_expiry);
        }
        if expiry <= Utc::now() {
            tracing::warn!(reason = "expired_session", "OIDC callback rejected");
            return Err(OidcError::SessionExpired);
        }

        let mut conn = self.connection().await?;
        let member_id = diesel::insert_into(members::table)
            .values((
                members::id.eq(Uuid::new_v4()),
                members::oidc_subject.eq(&subject),
                members::display_name.eq(&display_name),
            ))
            .on_conflict(members::oidc_subject)
            .do_update()
            .set(members::display_name.eq(diesel::upsert::excluded(members::display_name)))
            .returning(members::id)
            .get_result::<Uuid>(&mut conn)
            .await
            .map_err(OidcError::Database)?;

        let session_token = CsrfToken::new_random().secret().to_owned();
        // 期限切れの掃除で保持ロック時間が伸びないよう、1回の削除件数を区切る。
        let expired_sessions = oidc_sessions::table
            .filter(oidc_sessions::expiry.lt(now))
            .select(oidc_sessions::token_hash)
            .limit(100)
            .load::<Vec<u8>>(&mut conn)
            .await
            .map_err(OidcError::Database)?;
        if !expired_sessions.is_empty() {
            diesel::delete(
                oidc_sessions::table.filter(oidc_sessions::token_hash.eq_any(expired_sessions)),
            )
            .execute(&mut conn)
            .await
            .map_err(OidcError::Database)?;
        }
        diesel::insert_into(oidc_sessions::table)
            .values((
                oidc_sessions::token_hash.eq(hash(&session_token)),
                oidc_sessions::member_id.eq(member_id),
                oidc_sessions::expiry.eq(expiry),
            ))
            .execute(&mut conn)
            .await
            .map_err(OidcError::Database)?;

        Ok(OidcResult {
            redirect_to,
            session_cookie: Cookie {
                name: SESSION_COOKIE_NAME,
                value: session_token,
                path: "/",
                expires_at: Some(expiry),
                max_age_seconds: None,
                http_only: true,
                secure: self.secure_cookie,
                same_site_lax: true,
            },
        })
    }

    pub fn state_cookie_clear(&self) -> Cookie {
        Cookie {
            name: STATE_COOKIE_NAME,
            value: String::new(),
            path: "/auth/callback",
            expires_at: None,
            max_age_seconds: Some(-1),
            http_only: true,
            secure: self.secure_cookie,
            same_site_lax: true,
        }
    }

    pub fn session_cookie_clear(&self) -> Cookie {
        Cookie {
            name: SESSION_COOKIE_NAME,
            value: String::new(),
            path: "/",
            expires_at: None,
            max_age_seconds: Some(-1),
            http_only: true,
            secure: self.secure_cookie,
            same_site_lax: true,
        }
    }

    pub fn accepts_origin(&self, origin: &str) -> bool {
        [&self.config.public_origin, &self.config.frontend_origin]
            .into_iter()
            .any(|expected| crate::origins_match(origin, expected))
    }

    async fn verification_client(
        &self,
        rejected: Option<&Arc<OidcClient>>,
    ) -> Result<Arc<OidcClient>, OidcError> {
        // 複数のコールバックが同じ鍵セットで検証に失敗しても、JWKS取得は一度に1件に制限する。
        self.jwks
            .lock()
            .await
            .verification_client(rejected, &self.http_client, &self.config)
            .await
    }

    async fn connection(
        &self,
    ) -> Result<
        diesel_async::pooled_connection::bb8::PooledConnection<'_, AsyncPgConnection>,
        OidcError,
    > {
        self.pool
            .get()
            .await
            .map_err(|error| OidcError::Pool(error.to_string()))
    }
}

fn should_refresh_for_claims_error(error: &openidconnect::ClaimsVerificationError) -> bool {
    matches!(
        error,
        openidconnect::ClaimsVerificationError::SignatureVerification(
            openidconnect::SignatureVerificationError::NoMatchingKey
                | openidconnect::SignatureVerificationError::CryptoError(_)
        )
    )
}

fn valid_authorized_party(
    audiences: &[openidconnect::Audience],
    authorized_party: Option<&openidconnect::ClientId>,
    client_id: &openidconnect::ClientId,
) -> bool {
    authorized_party.is_none_or(|authorized_party| authorized_party == client_id)
        && (audiences.len() <= 1 || authorized_party.is_some())
}

fn claims_error_reason(error: &openidconnect::ClaimsVerificationError) -> &'static str {
    use openidconnect::ClaimsVerificationError;

    match error {
        ClaimsVerificationError::Expired(_) => "expired_claims",
        ClaimsVerificationError::InvalidAudience(_) => "invalid_audience",
        ClaimsVerificationError::InvalidAuthContext(_) => "invalid_auth_context",
        ClaimsVerificationError::InvalidAuthTime(_) => "invalid_auth_time",
        ClaimsVerificationError::InvalidIssuer(_) => "invalid_issuer",
        ClaimsVerificationError::InvalidNonce(_) => "invalid_nonce",
        ClaimsVerificationError::InvalidSubject(_) => "invalid_subject",
        ClaimsVerificationError::Other(_) => "other_claims_error",
        ClaimsVerificationError::SignatureVerification(_) => "signature_verification",
        ClaimsVerificationError::Unsupported(_) => "unsupported_claims",
        _ => "unknown_claims_error",
    }
}

fn hash(value: &str) -> Vec<u8> {
    Sha256::digest(value.as_bytes()).to_vec()
}

fn safe_redirect(value: &str) -> String {
    if value.is_empty()
        || !value.starts_with('/')
        || value.starts_with("//")
        || value.contains('\\')
        || value.chars().any(char::is_control)
    {
        return "/".to_owned();
    }
    let Ok(parsed) = Url::parse(&format!("https://horse.invalid{value}")) else {
        return "/".to_owned();
    };
    if parsed.host_str() != Some("horse.invalid") {
        return "/".to_owned();
    }
    let path = parsed.path();
    // URLの正規化でドットセグメントが除去されると、パスが二重スラッシュから始まる場合がある。
    if !path.starts_with('/') || path.starts_with("//") {
        return "/".to_owned();
    }
    let query = parsed
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    format!("{path}{query}")
}

#[cfg(test)]
mod tests {
    use super::{
        AuthConfigError, safe_redirect, secure_cookie_for_public_origin, valid_authorized_party,
    };
    use openidconnect::{Audience, ClientId};

    #[test]
    fn public_origin_requires_https_except_for_loopback_development() {
        assert!(secure_cookie_for_public_origin("https://horse.example").unwrap());
        assert!(!secure_cookie_for_public_origin("http://localhost:3000").unwrap());
        assert!(!secure_cookie_for_public_origin("http://127.0.0.1:8080").unwrap());
        assert!(matches!(
            secure_cookie_for_public_origin("http://horse.example"),
            Err(AuthConfigError::InsecurePublicOrigin(_))
        ));
        assert!(matches!(
            secure_cookie_for_public_origin("not a url"),
            Err(AuthConfigError::InvalidPublicOrigin(_))
        ));
    }

    #[tokio::test]
    async fn rejected_key_set_is_refreshed_and_concurrent_rejections_reuse_it() {
        use super::*;
        use openidconnect::{
            AuthUrl, EmptyAdditionalProviderMetadata, JsonWebKey, JsonWebKeySetUrl, TokenUrl,
        };
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut connection, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(connection.read_u8().await.unwrap());
            }
            assert!(request.starts_with(b"GET /keys "));
            let body = r#"{"keys":[{"kty":"RSA","kid":"rotated","n":"AQ","e":"AQAB"}]}"#;
            connection.write_all(format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            ).as_bytes()).await.unwrap();
        });
        let provider = CoreProviderMetadata::new(
            IssuerUrl::new(origin.clone()).unwrap(),
            AuthUrl::new(format!("{origin}/authorize")).unwrap(),
            JsonWebKeySetUrl::new(format!("{origin}/keys")).unwrap(),
            vec![],
            vec![],
            vec![],
            EmptyAdditionalProviderMetadata {},
        )
        .set_token_endpoint(Some(TokenUrl::new(format!("{origin}/token")).unwrap()));
        let config = AuthConfig {
            issuer_url: origin.clone(),
            client_id: "horse-client".to_owned(),
            client_secret: String::new(),
            redirect_url: format!("{origin}/auth/callback"),
            public_origin: origin.clone(),
            frontend_origin: origin,
            allowed_audiences: Vec::new(),
        };
        let http_client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let old = Arc::new(provider_client(provider.clone(), &config).unwrap());
        let mut cache = JwksCache {
            provider,
            client: old.clone(),
            fetched_at: Instant::now(),
            last_attempt: None,
        };
        let refreshed = cache
            .verification_client(Some(&old), &http_client, &config)
            .await
            .unwrap();
        server.await.unwrap();
        assert!(!Arc::ptr_eq(&old, &refreshed));
        let keys = cache.provider.jwks().keys();
        assert_eq!(keys[0].key_id().unwrap().as_str(), "rotated");
        for rejected in [&old, &refreshed] {
            let reused = cache
                .verification_client(Some(rejected), &http_client, &config)
                .await
                .unwrap();
            assert!(Arc::ptr_eq(&refreshed, &reused));
        }
    }

    #[test]
    fn safe_redirect_preserves_local_paths_and_rejects_external_destinations() {
        assert_eq!(
            safe_redirect("/households/abc/ledger?tab=accounts"),
            "/households/abc/ledger?tab=accounts"
        );
        for unsafe_redirect in [
            "https://attacker.example",
            "//attacker.example",
            "/\\attacker",
            "/section/..//",
        ] {
            assert_eq!(safe_redirect(unsafe_redirect), "/");
        }
    }

    #[test]
    fn authorized_party_matches_client_for_single_and_multiple_audiences() {
        let client_id = ClientId::new("horse-client".to_owned());
        let other_client_id = ClientId::new("other-client".to_owned());
        let single_audience = vec![Audience::new("horse-client".to_owned())];
        let multiple_audiences = vec![
            Audience::new("horse-client".to_owned()),
            Audience::new("trusted-api".to_owned()),
        ];

        assert!(valid_authorized_party(&single_audience, None, &client_id));
        assert!(valid_authorized_party(
            &multiple_audiences,
            Some(&client_id),
            &client_id
        ));
        assert!(!valid_authorized_party(
            &multiple_audiences,
            None,
            &client_id
        ));
        assert!(!valid_authorized_party(
            &multiple_audiences,
            Some(&other_client_id),
            &client_id
        ));
        assert!(!valid_authorized_party(
            &single_audience,
            Some(&other_client_id),
            &client_id
        ));
    }
}
