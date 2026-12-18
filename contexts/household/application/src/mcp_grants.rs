use std::{future::Future, pin::Pin};

use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GrantedScopes {
    pub read: bool,
    pub write_pending: bool,
    pub write_document: bool,
}

impl GrantedScopes {
    pub const fn is_empty(self) -> bool {
        !(self.read || self.write_pending || self.write_document)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpGrant {
    pub id: Uuid,
    pub owner_member_id: Uuid,
    pub client_id: String,
    pub scopes: GrantedScopes,
    pub granted_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpClientCandidate {
    pub client_id: String,
    pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug)]
pub enum McpGrantError {
    BadInput,
    NotFound,
    Infrastructure(String),
}

pub type GrantFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, McpGrantError>> + Send + 'a>>;

pub trait McpGrantAdminPort: Send + Sync {
    fn set<'a>(
        &'a self,
        actor_id: Uuid,
        household_id: Uuid,
        client_id: &'a str,
        scopes: GrantedScopes,
    ) -> GrantFuture<'a, McpGrant>;

    fn list(&self, actor_id: Uuid, household_id: Uuid) -> GrantFuture<'_, Vec<McpGrant>>;

    fn list_candidates(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> GrantFuture<'_, Vec<McpClientCandidate>>;

    fn revoke(&self, actor_id: Uuid, household_id: Uuid, grant_id: Uuid) -> GrantFuture<'_, ()>;
}
