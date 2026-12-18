use chrono::{DateTime, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{Bool, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
pub use household_application::mcp_grants::GrantedScopes;
use household_application::mcp_grants::{
    GrantFuture, McpClientCandidate, McpGrantAdminPort, McpGrantError,
};
use uuid::Uuid;

use crate::{AsyncPgConnection, PgPool};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpScope {
    Read,
    WritePending,
    WriteDocument,
}

impl McpScope {
    pub const fn oauth_scope(self) -> &'static str {
        match self {
            Self::Read => "horse:read",
            Self::WritePending => "horse:write_pending",
            Self::WriteDocument => "horse:write_document",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OAuthIdentity<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
    pub client_id: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, QueryableByName)]
pub struct AuthorizedHousehold {
    #[diesel(sql_type = SqlUuid)]
    pub household_id: Uuid,
    #[diesel(sql_type = Text)]
    pub name: String,
    #[diesel(sql_type = SqlUuid)]
    pub actor_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, QueryableByName)]
pub struct McpGrant {
    #[diesel(sql_type = SqlUuid)]
    pub id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    pub owner_member_id: Uuid,
    #[diesel(sql_type = Text)]
    pub client_id: String,
    #[diesel(sql_type = Bool)]
    pub can_read: bool,
    #[diesel(sql_type = Bool)]
    pub can_write_pending: bool,
    #[diesel(sql_type = Bool)]
    pub can_write_document: bool,
    #[diesel(sql_type = Timestamptz)]
    pub granted_at: DateTime<Utc>,
}

#[derive(Debug)]
pub enum McpGrantAdminError {
    InvalidInput,
    NotFound,
    Pool(String),
    Database(DieselError),
}

impl From<DieselError> for McpGrantAdminError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

#[derive(Clone)]
pub struct McpGrantAdmin {
    pool: PgPool,
    issuer: String,
}

impl McpGrantAdmin {
    pub fn new(pool: PgPool, issuer: String) -> Self {
        Self { pool, issuer }
    }

    pub async fn set_grant(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
        client_id: &str,
        scopes: GrantedScopes,
    ) -> Result<McpGrant, McpGrantAdminError> {
        if !valid_identifier(&self.issuer) || !valid_identifier(client_id) || scopes.is_empty() {
            return Err(McpGrantAdminError::InvalidInput);
        }

        let mut conn = self.pool.get().await.map_err(pool_error)?;
        conn.transaction(async |conn| {
            lock_owner(conn, actor_id, household_id).await?;
            let subject = sql_query(
                "SELECT subject FROM mcp_oauth_subject_links \
                 WHERE issuer = $1 AND member_id = $2 FOR SHARE",
            )
            .bind::<Text, _>(&self.issuer)
            .bind::<SqlUuid, _>(actor_id)
            .get_result::<LinkedSubject>(conn)
            .await
            .optional()?
            .ok_or(McpGrantAdminError::NotFound)?
            .subject;
            sql_query(
                "INSERT INTO mcp_oauth_grants \
                 (id, household_id, issuer, subject, client_id, owner_member_id, can_read, \
                  can_write_pending, can_write_document) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
                 ON CONFLICT (issuer, subject, client_id, household_id) DO UPDATE \
                 SET can_read = EXCLUDED.can_read, can_write_pending = EXCLUDED.can_write_pending, \
                     can_write_document = EXCLUDED.can_write_document, revoked_at = NULL, \
                     granted_at = clock_timestamp() \
                 RETURNING id, owner_member_id, client_id, can_read, can_write_pending, \
                           can_write_document, granted_at",
            )
            .bind::<SqlUuid, _>(Uuid::now_v7())
            .bind::<SqlUuid, _>(household_id)
            .bind::<Text, _>(&self.issuer)
            .bind::<Text, _>(subject)
            .bind::<Text, _>(client_id)
            .bind::<SqlUuid, _>(actor_id)
            .bind::<Bool, _>(scopes.read)
            .bind::<Bool, _>(scopes.write_pending)
            .bind::<Bool, _>(scopes.write_document)
            .get_result(conn)
            .await
            .map_err(Into::into)
        })
        .await
    }

    pub async fn list_grants(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> Result<Vec<McpGrant>, McpGrantAdminError> {
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        conn.transaction(async |conn| {
            lock_owner(conn, actor_id, household_id).await?;
            sql_query(
                "SELECT id, owner_member_id, client_id, can_read, can_write_pending, \
                        can_write_document, granted_at \
                 FROM mcp_oauth_grants \
                 WHERE household_id = $1 AND issuer = $2 AND revoked_at IS NULL \
                 ORDER BY granted_at DESC, id DESC",
            )
            .bind::<SqlUuid, _>(household_id)
            .bind::<Text, _>(&self.issuer)
            .load(conn)
            .await
            .map_err(Into::into)
        })
        .await
    }

    pub async fn list_client_candidates(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> Result<Vec<McpClientCandidate>, McpGrantAdminError> {
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        conn.transaction(async |conn| {
            lock_owner(conn, actor_id, household_id).await?;
            let rows = sql_query(
                "SELECT c.client_id, c.last_seen_at \
                 FROM mcp_oauth_observed_clients c \
                 JOIN mcp_oauth_subject_links l USING (issuer, subject) \
                 WHERE l.member_id = $1 AND l.issuer = $2 AND NOT EXISTS ( \
                     SELECT 1 FROM mcp_oauth_grants g WHERE g.issuer = c.issuer \
                     AND g.subject = c.subject AND g.client_id = c.client_id \
                     AND g.household_id = $3 AND g.revoked_at IS NULL \
                 ) ORDER BY c.last_seen_at DESC, c.client_id LIMIT 12",
            )
            .bind::<SqlUuid, _>(actor_id)
            .bind::<Text, _>(&self.issuer)
            .bind::<SqlUuid, _>(household_id)
            .load::<ClientObservation>(conn)
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| McpClientCandidate {
                    client_id: row.client_id,
                    last_seen_at: row.last_seen_at,
                })
                .collect())
        })
        .await
    }

    pub async fn revoke_grant(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
        grant_id: Uuid,
    ) -> Result<(), McpGrantAdminError> {
        let mut conn = self.pool.get().await.map_err(pool_error)?;
        conn.transaction(async |conn| {
            lock_owner(conn, actor_id, household_id).await?;
            let updated = sql_query(
                "UPDATE mcp_oauth_grants SET revoked_at = COALESCE(revoked_at, clock_timestamp()) \
                 WHERE id = $1 AND household_id = $2 AND issuer = $3",
            )
            .bind::<SqlUuid, _>(grant_id)
            .bind::<SqlUuid, _>(household_id)
            .bind::<Text, _>(&self.issuer)
            .execute(conn)
            .await?;
            if updated == 0 {
                return Err(McpGrantAdminError::NotFound);
            }
            Ok(())
        })
        .await
    }
}

impl McpGrantAdminPort for McpGrantAdmin {
    fn set<'a>(
        &'a self,
        actor_id: Uuid,
        household_id: Uuid,
        client_id: &'a str,
        scopes: GrantedScopes,
    ) -> GrantFuture<'a, household_application::mcp_grants::McpGrant> {
        Box::pin(async move {
            self.set_grant(actor_id, household_id, client_id, scopes)
                .await
                .map(Into::into)
                .map_err(Into::into)
        })
    }

    fn list(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> GrantFuture<'_, Vec<household_application::mcp_grants::McpGrant>> {
        Box::pin(async move {
            self.list_grants(actor_id, household_id)
                .await
                .map(|rows| rows.into_iter().map(Into::into).collect())
                .map_err(Into::into)
        })
    }

    fn list_candidates(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> GrantFuture<'_, Vec<McpClientCandidate>> {
        Box::pin(async move {
            self.list_client_candidates(actor_id, household_id)
                .await
                .map_err(Into::into)
        })
    }

    fn revoke(&self, actor_id: Uuid, household_id: Uuid, grant_id: Uuid) -> GrantFuture<'_, ()> {
        Box::pin(async move {
            self.revoke_grant(actor_id, household_id, grant_id)
                .await
                .map_err(Into::into)
        })
    }
}

