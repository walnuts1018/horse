use async_graphql::{Context, Enum, Error, ID, InputObject, Result, SimpleObject};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bookkeeping_application::purchase_search_query as search;
use bookkeeping_domain::purchase_payer::PurchasePayer;
use chrono::{DateTime as ChronoDateTime, SecondsFormat, Utc};
use uuid::Uuid;

use crate::{Long, pagination::PageInfo, purchase_mutations};

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum PurchaseAmountTarget {
    Purchase,
    Item,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum PurchasePendingReason {
    UnknownPayer,
    MissingAllocation,
    NeedsReview,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum PurchaseSpendingScope {
    Confirmed,
    IncludingPending,
}

#[derive(Clone, Debug, InputObject)]
pub struct PurchaseFilter {
    household_id: ID,
    own_confirmed_manual: Option<bool>,
    from: Option<crate::DateTime>,
    to: Option<crate::DateTime>,
    origin: Option<purchase_mutations::PurchaseOrigin>,
    status: Option<purchase_mutations::PurchaseStatus>,
    review_status: Option<purchase_mutations::ReviewPurchaseStatus>,
    spending_scope: Option<PurchaseSpendingScope>,
    has_evidence: Option<bool>,
    search: Option<String>,
    reporting_merchant: Option<String>,
    category_id: Option<ID>,
    uncategorized: Option<bool>,
    tag_id: Option<ID>,
    payment_account_id: Option<ID>,
    pool_id: Option<ID>,
    payer_kind: Option<purchase_mutations::PurchasePayerKind>,
    payer_member_id: Option<ID>,
    allocation_member_id: Option<ID>,
    source_kind: Option<purchase_mutations::SourceKind>,
    pending_reason: Option<PurchasePendingReason>,
    minimum_amount: Option<Long>,
    maximum_amount: Option<Long>,
    amount_target: Option<PurchaseAmountTarget>,
    highest_amount_first: Option<bool>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseEdge {
    cursor: String,
    node: purchase_mutations::PurchaseObject,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseConnection {
    edges: Vec<PurchaseEdge>,
    page_info: PageInfo,
    total_count: i32,
    sync_cursor: String,
}

pub async fn graphql_purchases(
    ctx: &Context<'_>,
    filter: PurchaseFilter,
    after: Option<String>,
    before: Option<String>,
    first: Option<i32>,
    last: Option<i32>,
) -> Result<PurchaseConnection> {
    let actor = crate::actor(ctx)?;
    let household_id = decode_node_id(&filter.household_id, "Household")?;
    let category_id = filter
        .category_id
        .as_ref()
        .map(|id| decode_node_id(id, "Category"))
        .transpose()?;
    let tag_id = filter
        .tag_id
        .as_ref()
        .map(|id| decode_node_id(id, "Tag"))
        .transpose()?;
    let payment_account_id = filter
        .payment_account_id
        .as_ref()
        .map(|id| decode_node_id(id, "Account"))
        .transpose()?;
    let pool_id = filter
        .pool_id
        .as_ref()
        .map(|id| decode_node_id(id, "Pool"))
        .transpose()?;
    use purchase_mutations::PurchasePayerKind;
    let payer = match (filter.payer_kind, filter.payer_member_id.as_ref()) {
        (Some(PurchasePayerKind::Member) | None, Some(member_id)) => {
            Some(PurchasePayer::Member(decode_node_id(member_id, "Member")?))
        }
        (Some(PurchasePayerKind::Shared), None) => Some(PurchasePayer::Shared),
        (Some(PurchasePayerKind::Unknown), None) => Some(PurchasePayer::Unknown),
        (None, None) => None,
        _ => return Err(Error::new("invalid payerKind and payerMemberId")),
    };
    let allocation_member_id = filter
        .allocation_member_id
        .as_ref()
        .map(|id| decode_node_id(id, "Member"))
        .transpose()?;
    let uncategorized = filter.uncategorized.unwrap_or(false);
    if category_id.is_some() && uncategorized {
        return Err(Error::new(
            "categoryId and uncategorized cannot both be set",
        ));
    }
    if filter
        .minimum_amount
        .zip(filter.maximum_amount)
        .is_some_and(|(minimum, maximum)| minimum.0 > maximum.0)
    {
        return Err(Error::new("minimumAmount cannot exceed maximumAmount"));
    }
    let from = filter
        .from
        .as_ref()
        .map(crate::DateTime::parse_utc)
        .transpose()
        .map_err(|_| Error::new("invalid from date"))?;
    let to = filter
        .to
        .as_ref()
        .map(crate::DateTime::parse_utc)
        .transpose()
        .map_err(|_| Error::new("invalid to date"))?;
    let amount_target = match filter
        .amount_target
        .unwrap_or(PurchaseAmountTarget::Purchase)
    {
        PurchaseAmountTarget::Purchase => {
            bookkeeping_application::purchase_search_query::PurchaseAmountTarget::Purchase
        }
        PurchaseAmountTarget::Item => {
            bookkeeping_application::purchase_search_query::PurchaseAmountTarget::Item
        }
    };
    let after_cursor = after
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(decode_purchase_cursor)
        .transpose()?;
    let before_cursor = before
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(decode_purchase_cursor)
        .transpose()?;
    let page = ctx
        .data::<std::sync::Arc<dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery>>()?
        .query(
        actor.0,
        bookkeeping_application::purchase_search_query::PurchaseSearchFilter {
            household_id,
            own_confirmed_manual: filter.own_confirmed_manual.unwrap_or(false),
            from,
            to,
            origin: filter.origin.map(origin_name),
            status: filter.status.map(|status| match status {
                purchase_mutations::PurchaseStatus::Draft => "DRAFT",
                purchase_mutations::PurchaseStatus::Posted => "POSTED",
                purchase_mutations::PurchaseStatus::Closed => "CLOSED",
            }.to_owned()),
            review_status: filter.review_status.map(Into::into),
            spending_scope: filter.spending_scope.map(|scope| match scope {
                PurchaseSpendingScope::Confirmed => search::PurchaseSpendingScope::Confirmed,
                PurchaseSpendingScope::IncludingPending => search::PurchaseSpendingScope::IncludingPending,
            }),
            has_evidence: filter.has_evidence,
            search: filter.search.clone(),
            reporting_merchant: filter.reporting_merchant.clone(),
            category_id,
            uncategorized,
            tag_id,
            payment_account_id,
            pool_id,
            payer,
            allocation_member_id,
            source_kind: filter.source_kind.map(|kind| match kind {
                purchase_mutations::SourceKind::Receipt => search::PurchaseSourceKind::Receipt,
                purchase_mutations::SourceKind::Order => search::PurchaseSourceKind::Order,
                purchase_mutations::SourceKind::Email => search::PurchaseSourceKind::Email,
                purchase_mutations::SourceKind::Card => search::PurchaseSourceKind::Card,
                purchase_mutations::SourceKind::Bank => search::PurchaseSourceKind::Bank,
            }),
            pending_reason: filter.pending_reason.map(|reason| match reason {
                PurchasePendingReason::UnknownPayer => search::PurchasePendingReason::UnknownPayer,
                PurchasePendingReason::MissingAllocation => search::PurchasePendingReason::MissingAllocation,
                PurchasePendingReason::NeedsReview => search::PurchasePendingReason::NeedsReview,
            }),
            minimum_amount: filter.minimum_amount.map(|value| value.0),
            maximum_amount: filter.maximum_amount.map(|value| value.0),
            amount_target,
            highest_amount_first: filter.highest_amount_first.unwrap_or(false),
        },
        after_cursor,
        before_cursor,
        first,
        last,
    )
    .await
    .map_err(map_query_error)?;
    let mut edges = Vec::with_capacity(page.rows.len());
    for row in &page.rows {
        let mut node = purchase_mutations::PurchaseObject::try_from(row.purchase.clone())
            .map_err(crate::internal_error)?;
        if amount_target
            == bookkeeping_application::purchase_search_query::PurchaseAmountTarget::Item
            && (allocation_member_id.is_some()
                || has_item_filters(&filter, category_id, uncategorized))
        {
            filter_purchase_items(
                &mut node,
                &filter,
                category_id,
                tag_id,
                pool_id,
                uncategorized,
                allocation_member_id,
            );
        }
        edges.push(PurchaseEdge {
            cursor: encode_purchase_cursor(
                row.occurred_at,
                row.id,
                filter
                    .highest_amount_first
                    .unwrap_or(false)
                    .then_some(row.purchase.total_yen),
            ),
            node,
        });
    }
    let total_count = i32::try_from(page.total_count)
        .map_err(|_| crate::internal_error("purchase count exceeds GraphQL Int"))?;
    let mut page_info = PageInfo {
        has_next_page: !page.backward && page.has_extra,
        has_previous_page: page.backward && page.has_extra,
        start_cursor: edges.first().map(|edge| edge.cursor.clone()),
        end_cursor: edges.last().map(|edge| edge.cursor.clone()),
    };
    if !page.backward && after.as_deref().is_some_and(|value| !value.is_empty()) {
        page_info.has_previous_page = true;
    }
    if page.backward && before.as_deref().is_some_and(|value| !value.is_empty()) {
        page_info.has_next_page = true;
    }
    Ok(PurchaseConnection {
        edges,
        page_info,
        total_count,
        sync_cursor: page.sync_cursor.to_string(),
    })
}

fn origin_name(value: purchase_mutations::PurchaseOrigin) -> String {
    match value {
        purchase_mutations::PurchaseOrigin::Ai => "AI",
        purchase_mutations::PurchaseOrigin::Manual => "MANUAL",
        purchase_mutations::PurchaseOrigin::Unknown => "UNKNOWN",
    }
    .to_owned()
}

fn decode_node_id(value: &ID, expected_kind: &str) -> Result<Uuid> {
    crate::node_id::decode_uuid(value.as_str(), expected_kind)
        .map_err(|()| async_graphql::Error::new("invalid node ID"))
}

pub fn is_purchase_cursor(value: &str) -> bool {
    decode_purchase_cursor(value).is_ok()
}

fn decode_purchase_cursor(
    value: &str,
) -> Result<bookkeeping_application::purchase_search_query::PurchaseSearchCursor> {
    let decoded = URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| Error::new("invalid cursor"))?;
    let decoded = std::str::from_utf8(&decoded).map_err(|_| Error::new("invalid cursor"))?;
    let payload = decoded
        .strip_prefix("Purchase:")
        .ok_or_else(|| Error::new("invalid cursor"))?;
    let (total_yen, payload) = match payload.strip_prefix("Amount:") {
        Some(payload) => {
            let (total_yen, position) = payload
                .split_once('|')
                .ok_or_else(|| Error::new("invalid cursor"))?;
            let total_yen = total_yen
                .parse::<i64>()
                .map_err(|_| Error::new("invalid cursor"))?;
            (Some(total_yen), position)
        }
        None => (None, payload),
    };
    let (position, id) = match payload.split_once('|') {
        Some((position, id)) => {
            let occurred_at = ChronoDateTime::parse_from_rfc3339(position)
                .map_err(|_| Error::new("invalid cursor"))?
                .with_timezone(&Utc);
            (Some(occurred_at), id)
        }
        None => (None, payload),
    };
    let id = Uuid::parse_str(id).map_err(|_| Error::new("invalid cursor"))?;
    if id.is_nil() || (total_yen.is_some() && position.is_none()) {
        return Err(Error::new("invalid cursor"));
    }
    Ok(
        bookkeeping_application::purchase_search_query::PurchaseSearchCursor {
            id,
            occurred_at: position,
            total_yen,
        },
    )
}

fn encode_purchase_cursor(
    occurred_at: ChronoDateTime<Utc>,
    id: Uuid,
    total_yen: Option<i64>,
) -> String {
    let position = occurred_at.to_rfc3339_opts(SecondsFormat::AutoSi, true);
    URL_SAFE_NO_PAD.encode(match total_yen {
        Some(total_yen) => format!("Purchase:Amount:{total_yen}|{position}|{id}"),
        None => format!("Purchase:{position}|{id}"),
    })
}

fn has_item_filters(
    filter: &PurchaseFilter,
    category_id: Option<Uuid>,
    uncategorized: bool,
) -> bool {
    filter.minimum_amount.is_some()
        || filter.maximum_amount.is_some()
        || category_id.is_some()
        || uncategorized
        || filter.tag_id.is_some()
        || filter.pool_id.is_some()
        || filter
            .search
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
}

fn filter_purchase_items(
    purchase: &mut purchase_mutations::PurchaseObject,
    filter: &PurchaseFilter,
    category_id: Option<Uuid>,
    tag_id: Option<Uuid>,
    pool_id: Option<Uuid>,
    uncategorized: bool,
    allocation_member_id: Option<Uuid>,
) {
    let merchant_matches = filter.search.as_deref().is_some_and(|search| {
        let search = search.trim().to_lowercase();
        !search.is_empty() && purchase.merchant.to_lowercase().contains(&search)
    });
    let search = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    let allocation_member_id = allocation_member_id.map(|id| encode_node_id("Member", id));
    purchase.items.retain(|item| {
        if let Some(id) = &allocation_member_id
            && !item
                .member_allocations
                .iter()
                .any(|allocation| allocation.member_id == *id && allocation.amount_yen.0 != 0)
        {
            return false;
        }
        if filter
            .minimum_amount
            .is_some_and(|minimum| item.amount_yen.0 < minimum.0)
            || filter
                .maximum_amount
                .is_some_and(|maximum| item.amount_yen.0 > maximum.0)
        {
            return false;
        }
        if let Some(category_id) = category_id {
            let expected = encode_node_id("Category", category_id);
            if item.category_id.as_ref() != Some(&expected) {
                return false;
            }
        } else if uncategorized && item.category_id.is_some() {
            return false;
        }
        if let Some(tag_id) = tag_id {
            let expected = encode_node_id("Tag", tag_id);
            if !item.tags.iter().any(|tag| tag.id == expected) {
                return false;
            }
        }
        if let Some(pool_id) = pool_id {
            let expected = encode_node_id("Pool", pool_id);
            if !item
                .allocations
                .iter()
                .any(|allocation| allocation.pool_id == expected)
            {
                return false;
            }
        }
        if let Some(search) = &search
            && !merchant_matches
            && !item.name.to_lowercase().contains(search)
        {
            return false;
        }
        true
    });
}

fn encode_node_id(kind: &str, id: Uuid) -> ID {
    crate::node_id::encode_uuid(kind, id)
}

fn map_query_error(
    error: bookkeeping_application::purchase_search_query::PurchaseSearchQueryError,
) -> Error {
    use bookkeeping_application::purchase_search_query::PurchaseSearchQueryError as E;
    match error {
        E::HouseholdNotFound => Error::new("household not found"),
        E::InvalidPagination => Error::new("invalid pagination"),
        E::InvalidCursor => Error::new("invalid cursor"),
        E::CursorNotFound => Error::new("cursor not found"),
        E::PurchaseNotFound => Error::new("purchase not found"),
        E::InvalidFilter => Error::new("invalid purchase filter"),
        error @ E::Infrastructure(_) => crate::internal_error(error),
    }
}
