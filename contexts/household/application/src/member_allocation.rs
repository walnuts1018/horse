use std::{future::Future, pin::Pin};

use chrono::NaiveDate;
pub use household_domain::member_allocation::MemberAllocationWeight;
use uuid::Uuid;

#[derive(Debug)]
pub enum MemberAllocationDefaultsFailure {
    Invalid,
    NotFound,
    Infrastructure(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberAllocationDefaultRevision {
    pub effective_from: NaiveDate,
    pub version: i64,
    pub allocations: Vec<(MemberAllocationWeight, String)>,
}

pub type DefaultsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, MemberAllocationDefaultsFailure>> + Send + 'a>>;

pub trait MemberAllocationDefaults: Send + Sync {
    fn effective_at(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
        date: NaiveDate,
    ) -> DefaultsFuture<'_, Vec<MemberAllocationWeight>>;

    fn history(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> DefaultsFuture<'_, Vec<MemberAllocationDefaultRevision>>;

    fn set(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
        date: NaiveDate,
        weights: Vec<MemberAllocationWeight>,
    ) -> DefaultsFuture<'_, ()>;
}
