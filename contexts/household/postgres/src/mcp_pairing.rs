use chrono::{DateTime, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{Binary, Bool, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    AsyncPgConnection, PgPool,
    mcp_grants::{OAuthIdentity, observe_client_in_transaction},
};

#[derive(Clone)]
pub struct McpPairing {
    pool: PgPool,
    issuer: String,
}

#[derive(Debug)]
pub enum PairingError {
    InvalidInput,
    SessionNotFound,
    Unavailable,
    SubjectAlreadyLinked,
    Pool(String),
    Database(DieselError),
}

impl From<DieselError> for PairingError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

pub struct IssuedPairing {
    pub id: Uuid,
    pub code: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Eq, PartialEq, QueryableByName)]
pub struct PairingStatus {
    #[diesel(sql_type = SqlUuid)]
    pub id: Uuid,
    #[diesel(sql_type = Nullable<Text>)]
    pub client_id: Option<String>,
    #[diesel(sql_type = Timestamptz)]
    pub expires_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct Member {
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = Timestamptz)]
    expiry: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct Candidate {
    #[diesel(sql_type = Text)]
    subject: String,
    #[diesel(sql_type = Text)]
    client_id: String,
}

#[derive(QueryableByName)]
struct MatchesOwner {
    #[diesel(sql_type = Bool)]
    matches_owner: bool,
}

impl McpPairing {
    pub fn new(pool: PgPool, issuer: String) -> Result<Self, PairingError> {
        if !valid_identifier(&issuer) {
            return Err(PairingError::InvalidInput);
        }
        Ok(Self { pool, issuer })
    }

    pub async fn issue(&self, session_hash: &[u8; 32]) -> Result<IssuedPairing, PairingError> {
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        conn.transaction(async |conn| {
            let session = lock_session(conn, session_hash).await?;
            let id = Uuid::new_v4();
            let code = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
            let hash = code_hash(&code).ok_or(PairingError::InvalidInput)?;
            let pairing = sql_query(
                "INSERT INTO mcp_oauth_pairings (issuer, member_id, session_hash, id, code_hash, expires_at) \
                 VALUES ($1, $2, $3, $4, $5, LEAST(clock_timestamp() + interval '5 minutes', $6)) \
                 ON CONFLICT (issuer, member_id) DO UPDATE \
                 SET session_hash = EXCLUDED.session_hash, id = EXCLUDED.id, code_hash = EXCLUDED.code_hash, \
                     expires_at = EXCLUDED.expires_at, subject = NULL, client_id = NULL \
                 RETURNING id, client_id, expires_at",
            )
            .bind::<Text, _>(&self.issuer)
            .bind::<SqlUuid, _>(session.member_id)
            .bind::<Binary, _>(session_hash.as_slice())
            .bind::<SqlUuid, _>(id)
            .bind::<Binary, _>(hash.as_slice())
            .bind::<Timestamptz, _>(session.expiry)
            .get_result::<PairingStatus>(conn)
            .await?;
            Ok(IssuedPairing { id, code, expires_at: pairing.expires_at })
        })
        .await
    }

    /// The caller supplies the identity authenticated by the configured MCP gateway.
    pub async fn submit(
        &self,
        code: &str,
        identity: OAuthIdentity<'_>,
    ) -> Result<(), PairingError> {
        let hash = code_hash(code).ok_or(PairingError::Unavailable)?;
        if identity.issuer != self.issuer
            || !valid_identifier(identity.subject)
            || !valid_identifier(identity.client_id)
        {
            return Err(PairingError::InvalidInput);
        }
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        let accepted = sql_query(
            "UPDATE mcp_oauth_pairings p SET code_hash = NULL, subject = $3, client_id = $4 \
             FROM oidc_sessions s \
             WHERE p.issuer = $1 AND p.code_hash = $2 AND p.expires_at > clock_timestamp() \
               AND s.token_hash = p.session_hash AND s.member_id = p.member_id \
               AND s.expiry > clock_timestamp()",
        )
        .bind::<Text, _>(&self.issuer)
        .bind::<Binary, _>(hash.as_slice())
        .bind::<Text, _>(identity.subject)
        .bind::<Text, _>(identity.client_id)
        .execute(&mut conn)
        .await?;
        if accepted == 1 {
            Ok(())
        } else {
            Err(PairingError::Unavailable)
        }
    }

