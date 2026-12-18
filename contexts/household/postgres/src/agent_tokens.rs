use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{Binary, Bool, Text, Uuid as SqlUuid},
};
use diesel_async::{AsyncPgConnection, RunQueryDsl};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const PREFIX: &str = "horse_agent_";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentScope {
    Read,
    WritePending,
    WriteDocument,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AgentScopes {
    pub read: bool,
    pub write_pending: bool,
    pub write_document: bool,
}

impl AgentScopes {
    pub fn permits(self, scope: AgentScope) -> bool {
        match scope {
            AgentScope::Read => self.read,
            AgentScope::WritePending => self.write_pending,
            AgentScope::WriteDocument => self.write_document,
        }
    }
}

/// 認証済みprincipalから世帯を得て、リクエストの世帯IDは認証根拠に使わない。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentPrincipal {
    pub id: Uuid,
    pub household_id: Uuid,
    pub scopes: AgentScopes,
}

/// トークンの平文は発行時に一度だけ呼び出し元へ返し、ログに出さない。
pub struct IssuedAgentToken(String);

impl IssuedAgentToken {
    pub fn expose_once(self) -> String {
        self.0
    }
}

#[derive(Debug)]
pub enum TokenError {
    InvalidInput,
    NotAuthorized,
    Entropy(getrandom::Error),
    Database(diesel::result::Error),
}

impl From<diesel::result::Error> for TokenError {
    fn from(value: diesel::result::Error) -> Self {
        Self::Database(value)
    }
}

#[derive(QueryableByName)]
struct TokenRow {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
    #[diesel(sql_type = Bool)]
    can_read: bool,
    #[diesel(sql_type = Bool)]
    can_write_pending: bool,
    #[diesel(sql_type = Bool)]
    can_write_document: bool,
}

fn token_digest(bearer: &str) -> Option<[u8; 32]> {
    let encoded = bearer.strip_prefix(PREFIX)?;
    if encoded.len() != 43 {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    if bytes.len() != 32 || URL_SAFE_NO_PAD.encode(&bytes) != encoded {
        return None;
    }
    Some(Sha256::digest(bytes).into())
}

/// 失効済みトークンと不正なトークンは同じ結果にする。書き込み時は操作全体を単一のトランザクションに入れ、認証行の共有ロックをコミットまで保持する。
pub async fn authenticate(
    conn: &mut AsyncPgConnection,
    bearer: &str,
) -> Result<Option<AgentPrincipal>, TokenError> {
    let Some(hash) = token_digest(bearer) else {
        return Ok(None);
    };
    let rows = sql_query("SELECT id, household_id, can_read, can_write_pending, can_write_document FROM agent_tokens WHERE token_sha256 = $1 AND revoked_at IS NULL FOR SHARE")
        .bind::<Binary, _>(hash.as_slice())
        .load::<TokenRow>(conn).await?;
    Ok(rows.into_iter().next().map(|row| AgentPrincipal {
        id: row.id,
        household_id: row.household_id,
        scopes: AgentScopes {
            read: row.can_read,
            write_pending: row.can_write_pending,
            write_document: row.can_write_document,
        },
    }))
}

/// 認証された人間のOWNERのみが、その世帯のトークンを発行できる。
pub async fn issue(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor: Uuid,
    name: &str,
    scopes: AgentScopes,
) -> Result<(Uuid, IssuedAgentToken), TokenError> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > 120
        || !(scopes.read || scopes.write_pending || scopes.write_document)
    {
        return Err(TokenError::InvalidInput);
    }
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(TokenError::Entropy)?;
    let hash = Sha256::digest(random);
    let id = Uuid::now_v7();
    // 所属とOWNER権限の確認をINSERTと同じSQLで行い、別世帯への発行を防ぐ。
    let changed = sql_query("INSERT INTO agent_tokens (id, household_id, name, token_sha256, can_read, can_write_pending, can_write_document, issued_by_member_id) SELECT $1, $2, $3, $4, $5, $6, $7, $8 WHERE EXISTS (SELECT 1 FROM household_members WHERE household_id = $2 AND member_id = $8 AND role = 'OWNER' AND left_at IS NULL FOR SHARE)")
        .bind::<SqlUuid, _>(id).bind::<SqlUuid, _>(household_id).bind::<Text, _>(name)
        .bind::<Binary, _>(hash.as_slice()).bind::<Bool, _>(scopes.read)
        .bind::<Bool, _>(scopes.write_pending).bind::<Bool, _>(scopes.write_document)
        .bind::<SqlUuid, _>(actor).execute(conn).await?;
    if changed != 1 {
        return Err(TokenError::NotAuthorized);
    }
    Ok((
        id,
        IssuedAgentToken(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(random))),
    ))
}

/// 失効は冪等で、現在OWNERの同じ世帯からの操作に限る。
pub async fn revoke(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor: Uuid,
    id: Uuid,
) -> Result<bool, TokenError> {
    let changed = sql_query("UPDATE agent_tokens SET revoked_at = now(), revoked_by_member_id = $1 WHERE id = $2 AND household_id = $3 AND revoked_at IS NULL AND EXISTS (SELECT 1 FROM household_members WHERE household_id = $3 AND member_id = $1 AND role = 'OWNER' AND left_at IS NULL FOR SHARE)")
        .bind::<SqlUuid, _>(actor).bind::<SqlUuid, _>(id).bind::<SqlUuid, _>(household_id)
        .execute(conn).await?;
    Ok(changed == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_format_is_canonical_and_requires_256_bits() {
        let bytes = [7_u8; 32];
        let token = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes));
        assert_eq!(token_digest(&token), Some(Sha256::digest(bytes).into()));
        assert_eq!(token_digest(&format!("{token}=")), None);
        assert_eq!(
            token_digest(&format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode([7_u8; 31]))),
            None
        );
        assert_eq!(token_digest("not-a-token"), None);
    }

    #[test]
    fn scopes_do_not_imply_one_another() {
        let scopes = AgentScopes {
            read: false,
            write_pending: true,
            write_document: false,
        };
        assert!(scopes.permits(AgentScope::WritePending));
        assert!(!scopes.permits(AgentScope::Read));
        assert!(!scopes.permits(AgentScope::WriteDocument));
    }
}