impl From<McpGrant> for household_application::mcp_grants::McpGrant {
    fn from(grant: McpGrant) -> Self {
        Self {
            id: grant.id,
            owner_member_id: grant.owner_member_id,
            client_id: grant.client_id,
            scopes: GrantedScopes {
                read: grant.can_read,
                write_pending: grant.can_write_pending,
                write_document: grant.can_write_document,
            },
            granted_at: grant.granted_at,
        }
    }
}

impl From<McpGrantAdminError> for McpGrantError {
    fn from(error: McpGrantAdminError) -> Self {
        match error {
            McpGrantAdminError::InvalidInput => Self::BadInput,
            McpGrantAdminError::NotFound => Self::NotFound,
            error => Self::Infrastructure(format!("{error:?}")),
        }
    }
}

fn pool_error(error: diesel_async::pooled_connection::bb8::RunError) -> McpGrantAdminError {
    McpGrantAdminError::Pool(error.to_string())
}

fn valid_identifier(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.contains('\0')
}

#[derive(QueryableByName)]
struct ClientObservation {
    #[diesel(sql_type = Text)]
    client_id: String,
    #[diesel(sql_type = Timestamptz)]
    last_seen_at: DateTime<Utc>,
}

pub async fn observe_client(
    pool: &PgPool,
    identity: &OAuthIdentity<'_>,
) -> Result<bool, McpGrantAdminError> {
    if !valid_identifier(identity.client_id) {
        return Err(McpGrantAdminError::InvalidInput);
    }
    let mut conn = pool.get().await.map_err(pool_error)?;
    conn.transaction(async |conn| {
        observe_client_in_transaction(conn, identity)
            .await
            .map_err(Into::into)
    })
    .await
}