    pub async fn status(
        &self,
        session_hash: &[u8; 32],
    ) -> Result<Option<PairingStatus>, PairingError> {
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        sql_query(
            "SELECT p.id, p.client_id, p.expires_at FROM mcp_oauth_pairings p \
             JOIN oidc_sessions s ON s.token_hash = p.session_hash AND s.member_id = p.member_id \
             WHERE p.issuer = $1 AND p.session_hash = $2 \
               AND LEAST(p.expires_at, s.expiry) > clock_timestamp()",
        )
        .bind::<Text, _>(&self.issuer)
        .bind::<Binary, _>(session_hash.as_slice())
        .get_result(&mut conn)
        .await
        .optional()
        .map_err(Into::into)
    }

    pub async fn approve(&self, session_hash: &[u8; 32], id: Uuid) -> Result<(), PairingError> {
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        conn.transaction(async |conn| {
            let session = lock_session(conn, session_hash).await?;
            let candidate = sql_query(
                "DELETE FROM mcp_oauth_pairings \
                 WHERE issuer = $1 AND member_id = $2 AND session_hash = $3 AND id = $4 \
                   AND subject IS NOT NULL AND expires_at > clock_timestamp() \
                 RETURNING subject, client_id",
            )
            .bind::<Text, _>(&self.issuer)
            .bind::<SqlUuid, _>(session.member_id)
            .bind::<Binary, _>(session_hash.as_slice())
            .bind::<SqlUuid, _>(id)
            .get_result::<Candidate>(conn)
            .await
            .optional()?
            .ok_or(PairingError::Unavailable)?;

            // 連携解除で世帯への許可を削除した後も、同じ発行者のsubjectを別ユーザーに割り当てない。
            sql_query(
                "INSERT INTO mcp_oauth_pairing_owners (issuer, subject, member_id) VALUES ($1, $2, $3) \
                 ON CONFLICT (issuer, subject) DO NOTHING",
            )
            .bind::<Text, _>(&self.issuer)
            .bind::<Text, _>(&candidate.subject)
            .bind::<SqlUuid, _>(session.member_id)
            .execute(conn)
            .await?;
            let owns_subject = sql_query(
                "SELECT COALESCE(member_id = $3, false) AS matches_owner FROM mcp_oauth_pairing_owners \
                 WHERE issuer = $1 AND subject = $2 FOR SHARE",
            )
            .bind::<Text, _>(&self.issuer)
            .bind::<Text, _>(&candidate.subject)
            .bind::<SqlUuid, _>(session.member_id)
            .get_result::<MatchesOwner>(conn)
            .await?
            .matches_owner;
            if !owns_subject {
                return Err(PairingError::SubjectAlreadyLinked);
            }

            sql_query(
                "INSERT INTO mcp_oauth_subject_links (issuer, subject, member_id) VALUES ($1, $2, $3) \
                 ON CONFLICT DO NOTHING",
            )
            .bind::<Text, _>(&self.issuer)
            .bind::<Text, _>(&candidate.subject)
            .bind::<SqlUuid, _>(session.member_id)
            .execute(conn)
            .await?;
            let linked = sql_query(
                "SELECT EXISTS (SELECT 1 FROM mcp_oauth_subject_links \
                   WHERE issuer = $1 AND subject = $2 AND member_id = $3) AS matches_owner",
            )
            .bind::<Text, _>(&self.issuer)
            .bind::<Text, _>(&candidate.subject)
            .bind::<SqlUuid, _>(session.member_id)
            .get_result::<MatchesOwner>(conn)
            .await?
            .matches_owner;
            if !linked {
                return Err(PairingError::SubjectAlreadyLinked);
            }

            observe_client_in_transaction(conn, &OAuthIdentity {
                issuer: &self.issuer,
                subject: &candidate.subject,
                client_id: &candidate.client_id,
            }).await?;
            Ok(())
        }).await
    }

