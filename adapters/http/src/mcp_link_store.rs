use diesel::{
    OptionalExtension, QueryableByName,
    result::Error,
    sql_query,
    sql_types::{Binary, Bool, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_postgres_common::AsyncPgConnection;
use uuid::Uuid;

#[derive(QueryableByName)]
pub(super) struct Linked {
    #[diesel(sql_type = Bool)]
    pub linked: bool,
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

pub(super) async fn unlink(
    conn: &mut AsyncPgConnection,
    session: &[u8],
    issuer: &str,
) -> Result<bool, Error> {
    let Some(member) = lock_actor(conn, session).await? else {
        return Ok(false);
    };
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
