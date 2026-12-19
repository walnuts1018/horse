use chrono::{DateTime, Utc};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, NullableExpressionMethods,
    OptionalExtension, QueryDsl,
    dsl::{exists, not, sql},
    result::Error as DieselError,
    sql_types::Timestamptz,
    upsert::excluded,
};
use diesel_async::{AsyncConnection, RunQueryDsl};
pub use household_application::mcp_grants::GrantedScopes;
use household_application::mcp_grants::{
    GrantFuture, McpClientCandidate, McpGrantAdminPort, McpGrantError,
};
use uuid::Uuid;

use crate::{
    AsyncPgConnection, PgPool,
    schema::public::{
        household_members, households, mcp_oauth_grants, mcp_oauth_observed_clients,
        mcp_oauth_subject_links,
    },
};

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

    const fn is_allowed(self, read: bool, write_pending: bool, write_document: bool) -> bool {
        match self {
            Self::Read => read,
            Self::WritePending => write_pending,
            Self::WriteDocument => write_document,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OAuthIdentity<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
    pub client_id: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizedHousehold {
    pub household_id: Uuid,
    pub name: String,
    pub actor_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpGrant {
    pub id: Uuid,
    pub owner_member_id: Uuid,
    pub client_id: String,
    pub can_read: bool,
    pub can_write_pending: bool,
    pub can_write_document: bool,
    pub granted_at: DateTime<Utc>,
}

type GrantRow = (Uuid, Uuid, String, bool, bool, bool, DateTime<Utc>);

/// トランザクション開始時刻ではなく実際の時刻を記録する。同じトランザクション内で複数行を更新しても時刻が進む。
fn clock_timestamp() -> diesel::expression::SqlLiteral<Timestamptz> {
    sql::<Timestamptz>("clock_timestamp()")
}

fn grant_from_row(row: GrantRow) -> McpGrant {
    McpGrant {
        id: row.0,
        owner_member_id: row.1,
        client_id: row.2,
        can_read: row.3,
        can_write_pending: row.4,
        can_write_document: row.5,
        granted_at: row.6,
    }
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
            let subject = mcp_oauth_subject_links::table
                .filter(mcp_oauth_subject_links::issuer.eq(&self.issuer))
                .filter(mcp_oauth_subject_links::member_id.eq(actor_id))
                .select(mcp_oauth_subject_links::subject)
                .for_share()
                .first::<String>(conn)
                .await
                .optional()?
                .ok_or(McpGrantAdminError::NotFound)?;
            let row = diesel::insert_into(mcp_oauth_grants::table)
                .values((
                    mcp_oauth_grants::id.eq(Uuid::now_v7()),
                    mcp_oauth_grants::household_id.eq(household_id),
                    mcp_oauth_grants::issuer.eq(&self.issuer),
                    mcp_oauth_grants::subject.eq(subject),
                    mcp_oauth_grants::client_id.eq(client_id),
                    mcp_oauth_grants::owner_member_id.eq(actor_id),
                    mcp_oauth_grants::can_read.eq(scopes.read),
                    mcp_oauth_grants::can_write_pending.eq(scopes.write_pending),
                    mcp_oauth_grants::can_write_document.eq(scopes.write_document),
                ))
                .on_conflict((
                    mcp_oauth_grants::issuer,
                    mcp_oauth_grants::subject,
                    mcp_oauth_grants::client_id,
                    mcp_oauth_grants::household_id,
                ))
                .do_update()
                .set((
                    mcp_oauth_grants::can_read.eq(excluded(mcp_oauth_grants::can_read)),
                    mcp_oauth_grants::can_write_pending
                        .eq(excluded(mcp_oauth_grants::can_write_pending)),
                    mcp_oauth_grants::can_write_document
                        .eq(excluded(mcp_oauth_grants::can_write_document)),
                    mcp_oauth_grants::revoked_at.eq(None::<DateTime<Utc>>),
                    mcp_oauth_grants::granted_at.eq(clock_timestamp()),
                ))
                .returning((
                    mcp_oauth_grants::id,
                    mcp_oauth_grants::owner_member_id,
                    mcp_oauth_grants::client_id,
                    mcp_oauth_grants::can_read,
                    mcp_oauth_grants::can_write_pending,
                    mcp_oauth_grants::can_write_document,
                    mcp_oauth_grants::granted_at,
                ))
                .get_result::<GrantRow>(conn)
                .await?;
            Ok(grant_from_row(row))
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
            let rows = mcp_oauth_grants::table
                .filter(mcp_oauth_grants::household_id.eq(household_id))
                .filter(mcp_oauth_grants::issuer.eq(&self.issuer))
                .filter(mcp_oauth_grants::revoked_at.is_null())
                .order((
                    mcp_oauth_grants::granted_at.desc(),
                    mcp_oauth_grants::id.desc(),
                ))
                .select((
                    mcp_oauth_grants::id,
                    mcp_oauth_grants::owner_member_id,
                    mcp_oauth_grants::client_id,
                    mcp_oauth_grants::can_read,
                    mcp_oauth_grants::can_write_pending,
                    mcp_oauth_grants::can_write_document,
                    mcp_oauth_grants::granted_at,
                ))
                .load::<GrantRow>(conn)
                .await?;
            Ok(rows.into_iter().map(grant_from_row).collect())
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
            let rows = mcp_oauth_observed_clients::table
                .inner_join(
                    mcp_oauth_subject_links::table.on(mcp_oauth_subject_links::issuer
                        .eq(mcp_oauth_observed_clients::issuer)
                        .and(
                            mcp_oauth_subject_links::subject
                                .eq(mcp_oauth_observed_clients::subject),
                        )),
                )
                .filter(mcp_oauth_subject_links::member_id.eq(actor_id))
                .filter(mcp_oauth_subject_links::issuer.eq(&self.issuer))
                .filter(not(exists(
                    mcp_oauth_grants::table
                        .filter(mcp_oauth_grants::issuer.eq(mcp_oauth_observed_clients::issuer))
                        .filter(mcp_oauth_grants::subject.eq(mcp_oauth_observed_clients::subject))
                        .filter(
                            mcp_oauth_grants::client_id.eq(mcp_oauth_observed_clients::client_id),
                        )
                        .filter(mcp_oauth_grants::household_id.eq(household_id))
                        .filter(mcp_oauth_grants::revoked_at.is_null())
                        .select(mcp_oauth_grants::id),
                )))
                .select((
                    mcp_oauth_observed_clients::client_id,
                    mcp_oauth_observed_clients::last_seen_at,
                ))
                .order((
                    mcp_oauth_observed_clients::last_seen_at.desc(),
                    mcp_oauth_observed_clients::client_id,
                ))
                .limit(12)
                .load::<(String, DateTime<Utc>)>(conn)
                .await?;
            Ok(rows
                .into_iter()
                .map(|(client_id, last_seen_at)| McpClientCandidate {
                    client_id,
                    last_seen_at,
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
            let revoked_at = mcp_oauth_grants::table
                .filter(mcp_oauth_grants::id.eq(grant_id))
                .filter(mcp_oauth_grants::household_id.eq(household_id))
                .filter(mcp_oauth_grants::issuer.eq(&self.issuer))
                .select(mcp_oauth_grants::revoked_at)
                .first::<Option<DateTime<Utc>>>(conn)
                .await
                .optional()?
                .ok_or(McpGrantAdminError::NotFound)?;
            if revoked_at.is_none() {
                diesel::update(
                    mcp_oauth_grants::table
                        .filter(mcp_oauth_grants::id.eq(grant_id))
                        .filter(mcp_oauth_grants::household_id.eq(household_id))
                        .filter(mcp_oauth_grants::issuer.eq(&self.issuer)),
                )
                .set(mcp_oauth_grants::revoked_at.eq(clock_timestamp().nullable()))
                .execute(conn)
                .await?;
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
    let link = mcp_oauth_subject_links::table
        .filter(mcp_oauth_subject_links::issuer.eq(identity.issuer))
        .filter(mcp_oauth_subject_links::subject.eq(identity.subject))
        .select(mcp_oauth_subject_links::subject)
        .for_no_key_update()
        .first::<String>(conn)
        .await
        .optional()?;
    if link.is_none() {
        return Ok(false);
    }
    diesel::insert_into(mcp_oauth_observed_clients::table)
        .values((
            mcp_oauth_observed_clients::issuer.eq(identity.issuer),
            mcp_oauth_observed_clients::subject.eq(identity.subject),
            mcp_oauth_observed_clients::client_id.eq(identity.client_id),
        ))
        .on_conflict((
            mcp_oauth_observed_clients::issuer,
            mcp_oauth_observed_clients::subject,
            mcp_oauth_observed_clients::client_id,
        ))
        .do_update()
        .set(mcp_oauth_observed_clients::last_seen_at.eq(clock_timestamp()))
        .execute(conn)
        .await?;
    let stale_clients = mcp_oauth_observed_clients::table
        .filter(mcp_oauth_observed_clients::issuer.eq(identity.issuer))
        .filter(mcp_oauth_observed_clients::subject.eq(identity.subject))
        .order((
            mcp_oauth_observed_clients::last_seen_at.desc(),
            mcp_oauth_observed_clients::client_id,
        ))
        .offset(12)
        .select(mcp_oauth_observed_clients::client_id)
        .load::<String>(conn)
        .await?;
    if !stale_clients.is_empty() {
        diesel::delete(
            mcp_oauth_observed_clients::table
                .filter(mcp_oauth_observed_clients::issuer.eq(identity.issuer))
                .filter(mcp_oauth_observed_clients::subject.eq(identity.subject))
                .filter(mcp_oauth_observed_clients::client_id.eq_any(stale_clients)),
        )
        .execute(conn)
        .await?;
    }
    Ok(true)
}

async fn lock_owner(
    conn: &mut AsyncPgConnection,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<(), McpGrantAdminError> {
    if !crate::household_access::lock_household_for_share(conn, household_id).await? {
        return Err(McpGrantAdminError::NotFound);
    }
    household_members::table
        .filter(household_members::household_id.eq(household_id))
        .filter(household_members::member_id.eq(actor_id))
        .filter(household_members::role.eq("OWNER"))
        .filter(household_members::left_at.is_null())
        .select(household_members::member_id)
        .for_share()
        .first::<Uuid>(conn)
        .await
        .optional()?
        .ok_or(McpGrantAdminError::NotFound)?;
    Ok(())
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
    let owner = household_members::table
        .inner_join(
            mcp_oauth_subject_links::table
                .on(mcp_oauth_subject_links::member_id.eq(household_members::member_id)),
        )
        .filter(household_members::household_id.eq(household_id))
        .filter(mcp_oauth_subject_links::subject.eq(identity.subject))
        .filter(mcp_oauth_subject_links::issuer.eq(identity.issuer))
        .filter(household_members::role.eq("OWNER"))
        .filter(household_members::left_at.is_null())
        .select(household_members::member_id)
        .for_share()
        .first::<Uuid>(conn)
        .await
        .optional()?;
    let Some(owner) = owner else {
        return Ok(None);
    };

    let grant = mcp_oauth_grants::table
        .filter(mcp_oauth_grants::issuer.eq(identity.issuer))
        .filter(mcp_oauth_grants::subject.eq(identity.subject))
        .filter(mcp_oauth_grants::client_id.eq(identity.client_id))
        .filter(mcp_oauth_grants::household_id.eq(household_id))
        .filter(mcp_oauth_grants::owner_member_id.eq(owner))
        .filter(mcp_oauth_grants::revoked_at.is_null())
        .select((
            mcp_oauth_grants::can_read,
            mcp_oauth_grants::can_write_pending,
            mcp_oauth_grants::can_write_document,
            mcp_oauth_grants::owner_member_id,
        ))
        .for_share()
        .first::<(bool, bool, bool, Uuid)>(conn)
        .await
        .optional()?;
    Ok(
        grant.and_then(|(read, write_pending, write_document, owner)| {
            required
                .is_allowed(read, write_pending, write_document)
                .then_some(owner)
        }),
    )
}

pub async fn list_authorized(
    conn: &mut AsyncPgConnection,
    identity: &OAuthIdentity<'_>,
    required: McpScope,
) -> Result<Vec<AuthorizedHousehold>, DieselError> {
    let rows = mcp_oauth_grants::table
        .inner_join(households::table.on(households::id.eq(mcp_oauth_grants::household_id)))
        .inner_join(
            household_members::table.on(household_members::household_id
                .eq(mcp_oauth_grants::household_id)
                .and(household_members::member_id.eq(mcp_oauth_grants::owner_member_id))),
        )
        .inner_join(
            mcp_oauth_subject_links::table.on(mcp_oauth_subject_links::member_id
                .eq(household_members::member_id)
                .and(mcp_oauth_subject_links::issuer.eq(mcp_oauth_grants::issuer))
                .and(mcp_oauth_subject_links::subject.eq(mcp_oauth_grants::subject))),
        )
        .filter(mcp_oauth_grants::issuer.eq(identity.issuer))
        .filter(mcp_oauth_grants::subject.eq(identity.subject))
        .filter(mcp_oauth_grants::client_id.eq(identity.client_id))
        .filter(mcp_oauth_grants::revoked_at.is_null())
        .filter(household_members::role.eq("OWNER"))
        .filter(household_members::left_at.is_null())
        .select((
            mcp_oauth_grants::household_id,
            households::name,
            mcp_oauth_grants::owner_member_id,
            mcp_oauth_grants::can_read,
            mcp_oauth_grants::can_write_pending,
            mcp_oauth_grants::can_write_document,
        ))
        .order(households::id)
        .load::<(Uuid, String, Uuid, bool, bool, bool)>(conn)
        .await?;
    Ok(rows
        .into_iter()
        .filter(|row| required.is_allowed(row.3, row.4, row.5))
        .map(|row| AuthorizedHousehold {
            household_id: row.0,
            name: row.1,
            actor_id: row.2,
        })
        .collect())
}
