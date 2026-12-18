use diesel::{
    OptionalExtension, QueryableByName,
    result::Error,
    sql_query,
    sql_types::{Binary, Bool, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_postgres_common::AsyncPgConnection;
use uuid::Uuid;

pub(super) struct LinkAttempt<'a> {
    pub session: &'a [u8],
    pub nonce: &'a [u8],
}

#[derive(QueryableByName)]
pub(super) struct Linked {
    #[diesel(sql_type = Bool)]
    pub linked: bool,
}

#[derive(QueryableByName)]
pub(super) struct Claimed {
    #[diesel(sql_type = Text)]
    pub verifier: String,
    #[diesel(sql_type = SqlUuid)]
    pub household_id: Uuid,
}

#[derive(QueryableByName)]
struct Member {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
}

pub(super) async fn status(
    conn: &mut AsyncPgConnection,
    session: &[u8],
    issuer: &str,
) -> Result<Option<Linked>, Error> {
    sql_query(
        "SELECT EXISTS (SELECT 1 FROM mcp_oauth_subject_links l
                       WHERE l.issuer = $2 AND l.member_id = s.member_id) AS linked
         FROM oidc_sessions s WHERE s.token_hash = $1 AND s.expiry > clock_timestamp()",
    )
    .bind::<Binary, _>(session)
    .bind::<Text, _>(issuer)
    .get_result(conn)
    .await
    .optional()
}

pub(super) async fn start(
    conn: &mut AsyncPgConnection,
    attempt: &LinkAttempt<'_>,
    household_id: Uuid,
    verifier: &str,
) -> Result<bool, Error> {
    let Some(member) = lock_actor(conn, attempt.session).await? else {
        return Ok(false);
    };
    sql_query(
        "INSERT INTO mcp_oauth_link_attempts
           (member_id, session_hash, state_hash, household_id, verifier, expires_at)
         VALUES ($1, $2, $3, $4, $5, clock_timestamp() + interval '5 minutes')
         ON CONFLICT (member_id) DO UPDATE
         SET session_hash = EXCLUDED.session_hash, state_hash = EXCLUDED.state_hash,
             household_id = EXCLUDED.household_id, verifier = EXCLUDED.verifier,
             expires_at = EXCLUDED.expires_at, claimed_at = NULL",
    )
    .bind::<SqlUuid, _>(member)
    .bind::<Binary, _>(attempt.session)
    .bind::<Binary, _>(attempt.nonce)
    .bind::<SqlUuid, _>(household_id)
    .bind::<Text, _>(verifier)
    .execute(conn)
    .await?;
    Ok(true)
}

pub(super) async fn claim(
    conn: &mut AsyncPgConnection,
    attempt: &LinkAttempt<'_>,
) -> Result<Option<Claimed>, Error> {
    sql_query(
        "UPDATE mcp_oauth_link_attempts a SET claimed_at = clock_timestamp()
         FROM oidc_sessions s
         WHERE a.state_hash = $1 AND a.session_hash = $2 AND s.token_hash = a.session_hash
           AND s.member_id = a.member_id AND s.expiry > clock_timestamp()
           AND a.expires_at > clock_timestamp() AND a.claimed_at IS NULL
         RETURNING a.verifier, a.household_id",
    )
    .bind::<Binary, _>(attempt.nonce)
    .bind::<Binary, _>(attempt.session)
    .get_result(conn)
    .await
    .optional()
}

pub(super) async fn finish(
    conn: &mut AsyncPgConnection,
    attempt: &LinkAttempt<'_>,
    issuer: &str,
    subject: &str,
) -> Result<bool, Error> {
    let Some(member) = lock_actor(conn, attempt.session).await? else {
        return Ok(false);
    };
    let deleted = sql_query(
        "DELETE FROM mcp_oauth_link_attempts
         WHERE member_id = $1 AND session_hash = $2 AND state_hash = $3
           AND claimed_at IS NOT NULL AND expires_at > clock_timestamp()",
    )
    .bind::<SqlUuid, _>(member)
    .bind::<Binary, _>(attempt.session)
    .bind::<Binary, _>(attempt.nonce)
    .execute(conn)
    .await?;
    if deleted == 0 {
        return Ok(false);
    }
    let inserted = sql_query(
        "INSERT INTO mcp_oauth_subject_links (issuer, subject, member_id)
         VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind::<Text, _>(issuer)
    .bind::<Text, _>(subject)
    .bind::<SqlUuid, _>(member)
    .execute(conn)
    .await?;
    if inserted == 1 {
        return Ok(true);
    }
    let existing: Linked = sql_query(
        "SELECT EXISTS (SELECT 1 FROM mcp_oauth_subject_links
          WHERE issuer = $1 AND subject = $2 AND member_id = $3) AS linked",
    )
    .bind::<Text, _>(issuer)
    .bind::<Text, _>(subject)
    .bind::<SqlUuid, _>(member)
    .get_result(conn)
    .await?;
    Ok(existing.linked)
}

pub(super) async fn unlink(
    conn: &mut AsyncPgConnection,
    session: &[u8],
    issuer: &str,
) -> Result<bool, Error> {
    let Some(member) = lock_actor(conn, session).await? else {
        return Ok(false);
    };
    sql_query("DELETE FROM mcp_oauth_link_attempts WHERE member_id = $1")
        .bind::<SqlUuid, _>(member)
        .execute(conn)
        .await?;
    sql_query("DELETE FROM mcp_oauth_subject_links WHERE issuer = $1 AND member_id = $2")
        .bind::<Text, _>(issuer)
        .bind::<SqlUuid, _>(member)
        .execute(conn)
        .await?;
    Ok(true)
}

async fn lock_actor(conn: &mut AsyncPgConnection, session: &[u8]) -> Result<Option<Uuid>, Error> {
    let member = sql_query(
        "SELECT m.id FROM oidc_sessions s JOIN members m ON m.id = s.member_id
         WHERE s.token_hash = $1 AND s.expiry > clock_timestamp() FOR NO KEY UPDATE OF m",
    )
    .bind::<Binary, _>(session)
    .get_result::<Member>(conn)
    .await
    .optional()?;
    let Some(member) = member else {
        return Ok(None);
    };
    // セッションが削除されると未完了の連携も削除されるため、連携を保存するまでセッションを固定する。
    let session = sql_query(
        "SELECT member_id AS id FROM oidc_sessions
         WHERE token_hash = $1 AND member_id = $2 AND expiry > clock_timestamp() FOR SHARE",
    )
    .bind::<Binary, _>(session)
    .bind::<SqlUuid, _>(member.id)
    .get_result::<Member>(conn)
    .await
    .optional()?;
    Ok(session.map(|record| record.id))
}