    pub async fn cancel(&self, session_hash: &[u8; 32], id: Uuid) -> Result<bool, PairingError> {
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        sql_query(
            "DELETE FROM mcp_oauth_pairings p USING oidc_sessions s \
             WHERE p.issuer = $1 AND p.session_hash = $2 AND p.id = $3 \
               AND s.token_hash = p.session_hash AND s.member_id = p.member_id \
               AND s.expiry > clock_timestamp()",
        )
        .bind::<Text, _>(&self.issuer)
        .bind::<Binary, _>(session_hash.as_slice())
        .bind::<SqlUuid, _>(id)
        .execute(&mut conn)
        .await
        .map(|deleted| deleted == 1)
        .map_err(Into::into)
    }
}

async fn lock_session(
    conn: &mut AsyncPgConnection,
    session_hash: &[u8; 32],
) -> Result<Member, PairingError> {
    sql_query(
        "SELECT member_id, expiry FROM oidc_sessions \
         WHERE token_hash = $1 AND expiry > clock_timestamp() FOR SHARE",
    )
    .bind::<Binary, _>(session_hash.as_slice())
    .get_result(conn)
    .await
    .optional()?
    .ok_or(PairingError::SessionNotFound)
}

fn code_hash(code: &str) -> Option<[u8; 32]> {
    if code.len() != 64 || !code.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut hasher = Sha256::new();
    hasher.update(b"horse-mcp-pairing-v1\0");
    hasher.update(code.as_bytes());
    Some(hasher.finalize().into())
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn pool_error(error: diesel_async::pooled_connection::bb8::RunError) -> PairingError {
    PairingError::Pool(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER: &str = "https://issuer.example";

    fn identity<'a>(subject: &'a str, client_id: &'a str) -> OAuthIdentity<'a> {
        OAuthIdentity {
            issuer: ISSUER,
            subject,
            client_id,
        }
    }

    async fn add_member(conn: &mut AsyncPgConnection, subject: &str) -> Uuid {
        let id = Uuid::new_v4();
        sql_query("INSERT INTO members (id, oidc_subject, display_name) VALUES ($1, $2, $2)")
            .bind::<SqlUuid, _>(id)
            .bind::<Text, _>(subject)
            .execute(conn)
            .await
            .unwrap();
        id
    }

    async fn add_session(conn: &mut AsyncPgConnection, member_id: Uuid, hash: &[u8; 32]) {
        sql_query(
            "INSERT INTO oidc_sessions (token_hash, member_id, expiry) \
             VALUES ($1, $2, clock_timestamp() + interval '1 hour')",
        )
        .bind::<Binary, _>(hash.as_slice())
        .bind::<SqlUuid, _>(member_id)
        .execute(conn)
        .await
        .unwrap();
    }

    async fn exercise(pool: PgPool) {
        let pairing = McpPairing::new(pool.clone(), ISSUER.into()).unwrap();
        let alice_cookie = [1_u8; 32];
        let other_alice_cookie = [2_u8; 32];
        let bob_cookie = [3_u8; 32];
        let mut conn = pool.get().await.unwrap();
        let alice = add_member(&mut conn, "alice-zitadel").await;
        let bob = add_member(&mut conn, "bob-zitadel").await;
        add_session(&mut conn, alice, &alice_cookie).await;
        add_session(&mut conn, alice, &other_alice_cookie).await;
        add_session(&mut conn, bob, &bob_cookie).await;
        assert!(matches!(
            pairing.issue(&[9; 32]).await,
            Err(PairingError::SessionNotFound)
        ));
        let stale = pairing.issue(&alice_cookie).await.unwrap();
        let issued = pairing.issue(&alice_cookie).await.unwrap();
        assert_ne!(issued.code, stale.code);
        assert!(matches!(
            pairing
                .submit(&stale.code, identity("authplane-alice", "client"))
                .await,
            Err(PairingError::Unavailable)
        ));
        assert!(matches!(
            pairing.approve(&alice_cookie, issued.id).await,
            Err(PairingError::Unavailable)
        ));
        let (first, second) = tokio::join!(
            pairing.submit(&issued.code, identity("authplane-alice", "client-one")),
            pairing.submit(&issued.code, identity("authplane-alice", "client-two")),
        );
        assert_ne!(first.is_ok(), second.is_ok());
        let winning_client = if first.is_ok() {
            "client-one"
        } else {
            "client-two"
        };
        assert_eq!(
            pairing.status(&alice_cookie).await.unwrap(),
            Some(PairingStatus {
                id: issued.id,
                client_id: Some(winning_client.to_owned()),
                expires_at: issued.expires_at,
            })
        );
        assert!(pairing.status(&other_alice_cookie).await.unwrap().is_none());
        assert!(matches!(
            pairing.approve(&other_alice_cookie, issued.id).await,
            Err(PairingError::Unavailable)
        ));
        assert!(matches!(
            pairing.approve(&bob_cookie, issued.id).await,
            Err(PairingError::Unavailable)
        ));
        assert!(
            !sql_query("SELECT EXISTS (SELECT 1 FROM mcp_oauth_subject_links) AS matches_owner")
                .get_result::<MatchesOwner>(&mut conn)
                .await
                .unwrap()
                .matches_owner
        );
        pairing.approve(&alice_cookie, issued.id).await.unwrap();
        assert!(matches!(
            pairing.approve(&alice_cookie, issued.id).await,
            Err(PairingError::Unavailable)
        ));
        assert!(
            sql_query(
                "SELECT EXISTS (SELECT 1 FROM mcp_oauth_subject_links l \
             JOIN mcp_oauth_observed_clients c USING (issuer, subject) \
             WHERE l.member_id = $1 AND c.client_id = $2) AS matches_owner",
            )
            .bind::<SqlUuid, _>(alice)
            .bind::<Text, _>(winning_client)
            .get_result::<MatchesOwner>(&mut conn)
            .await
            .unwrap()
            .matches_owner
        );
        assert!(
            !sql_query("SELECT EXISTS (SELECT 1 FROM mcp_oauth_grants) AS matches_owner")
                .get_result::<MatchesOwner>(&mut conn)
                .await
                .unwrap()
                .matches_owner
        );

        sql_query("DELETE FROM mcp_oauth_subject_links WHERE member_id = $1")
            .bind::<SqlUuid, _>(alice)
            .execute(&mut conn)
            .await
            .unwrap();
        let forbidden = pairing.issue(&bob_cookie).await.unwrap();
        pairing
            .submit(
                &forbidden.code,
                identity("authplane-alice", "another-client"),
            )
            .await
            .unwrap();
        assert!(matches!(
            pairing.approve(&bob_cookie, forbidden.id).await,
            Err(PairingError::SubjectAlreadyLinked)
        ));
        assert!(pairing.cancel(&bob_cookie, forbidden.id).await.unwrap());
        let expired = pairing.issue(&bob_cookie).await.unwrap();
        sql_query(
            "UPDATE mcp_oauth_pairings SET expires_at = clock_timestamp() - interval '1 minute' WHERE id = $1",
        )
        .bind::<SqlUuid, _>(expired.id)
        .execute(&mut conn)
        .await
        .unwrap();
        assert!(matches!(
            pairing
                .submit(&expired.code, identity("authplane-bob", "client"))
                .await,
            Err(PairingError::Unavailable)
        ));
        assert!(pairing.status(&bob_cookie).await.unwrap().is_none());

        let logged_out = pairing.issue(&bob_cookie).await.unwrap();
        sql_query("DELETE FROM oidc_sessions WHERE token_hash = $1")
            .bind::<Binary, _>(bob_cookie.as_slice())
            .execute(&mut conn)
            .await
            .unwrap();
        assert!(matches!(
            pairing
                .submit(&logged_out.code, identity("authplane-bob", "client"))
                .await,
            Err(PairingError::Unavailable)
        ));
    }

    #[tokio::test]
    async fn pairing_requires_the_original_session_and_explicit_one_time_approval() {
        let pg = horse_test_infra::TestPostgres::start().await.unwrap();
        horse_test_infra::apply_migrations(pg.connection_url()).unwrap();
        exercise(
            horse_postgres_common::connect(pg.connection_url())
                .await
                .unwrap(),
        )
        .await;
        pg.terminate().await.unwrap();
    }
}
