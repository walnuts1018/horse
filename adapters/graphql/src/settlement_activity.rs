use std::sync::Arc;

use async_graphql::{Context, Enum, ID, InputObject, Result, SimpleObject};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cross_context_application::settlement_workflow::{
    ActivityKind, ActivityPosition, ActivitySource, SettlementActivityFailure,
    SettlementActivityFilters as ActivityFilters, SettlementActivityQuery, SettlementActivityRow,
    SettlementWorkflow,
};
use uuid::Uuid;

use crate::{
    DateTime, Long,
    node_id::{NodeKind, decode_member_id, encode},
    pagination::PageInfo,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Enum)]
pub enum SettlementActivityKind {
    SharedDeposit,
    SettlementTransfer,
    Gift,
    Loan,
    Repayment,
}

impl From<SettlementActivityKind> for ActivityKind {
    fn from(kind: SettlementActivityKind) -> Self {
        match kind {
            SettlementActivityKind::SharedDeposit => Self::SharedDeposit,
            SettlementActivityKind::SettlementTransfer => Self::SettlementTransfer,
            SettlementActivityKind::Gift => Self::Gift,
            SettlementActivityKind::Loan => Self::Loan,
            SettlementActivityKind::Repayment => Self::Repayment,
        }
    }
}

impl From<ActivityKind> for SettlementActivityKind {
    fn from(kind: ActivityKind) -> Self {
        match kind {
            ActivityKind::SharedDeposit => Self::SharedDeposit,
            ActivityKind::SettlementTransfer => Self::SettlementTransfer,
            ActivityKind::Gift => Self::Gift,
            ActivityKind::Loan => Self::Loan,
            ActivityKind::Repayment => Self::Repayment,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Enum)]
enum SettlementActivityState {
    Active,
    Cancelled,
}

#[derive(SimpleObject)]
struct SettlementActivity {
    id: ID,
    record_id: ID,
    kind: SettlementActivityKind,
    occurred_at: DateTime,
    amount_yen: Long,
    from_member_id: ID,
    from_member_name: String,
    to_member_id: Option<ID>,
    to_member_name: Option<String>,
    description: Option<String>,
    state: SettlementActivityState,
    revision: Long,
    editable: bool,
    affects_settlement: bool,
}

#[derive(SimpleObject)]
struct SettlementActivityEdge {
    cursor: String,
    node: SettlementActivity,
}

#[derive(SimpleObject)]
pub struct SettlementActivityConnection {
    edges: Vec<SettlementActivityEdge>,
    page_info: PageInfo,
}

#[derive(Default, InputObject)]
pub struct SettlementActivityFilter {
    from_member_id: Option<ID>,
    to_member_id: Option<ID>,
    from: Option<DateTime>,
    before: Option<DateTime>,
    amount_yen: Option<Long>,
    state: Option<SettlementActivityState>,
}

fn member(id: Option<ID>) -> Result<Option<Uuid>> {
    id.map(|id| {
        decode_member_id(id.as_str()).ok_or_else(|| async_graphql::Error::new("invalid member ID"))
    })
    .transpose()
}

fn timestamp(value: Option<DateTime>) -> Result<Option<chrono::DateTime<chrono::Utc>>> {
    value
        .map(|value| value.parse_utc())
        .transpose()
        .map_err(|_| async_graphql::Error::new("invalid activity date range"))
}

#[allow(clippy::too_many_arguments)]
pub async fn query(
    ctx: &Context<'_>,
    household_id: ID,
    first: Option<i32>,
    after: Option<String>,
    kinds: Option<Vec<SettlementActivityKind>>,
    member_id: Option<ID>,
    include_cancelled: bool,
    filter: Option<SettlementActivityFilter>,
) -> Result<SettlementActivityConnection> {
    let actor = crate::actor(ctx)?;
    let household_id = crate::decode_household_id(&household_id)?;
    let member_id = member(member_id)?;
    let filter = filter.unwrap_or_default();
    let filters = ActivityFilters {
        from_member_id: member(filter.from_member_id)?,
        to_member_id: member(filter.to_member_id)?,
        from: timestamp(filter.from)?,
        before: timestamp(filter.before)?,
        amount_yen: filter.amount_yen.map(|amount| amount.0),
        cancelled: filter
            .state
            .map(|state| state == SettlementActivityState::Cancelled),
    };
    let first = first.unwrap_or(30);
    let first = u16::try_from(first)
        .ok()
        .filter(|value| (1..=100).contains(value))
        .ok_or_else(|| async_graphql::Error::new("first must be between 1 and 100"))?;
    let after = after.as_deref().map(decode_cursor).transpose()?;
    let result = ctx
        .data::<Arc<dyn SettlementWorkflow>>()?
        .activity(SettlementActivityQuery {
            actor_id: actor.0,
            household_id,
            kinds: kinds
                .unwrap_or_default()
                .into_iter()
                .map(Into::into)
                .collect(),
            member_id,
            include_cancelled,
            filters,
            after,
            first,
        })
        .await
        .map_err(|error| match error {
            SettlementActivityFailure::NotFound => async_graphql::Error::new("not found"),
            SettlementActivityFailure::InvalidInput => {
                async_graphql::Error::new("invalid activity query")
            }
            SettlementActivityFailure::Infrastructure(error) => crate::internal_error(error),
        })?;
    let edges = result
        .rows
        .into_iter()
        .map(activity_edge)
        .collect::<Vec<_>>();
    Ok(SettlementActivityConnection {
        page_info: PageInfo {
            has_next_page: result.has_next_page,
            has_previous_page: after.is_some(),
            start_cursor: edges.first().map(|edge| edge.cursor.clone()),
            end_cursor: edges.last().map(|edge| edge.cursor.clone()),
        },
        edges,
    })
}

fn activity_edge(row: SettlementActivityRow) -> SettlementActivityEdge {
    let position = row.position;
    SettlementActivityEdge {
        cursor: encode_cursor(position),
        node: SettlementActivity {
            id: ID::from(URL_SAFE_NO_PAD.encode(format!(
                "SettlementActivity:{}:{}",
                position.source.key(),
                position.id
            ))),
            record_id: ID::from(position.id.to_string()),
            kind: row.kind.into(),
            occurred_at: position.occurred_at.into(),
            amount_yen: Long(row.amount_yen),
            from_member_id: encode(NodeKind::Member, row.from_member_id),
            from_member_name: row.from_member_name,
            to_member_id: row.to_member_id.map(|id| encode(NodeKind::Member, id)),
            to_member_name: row.to_member_name,
            description: row.description.filter(|value| !value.is_empty()),
            state: if row.cancelled {
                SettlementActivityState::Cancelled
            } else {
                SettlementActivityState::Active
            },
            revision: Long(row.revision),
            editable: row.editable,
            affects_settlement: row.affects_settlement,
        },
    }
}

fn encode_cursor(position: ActivityPosition) -> String {
    URL_SAFE_NO_PAD.encode(format!(
        "{}:{}:{}",
        position.occurred_at.timestamp_micros(),
        position.id,
        position.source.key()
    ))
}

fn decode_cursor(value: &str) -> Result<ActivityPosition> {
    const MAX_LENGTH: usize = 112;
    fn parse(bytes: &[u8]) -> Option<ActivityPosition> {
        let value = std::str::from_utf8(bytes).ok()?;
        let mut parts = value.splitn(3, ':');
        Some(ActivityPosition {
            occurred_at: chrono::DateTime::from_timestamp_micros(parts.next()?.parse().ok()?)?,
            id: Uuid::parse_str(parts.next()?).ok()?,
            source: ActivitySource::from_key(parts.next()?)?,
        })
    }
    (value.len() <= MAX_LENGTH)
        .then(|| URL_SAFE_NO_PAD.decode(value).ok())
        .flatten()
        .and_then(|bytes| parse(&bytes))
        .ok_or_else(|| async_graphql::Error::new("invalid activity cursor"))
}