pub(crate) async fn observe_client_in_transaction(
    conn: &mut AsyncPgConnection,
    identity: &OAuthIdentity<'_>,
) -> Result<bool, DieselError> {
    // 同じ連携先への観測を直列化し、並行リクエストでも登録候補が上限を超えないようにする。
    let link = sql_query(
        "SELECT subject FROM mcp_oauth_subject_links \
         WHERE issuer = $1 AND subject = $2 FOR NO KEY UPDATE",
    )
    .bind::<Text, _>(identity.issuer)
    .bind::<Text, _>(identity.subject)
    .get_result::<LinkedSubject>(conn)
    .await
    .optional()?;
    if link.is_none() {
        return Ok(false);
    }
    sql_query(
        "INSERT INTO mcp_oauth_observed_clients (issuer, subject, client_id) VALUES ($1, $2, $3) \
         ON CONFLICT (issuer, subject, client_id) DO UPDATE SET last_seen_at = clock_timestamp()",
    )
    .bind::<Text, _>(identity.issuer)
    .bind::<Text, _>(identity.subject)
    .bind::<Text, _>(identity.client_id)
    .execute(conn)
    .await?;
    sql_query(
        "DELETE FROM mcp_oauth_observed_clients WHERE issuer = $1 AND subject = $2 \
         AND client_id IN (SELECT client_id FROM mcp_oauth_observed_clients \
             WHERE issuer = $1 AND subject = $2 \
             ORDER BY last_seen_at DESC, client_id OFFSET 12)",
    )
    .bind::<Text, _>(identity.issuer)
    .bind::<Text, _>(identity.subject)
    .execute(conn)
    .await?;
    Ok(true)
}

#[derive(QueryableByName)]
struct LinkedSubject {
    #[diesel(sql_type = Text)]
    subject: String,
}

