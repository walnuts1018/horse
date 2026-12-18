use std::{future::Future, pin::Pin};
use uuid::Uuid;

use crate::{create_account::CreatedAccount, workflow_failure::WorkflowFailure};

pub struct RenameAccountRequest {
    pub actor_id: Uuid,
    pub account_id: Uuid,
    pub expected_name: String,
    pub name: String,
}

pub type RenameAccountFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CreatedAccount, WorkflowFailure<(), String>>> + Send + 'a>>;

pub trait RenameAccountHandler: Send + Sync {
    fn handle(&self, request: RenameAccountRequest) -> RenameAccountFuture<'_>;
}