async fn lock_owner(
    conn: &mut AsyncPgConnection,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<(), McpGrantAdminError> {
    if !crate::household_access::lock_household_for_share(conn, household_id).await? {
        return Err(McpGrantAdminError::NotFound);
    }
    sql_query(
        "SELECT member_id AS actor_id FROM household_members \
         WHERE household_id = $1 AND member_id = $2 AND role = 'OWNER' AND left_at IS NULL \
         FOR SHARE",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(actor_id)
    .get_result::<Actor>(conn)
    .await
    .optional()?
    .ok_or(McpGrantAdminError::NotFound)?;
    Ok(())
}

#[derive(QueryableByName)]
struct Actor {
    #[diesel(sql_type = SqlUuid)]
    actor_id: Uuid,
}

pub async fn authorize(
    conn: &mut AsyncPgConnection,
    identity: &OAuthIdentity<'_>,
    household_id: Uuid,
    required: McpScope,
) -> Result<Option<Uuid>, DieselError> {
    if !crate::household_access::lock_household_for_share(conn, household_id).await? {
        return Ok(None);
    }

    // 所属を変更する処理は所属行の更新後に許可を失効させる。MCP操作と失効を直列化し、ロックの逆順を避けるため、MCPも同一トランザクションで所属行を先にロックする。
    let owner = sql_query(
        "SELECT hm.member_id AS actor_id FROM household_members hm \
         JOIN mcp_oauth_subject_links l ON l.member_id = hm.member_id \
         WHERE hm.household_id = $1 AND l.subject = $2 AND l.issuer = $3 \
           AND hm.role = 'OWNER' AND hm.left_at IS NULL \
         FOR SHARE OF hm, l",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Text, _>(identity.subject)
    .bind::<Text, _>(identity.issuer)
    .get_result::<Actor>(conn)
    .await
    .optional()?;
    let Some(owner) = owner else {
        return Ok(None);
    };

    sql_query(
        "SELECT owner_member_id AS actor_id FROM mcp_oauth_grants \
         WHERE issuer = $1 AND subject = $2 AND client_id = $3 \
           AND household_id = $4 AND owner_member_id = $5 AND revoked_at IS NULL \
           AND CASE $6 WHEN 'horse:read' THEN can_read \
                       WHEN 'horse:write_pending' THEN can_write_pending \
                       WHEN 'horse:write_document' THEN can_write_document \
                       ELSE false END \
         FOR SHARE",
    )
    .bind::<Text, _>(identity.issuer)
    .bind::<Text, _>(identity.subject)
    .bind::<Text, _>(identity.client_id)
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(owner.actor_id)
    .bind::<Text, _>(required.oauth_scope())
    .get_result::<Actor>(conn)
    .await
    .optional()
    .map(|row| row.map(|actor| actor.actor_id))
}

pub async fn list_authorized(
    conn: &mut AsyncPgConnection,
    identity: &OAuthIdentity<'_>,
    required: McpScope,
) -> Result<Vec<AuthorizedHousehold>, DieselError> {
    sql_query(
        "SELECT g.household_id, h.name, g.owner_member_id AS actor_id \
         FROM mcp_oauth_grants g \
         JOIN households h ON h.id = g.household_id \
         JOIN household_members hm ON hm.household_id = g.household_id AND hm.member_id = g.owner_member_id \
         JOIN mcp_oauth_subject_links l ON l.member_id = hm.member_id AND l.issuer = g.issuer AND l.subject = g.subject \
         WHERE g.issuer = $1 AND g.subject = $2 AND g.client_id = $3 AND g.revoked_at IS NULL \
           AND hm.role = 'OWNER' AND hm.left_at IS NULL \
           AND CASE $4 WHEN 'horse:read' THEN g.can_read \
                       WHEN 'horse:write_pending' THEN g.can_write_pending \
                       WHEN 'horse:write_document' THEN g.can_write_document \
                       ELSE false END \
         ORDER BY h.id",
    )
    .bind::<Text, _>(identity.issuer)
    .bind::<Text, _>(identity.subject)
    .bind::<Text, _>(identity.client_id)
    .bind::<Text, _>(required.oauth_scope())
    .load(conn)
    .await
}
