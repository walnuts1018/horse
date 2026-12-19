use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::{Actor, DateTime, actor, decode_household_id, purchase_mutations};
use async_graphql::{Context, Enum, Error, ID, Result, SimpleObject, Subscription};
use cross_context_application::subscriptions::{PurchaseEvent, SubscriptionQuery};
use futures_channel::mpsc;
use futures_util::Stream;
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
pub struct SessionTokenHash(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum PurchaseChangeKind {
    Created,
    Posted,
    Updated,
    ItemUpdated,
    ItemDeleted,
    Corrected,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum PurchaseChangeEntity {
    Purchase,
    PurchaseItem,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum PurchaseChangeField {
    OccurredAt,
    Merchant,
    PaymentAllocations,
    Status,
    ReviewStatus,
    Correction,
    Name,
    AmountYen,
    Quantity,
    PrintedUnitPrice,
    CategoryId,
    ProductVariantId,
    Allocations,
    Tags,
    Deleted,
    Other,
}

#[derive(Clone, Debug, SimpleObject)]
#[graphql(rename_fields = "camelCase")]
pub struct PurchaseChange {
    pub cursor: String,
    pub kind: PurchaseChangeKind,
    pub entity_kind: PurchaseChangeEntity,
    pub entity_id: ID,
    pub revision: i32,
    pub changed_fields: Vec<PurchaseChangeField>,
    pub occurred_at: DateTime,
    pub purchase: purchase_mutations::PurchaseObject,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SharedPurchaseDraftChange {
    pub cursor: String,
}

const MAX_SUBSCRIPTIONS_PER_SESSION: usize = 16;
const MAX_SUBSCRIPTIONS_GLOBAL: usize = 512;

#[derive(Clone)]
struct Watch<T> {
    key: Uuid,
    cursor: i64,
    session_token_hash: [u8; 32],
    tx: mpsc::Sender<T>,
}

struct PendingPurchaseEvent {
    cursor: i64,
    household: Uuid,
    entity_id: Uuid,
    revision: i64,
    created_at: chrono::DateTime<chrono::Utc>,
    mapped: Option<(
        PurchaseChangeKind,
        PurchaseChangeEntity,
        Vec<PurchaseChangeField>,
    )>,
    purchase_id: Option<Uuid>,
}

#[derive(Default)]
struct HubState {
    purchases: HashMap<u64, Watch<PurchaseChange>>,
    drafts: HashMap<u64, Watch<SharedPurchaseDraftChange>>,
    next_id: u64,
    started: bool,
}

#[derive(Default)]
pub struct SubscriptionHub {
    state: Mutex<HubState>,
}

impl SubscriptionHub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn start(self: &Arc<Self>, query: Arc<dyn SubscriptionQuery>) {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.started {
                return;
            }
            state.started = true;
        }
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let mut delay = Duration::from_secs(1);
            loop {
                tokio::time::sleep(delay).await;
                if hub.stop_if_idle() {
                    break;
                }
                match hub.poll(query.as_ref()).await {
                    Ok(true) => delay = Duration::from_secs(1),
                    Ok(false) => delay = (delay * 2).min(Duration::from_secs(5)),
                    Err(error) => {
                        tracing::warn!(?error, "GraphQL subscription poll failed");
                        delay = (delay * 2).min(Duration::from_secs(5));
                    }
                }
            }
        });
    }

    async fn poll(&self, query: &dyn SubscriptionQuery) -> Result<bool> {
        let purchases = self.poll_purchases(query).await?;
        let drafts = self.poll_drafts(query).await?;
        Ok(purchases || drafts)
    }

    async fn poll_purchases(&self, query: &dyn SubscriptionQuery) -> Result<bool> {
        let watches: Vec<(u64, Uuid, i64)> = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state
                .purchases
                .iter()
                .map(|(&id, watch)| (id, watch.key, watch.cursor))
                .collect()
        };
        if watches.is_empty() {
            return Ok(false);
        }
        let mut minimum_cursors = HashMap::new();
        let mut polled_watches = HashSet::with_capacity(watches.len());
        for (id, household, cursor) in watches {
            polled_watches.insert(id);
            minimum_cursors
                .entry(household)
                .and_modify(|minimum: &mut i64| *minimum = (*minimum).min(cursor))
                .or_insert(cursor);
        }
        let rows = query
            .purchase_events(minimum_cursors.into_iter().collect())
            .await
            .map_err(crate::internal_error)?;
        let item_ids: Vec<_> = rows
            .iter()
            .filter(|row| {
                row.entity_kind == "purchase_item" && row.event_type != "purchase.item.deleted"
            })
            .map(|row| row.entity_id)
            .collect();
        let item_purchases = if item_ids.is_empty() {
            HashMap::new()
        } else {
            query
                .purchase_ids_for_items(item_ids)
                .await
                .map_err(crate::internal_error)?
        };
        let mut pending = Vec::with_capacity(rows.len());
        let mut purchase_ids_by_household: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for row in rows {
            let PurchaseEvent {
                cursor,
                household_id: household,
                event_type,
                entity_kind: entity_type,
                entity_id,
                revision,
                changed_fields: fields,
                created_at,
                payload,
            } = row;
            let mapped = change_fields(
                &event_type,
                &entity_type,
                fields.iter().flatten().map(String::as_str),
            );
            let purchase_id = if event_type == "purchase.item.deleted" {
                payload
                    .get("purchaseId")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
            } else if entity_type == "purchase_item" {
                item_purchases.get(&entity_id).copied()
            } else {
                Some(entity_id)
            };
            if mapped.is_some()
                && let Some(purchase_id) = purchase_id
            {
                let ids = purchase_ids_by_household.entry(household).or_default();
                if !ids.contains(&purchase_id) {
                    ids.push(purchase_id);
                }
            }
            pending.push(PendingPurchaseEvent {
                cursor,
                household,
                entity_id,
                revision,
                created_at,
                mapped,
                purchase_id,
            });
        }
        let purchase_requests = purchase_ids_by_household
            .into_iter()
            .flat_map(|(household, purchase_ids)| {
                purchase_ids
                    .into_iter()
                    .map(move |purchase_id| (household, purchase_id))
            })
            .collect();
        let snapshots = query
            .purchase_snapshots(purchase_requests)
            .await
            .map_err(crate::internal_error)?;
        let mut purchase_projections = HashMap::new();
        for ((household, purchase_id), snapshot) in snapshots {
            let projection =
                purchase_mutations::purchase_projection(snapshot).map_err(crate::internal_error)?;
            purchase_projections.insert((household, purchase_id), projection);
        }
        let mut delivered = false;
        for row in pending {
            let PendingPurchaseEvent {
                cursor,
                household,
                entity_id,
                revision,
                created_at,
                mapped,
                purchase_id,
            } = row;
            let targets: Vec<u64> = self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .purchases
                .iter()
                .filter_map(|(id, watch)| {
                    (polled_watches.contains(id) && watch.key == household && watch.cursor < cursor)
                        .then_some(*id)
                })
                .collect();
            for id in targets {
                let Some((kind, entity_kind, changed_fields)) = mapped.clone() else {
                    self.advance_purchase(id, cursor);
                    continue;
                };
                let Some(purchase_id) = purchase_id else {
                    self.advance_purchase(id, cursor);
                    continue;
                };
                let Some(purchase) = purchase_projections.get(&(household, purchase_id)).cloned()
                else {
                    self.advance_purchase(id, cursor);
                    continue;
                };
                let node_kind = if entity_kind == PurchaseChangeEntity::PurchaseItem {
                    "PurchaseItem"
                } else {
                    "Purchase"
                };
                let change = PurchaseChange {
                    cursor: cursor.to_string(),
                    kind,
                    entity_kind,
                    entity_id: crate::node_query::encode_global_node_id(node_kind, entity_id),
                    revision: i32::try_from(revision).map_err(crate::internal_error)?,
                    changed_fields,
                    occurred_at: DateTime::from(created_at),
                    purchase,
                };
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(watch) = state.purchases.get_mut(&id) {
                    if watch.tx.try_send(change).is_ok() {
                        watch.cursor = cursor;
                        delivered = true;
                    } else {
                        state.purchases.remove(&id);
                    }
                }
            }
        }
        Ok(delivered)
    }

    fn advance_purchase(&self, id: u64, cursor: i64) {
        if let Some(watch) = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .purchases
            .get_mut(&id)
        {
            watch.cursor = cursor;
        }
    }

    async fn poll_drafts(&self, query: &dyn SubscriptionQuery) -> Result<bool> {
        let watches: Vec<(u64, Uuid, i64)> = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drafts
            .iter()
            .map(|(id, watch)| (*id, watch.key, watch.cursor))
            .collect();
        if watches.is_empty() {
            return Ok(false);
        }
        let minimum_cursors =
            watches
                .iter()
                .fold(HashMap::new(), |mut minimums, (_, draft_id, cursor)| {
                    minimums
                        .entry(*draft_id)
                        .and_modify(|minimum: &mut i64| *minimum = (*minimum).min(*cursor))
                        .or_insert(*cursor);
                    minimums
                });
        let revisions = query
            .shared_draft_revisions(minimum_cursors.into_iter().collect())
            .await
            .map_err(crate::internal_error)?;
        let mut delivered = false;
        for (id, draft_id, cursor) in watches {
            let revision = revisions.get(&draft_id).copied();
            if let Some(revision) = revision.filter(|revision| *revision > cursor) {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(watch) = state.drafts.get_mut(&id) {
                    if watch
                        .tx
                        .try_send(SharedPurchaseDraftChange {
                            cursor: revision.to_string(),
                        })
                        .is_ok()
                    {
                        watch.cursor = revision;
                        delivered = true;
                    } else {
                        state.drafts.remove(&id);
                    }
                }
            }
        }
        Ok(delivered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cross_context_application::subscriptions::{PurchaseSnapshot, SubscriptionQuery};

    struct EventQuery<'a> {
        event: PurchaseEvent,
        during_fetch: &'a (dyn Fn() + Sync),
    }

    #[async_trait::async_trait]
    impl SubscriptionQuery for EventQuery<'_> {
        async fn session_is_valid(
            &self,
            _: Uuid,
            _: [u8; 32],
        ) -> std::result::Result<bool, String> {
            Ok(true)
        }

        async fn household_access(&self, _: Uuid, _: Uuid) -> std::result::Result<bool, String> {
            Ok(true)
        }

        async fn latest_purchase_cursor(&self, _: Uuid) -> std::result::Result<i64, String> {
            Ok(0)
        }

        async fn purchase_events(
            &self,
            _: Vec<(Uuid, i64)>,
        ) -> std::result::Result<Vec<PurchaseEvent>, String> {
            (self.during_fetch)();
            Ok(vec![self.event.clone()])
        }

        async fn purchase_id_for_item(&self, _: Uuid) -> std::result::Result<Option<Uuid>, String> {
            Ok(None)
        }

        async fn purchase_snapshot(
            &self,
            _: Uuid,
            _: Uuid,
        ) -> std::result::Result<Option<PurchaseSnapshot>, String> {
            Ok(None)
        }

        async fn shared_draft_revision(
            &self,
            _: Uuid,
            _: i64,
        ) -> std::result::Result<Option<i64>, String> {
            Ok(None)
        }

        async fn shared_draft_is_accessible(
            &self,
            _: Uuid,
            _: Uuid,
        ) -> std::result::Result<bool, String> {
            Ok(true)
        }
    }

    #[test]
    fn purchase_updates_preserve_known_fields_and_report_unmapped_fields() {
        use PurchaseChangeField::{Correction, Other, ReviewStatus, Status};

        for (fields, expected) in [
            (
                vec!["reviewStatus", "status", "payer"],
                vec![ReviewStatus, Status, Other],
            ),
            (vec!["corrections"], vec![Correction]),
            (vec!["payer", "items"], vec![Other]),
        ] {
            assert_eq!(
                change_fields("purchase.updated", "purchase", fields.into_iter()),
                Some((
                    PurchaseChangeKind::Updated,
                    PurchaseChangeEntity::Purchase,
                    expected
                ))
            );
        }
    }

    #[tokio::test]
    async fn polling_only_advances_watches_in_the_query_snapshot() {
        let household_a = Uuid::now_v7();
        let household_b = Uuid::now_v7();
        let hub = SubscriptionHub::default();
        let (tx_a, _rx_a) = mpsc::channel(1);
        let (tx_b, _rx_b) = mpsc::channel(1);
        let watch_a = hub
            .register_purchase(household_a, 4, [1_u8; 32], tx_a)
            .unwrap();
        let watch_b = hub
            .register_purchase(household_b, 0, [1_u8; 32], tx_b)
            .unwrap();
        let (tx_late, _rx_late) = mpsc::channel(1);
        let late_id = std::sync::OnceLock::new();
        let query = EventQuery {
            during_fetch: &|| {
                late_id
                    .set(
                        hub.register_purchase(household_a, 0, [3_u8; 32], tx_late.clone())
                            .unwrap(),
                    )
                    .unwrap();
            },
            event: PurchaseEvent {
                cursor: 5,
                household_id: household_a,
                event_type: "unrelated.event".to_owned(),
                entity_kind: "purchase".to_owned(),
                entity_id: Uuid::now_v7(),
                revision: 1,
                changed_fields: Vec::new(),
                created_at: chrono::Utc::now(),
                payload: serde_json::json!({}),
            },
        };

        hub.poll_purchases(&query).await.unwrap();

        let state = hub.state.lock().unwrap();
        assert_eq!(state.purchases[&watch_a].cursor, 5);
        assert_eq!(state.purchases[&watch_b].cursor, 0);
        assert_eq!(state.purchases[late_id.get().unwrap()].cursor, 0);
    }

    #[tokio::test]
    async fn slow_consumer_is_evicted_without_blocking_other_watchers() {
        let draft_id = Uuid::now_v7();
        let hub = SubscriptionHub::default();
        let (tx_slow, mut rx_slow) = mpsc::channel(1);
        let (tx_fast, mut rx_fast) = mpsc::channel(2);
        let slow_id = hub
            .register_draft(draft_id, 0, [1_u8; 32], tx_slow)
            .unwrap();
        let fast_id = hub
            .register_draft(draft_id, 0, [2_u8; 32], tx_fast)
            .unwrap();

        {
            let mut state = hub.state.lock().unwrap();
            let tx = &mut state.drafts.get_mut(&slow_id).unwrap().tx;
            while tx
                .try_send(SharedPurchaseDraftChange { cursor: "0".into() })
                .is_ok()
            {}
        }

        struct DraftQuery {
            draft_id: Uuid,
        }
        #[async_trait::async_trait]
        impl SubscriptionQuery for DraftQuery {
            async fn session_is_valid(
                &self,
                _: Uuid,
                _: [u8; 32],
            ) -> std::result::Result<bool, String> {
                Ok(true)
            }
            async fn household_access(
                &self,
                _: Uuid,
                _: Uuid,
            ) -> std::result::Result<bool, String> {
                Ok(true)
            }
            async fn latest_purchase_cursor(&self, _: Uuid) -> std::result::Result<i64, String> {
                Ok(0)
            }
            async fn purchase_events(
                &self,
                _: Vec<(Uuid, i64)>,
            ) -> std::result::Result<Vec<PurchaseEvent>, String> {
                Ok(vec![])
            }
            async fn purchase_id_for_item(
                &self,
                _: Uuid,
            ) -> std::result::Result<Option<Uuid>, String> {
                Ok(None)
            }
            async fn purchase_snapshot(
                &self,
                _: Uuid,
                _: Uuid,
            ) -> std::result::Result<Option<PurchaseSnapshot>, String> {
                Ok(None)
            }
            async fn shared_draft_revision(
                &self,
                _: Uuid,
                _: i64,
            ) -> std::result::Result<Option<i64>, String> {
                Ok(Some(5))
            }
            async fn shared_draft_is_accessible(
                &self,
                _: Uuid,
                _: Uuid,
            ) -> std::result::Result<bool, String> {
                Ok(true)
            }
            async fn shared_draft_revisions(
                &self,
                _: Vec<(Uuid, i64)>,
            ) -> std::result::Result<HashMap<Uuid, i64>, String> {
                Ok(HashMap::from([(self.draft_id, 5)]))
            }
        }

        hub.poll_drafts(&DraftQuery { draft_id }).await.unwrap();
        let state = hub.state.lock().unwrap();
        assert!(!state.drafts.contains_key(&slow_id));
        assert_eq!(state.drafts[&fast_id].cursor, 5);
        drop(state);
        let _ = rx_slow.try_recv();
        assert_eq!(rx_fast.try_recv().unwrap().cursor, "5");
    }

    #[test]
    fn subscription_hub_enforces_per_session_limit() {
        let hub = SubscriptionHub::default();
        let session = [9_u8; 32];
        let mut receivers = Vec::new();
        for _ in 0..MAX_SUBSCRIPTIONS_PER_SESSION {
            let (tx, rx) = mpsc::channel(1);
            receivers.push(rx);
            hub.register_purchase(Uuid::now_v7(), 0, session, tx)
                .unwrap();
        }
        let (tx, _rx) = mpsc::channel(1);
        assert!(
            hub.register_purchase(Uuid::now_v7(), 0, session, tx)
                .is_err()
        );
    }

    #[derive(Default)]
    struct InaccessibleDraftQuery {
        revision_calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl SubscriptionQuery for InaccessibleDraftQuery {
        async fn session_is_valid(
            &self,
            _: Uuid,
            _: [u8; 32],
        ) -> std::result::Result<bool, String> {
            Ok(true)
        }

        async fn household_access(&self, _: Uuid, _: Uuid) -> std::result::Result<bool, String> {
            Ok(true)
        }

        async fn latest_purchase_cursor(&self, _: Uuid) -> std::result::Result<i64, String> {
            Ok(0)
        }

        async fn purchase_events(
            &self,
            _: Vec<(Uuid, i64)>,
        ) -> std::result::Result<Vec<PurchaseEvent>, String> {
            Ok(vec![])
        }

        async fn purchase_id_for_item(&self, _: Uuid) -> std::result::Result<Option<Uuid>, String> {
            Ok(None)
        }

        async fn purchase_snapshot(
            &self,
            _: Uuid,
            _: Uuid,
        ) -> std::result::Result<Option<PurchaseSnapshot>, String> {
            Ok(None)
        }

        async fn shared_draft_revision(
            &self,
            _: Uuid,
            _: i64,
        ) -> std::result::Result<Option<i64>, String> {
            self.revision_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Some(1))
        }

        async fn shared_draft_is_accessible(
            &self,
            _: Uuid,
            _: Uuid,
        ) -> std::result::Result<bool, String> {
            Ok(false)
        }
    }

    #[tokio::test]
    async fn inaccessible_draft_is_rejected_before_reading_its_revision() {
        let query = InaccessibleDraftQuery::default();
        let error = initial_draft_cursor(&query, Actor(Uuid::now_v7()), Uuid::now_v7(), None)
            .await
            .unwrap_err();
        assert_eq!(error.message, "shared purchase draft not found");
        assert_eq!(
            query
                .revision_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
    }
}

fn change_fields<'a>(
    event: &str,
    entity: &str,
    fields: impl Iterator<Item = &'a str>,
) -> Option<(
    PurchaseChangeKind,
    PurchaseChangeEntity,
    Vec<PurchaseChangeField>,
)> {
    let kind = match event {
        "purchase.created" => PurchaseChangeKind::Created,
        "purchase.posted" => PurchaseChangeKind::Posted,
        "purchase.updated" => PurchaseChangeKind::Updated,
        "purchase.item.updated" => PurchaseChangeKind::ItemUpdated,
        "purchase.item.deleted" => PurchaseChangeKind::ItemDeleted,
        "purchase.corrected" => PurchaseChangeKind::Corrected,
        _ => return None,
    };
    let entity_kind = if entity == "purchase_item" {
        PurchaseChangeEntity::PurchaseItem
    } else {
        PurchaseChangeEntity::Purchase
    };
    let mut mapped = Vec::new();
    for field in fields {
        let field = match field {
            "occurredAt" => PurchaseChangeField::OccurredAt,
            "merchant" => PurchaseChangeField::Merchant,
            "paymentAllocations" => PurchaseChangeField::PaymentAllocations,
            "status" => PurchaseChangeField::Status,
            "reviewStatus" => PurchaseChangeField::ReviewStatus,
            "correction" | "corrections" => PurchaseChangeField::Correction,
            "name" => PurchaseChangeField::Name,
            "amountYen" => PurchaseChangeField::AmountYen,
            "quantity" => PurchaseChangeField::Quantity,
            "printedUnitPrice" => PurchaseChangeField::PrintedUnitPrice,
            "categoryId" => PurchaseChangeField::CategoryId,
            "productVariantId" => PurchaseChangeField::ProductVariantId,
            "allocations" => PurchaseChangeField::Allocations,
            "tags" => PurchaseChangeField::Tags,
            "deleted" => PurchaseChangeField::Deleted,
            _ => PurchaseChangeField::Other,
        };
        if field != PurchaseChangeField::Other || !mapped.contains(&field) {
            mapped.push(field);
        }
    }
    Some((kind, entity_kind, mapped))
}

#[derive(Default)]
pub struct SubscriptionRoot;

#[Subscription]
impl SubscriptionRoot {
    async fn purchase_changes(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
    ) -> Result<impl Stream<Item = PurchaseChange>> {
        let query = Arc::clone(ctx.data::<Arc<dyn SubscriptionQuery>>()?);
        let actor = actor(ctx)?;
        let session_token_hash = ctx.data::<SessionTokenHash>()?.0;
        let hub = ctx.data::<Arc<SubscriptionHub>>()?;
        hub.check_capacity(session_token_hash)?;
        let household = decode_household_id(&household_id)?;
        authorize_session(query.as_ref(), actor, session_token_hash).await?;
        authorize_household(query.as_ref(), actor, household).await?;
        let cursor = match after {
            Some(value) if !value.is_empty() => parse_cursor(&value)?,
            _ => query
                .latest_purchase_cursor(household)
                .await
                .map_err(crate::internal_error)?,
        };
        let (tx, rx) = mpsc::channel(16);
        let id = hub.register_purchase(household, cursor, session_token_hash, tx)?;
        hub.start(Arc::clone(&query));
        let mut authorization_interval = tokio::time::interval(Duration::from_secs(30));
        authorization_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        authorization_interval.tick().await;
        Ok(futures_util::stream::unfold(
            (
                rx,
                query,
                actor,
                household,
                id,
                hub.clone(),
                session_token_hash,
                authorization_interval,
            ),
            |(
                mut rx,
                query,
                actor,
                household,
                id,
                hub,
                session_token_hash,
                mut authorization_interval,
            )| async move {
                loop {
                    tokio::select! {
                        value = futures_util::StreamExt::next(&mut rx) => match value {
                            Some(value) => {
                                if authorize_subscription(query.as_ref(), actor, session_token_hash, household).await.is_err() {
                                    hub.remove_purchase(id);
                                    return None;
                                }
                                return Some((value, (rx, query, actor, household, id, hub, session_token_hash, authorization_interval)));
                            }
                            None => {
                                hub.remove_purchase(id);
                                return None;
                            }
                        },
                        _ = authorization_interval.tick() => if authorize_subscription(query.as_ref(), actor, session_token_hash, household).await.is_err() { hub.remove_purchase(id); return None; },
                    }
                }
            },
        ))
    }

    async fn shared_purchase_draft_changes(
        &self,
        ctx: &Context<'_>,
        id: ID,
        after: Option<String>,
    ) -> Result<impl Stream<Item = SharedPurchaseDraftChange>> {
        let query = Arc::clone(ctx.data::<Arc<dyn SubscriptionQuery>>()?);
        let actor = actor(ctx)?;
        let session_token_hash = ctx.data::<SessionTokenHash>()?.0;
        let hub = ctx.data::<Arc<SubscriptionHub>>()?;
        hub.check_capacity(session_token_hash)?;
        let draft_id = Uuid::parse_str(id.as_str())
            .map_err(|_| Error::new("invalid shared purchase draft ID"))?;
        authorize_session(query.as_ref(), actor, session_token_hash).await?;
        let cursor = initial_draft_cursor(query.as_ref(), actor, draft_id, after).await?;
        let (tx, rx) = mpsc::channel(1);
        let watch_id = hub.register_draft(draft_id, cursor, session_token_hash, tx)?;
        hub.start(Arc::clone(&query));
        let mut authorization_interval = tokio::time::interval(Duration::from_secs(30));
        authorization_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        authorization_interval.tick().await;
        Ok(futures_util::stream::unfold(
            (
                rx,
                query,
                actor,
                draft_id,
                watch_id,
                hub.clone(),
                session_token_hash,
                authorization_interval,
            ),
            |(
                mut rx,
                query,
                actor,
                draft_id,
                watch_id,
                hub,
                session_token_hash,
                mut authorization_interval,
            )| async move {
                loop {
                    tokio::select! {
                        value = futures_util::StreamExt::next(&mut rx) => match value {
                            Some(value) => {
                                if authorize_session(query.as_ref(), actor, session_token_hash).await.is_err()
                                    || authorize_draft(query.as_ref(), actor, draft_id).await.is_err()
                                {
                                    hub.remove_draft(watch_id);
                                    return None;
                                }
                                return Some((value, (rx, query, actor, draft_id, watch_id, hub, session_token_hash, authorization_interval)));
                            }
                            None => {
                                hub.remove_draft(watch_id);
                                return None;
                            }
                        },
                        _ = authorization_interval.tick() => if authorize_session(query.as_ref(), actor, session_token_hash).await.is_err() || authorize_draft(query.as_ref(), actor, draft_id).await.is_err() { hub.remove_draft(watch_id); return None; },
                    }
                }
            },
        ))
    }
}

async fn authorize_session(
    query: &dyn SubscriptionQuery,
    actor: Actor,
    token_hash: [u8; 32],
) -> Result<()> {
    if query
        .session_is_valid(actor.0, token_hash)
        .await
        .map_err(crate::internal_error)?
    {
        Ok(())
    } else {
        Err(Error::new("authentication required"))
    }
}

async fn authorize_subscription(
    query: &dyn SubscriptionQuery,
    actor: Actor,
    token_hash: [u8; 32],
    household: Uuid,
) -> Result<()> {
    authorize_session(query, actor, token_hash).await?;
    authorize_household(query, actor, household).await
}

async fn authorize_household(
    query: &dyn SubscriptionQuery,
    actor: Actor,
    household: Uuid,
) -> Result<()> {
    query
        .household_access(actor.0, household)
        .await
        .map_err(crate::internal_error)?
        .then_some(())
        .ok_or_else(|| Error::new("household access denied"))
}

// 下書きの存在確認より先に認可を行う。順序が逆だと、他世帯のIDを指定したときに
// 拒否される前にDB参照が走り、存在有無を応答時間や負荷から推測できてしまう。
async fn initial_draft_cursor(
    query: &dyn SubscriptionQuery,
    actor: Actor,
    draft_id: Uuid,
    after: Option<String>,
) -> Result<i64> {
    authorize_draft(query, actor, draft_id).await?;
    let cursor = query
        .shared_draft_revision(draft_id, -1)
        .await
        .map_err(crate::internal_error)?
        .ok_or_else(|| Error::new("shared purchase draft not found"))?;
    after
        .filter(|value| !value.trim().is_empty())
        .map(|value| parse_cursor(&value))
        .transpose()?
        .map_or(Ok(cursor), Ok)
}

async fn authorize_draft(query: &dyn SubscriptionQuery, actor: Actor, id: Uuid) -> Result<()> {
    query
        .shared_draft_is_accessible(actor.0, id)
        .await
        .map_err(crate::internal_error)?
        .then_some(())
        .ok_or_else(|| Error::new("shared purchase draft not found"))
}

fn parse_cursor(value: &str) -> Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|cursor| *cursor >= 0)
        .ok_or_else(|| Error::new("invalid subscription cursor"))
}

impl SubscriptionHub {
    fn remove_closed_watches_locked(state: &mut HubState) {
        state.purchases.retain(|_, watch| !watch.tx.is_closed());
        state.drafts.retain(|_, watch| !watch.tx.is_closed());
    }

    fn stop_if_idle(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::remove_closed_watches_locked(&mut state);
        if state.purchases.is_empty() && state.drafts.is_empty() {
            state.started = false;
            true
        } else {
            false
        }
    }

    fn check_capacity_locked(state: &HubState, session_token_hash: [u8; 32]) -> Result<()> {
        if state.purchases.len() + state.drafts.len() >= MAX_SUBSCRIPTIONS_GLOBAL {
            return Err(Error::new("too many active subscriptions"));
        }
        let session_count = state
            .purchases
            .values()
            .filter(|watch| watch.session_token_hash == session_token_hash)
            .count()
            + state
                .drafts
                .values()
                .filter(|watch| watch.session_token_hash == session_token_hash)
                .count();
        if session_count >= MAX_SUBSCRIPTIONS_PER_SESSION {
            return Err(Error::new("too many active subscriptions for session"));
        }
        Ok(())
    }

    fn check_capacity(&self, session_token_hash: [u8; 32]) -> Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::remove_closed_watches_locked(&mut state);
        Self::check_capacity_locked(&state, session_token_hash)
    }

    fn register_purchase(
        &self,
        key: Uuid,
        cursor: i64,
        session_token_hash: [u8; 32],
        tx: mpsc::Sender<PurchaseChange>,
    ) -> Result<u64> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::remove_closed_watches_locked(&mut state);
        Self::check_capacity_locked(&state, session_token_hash)?;
        state.next_id += 1;
        let id = state.next_id;
        state.purchases.insert(
            id,
            Watch {
                key,
                cursor,
                session_token_hash,
                tx,
            },
        );
        Ok(id)
    }

    fn register_draft(
        &self,
        key: Uuid,
        cursor: i64,
        session_token_hash: [u8; 32],
        tx: mpsc::Sender<SharedPurchaseDraftChange>,
    ) -> Result<u64> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::remove_closed_watches_locked(&mut state);
        Self::check_capacity_locked(&state, session_token_hash)?;
        state.next_id += 1;
        let id = state.next_id;
        state.drafts.insert(
            id,
            Watch {
                key,
                cursor,
                session_token_hash,
                tx,
            },
        );
        Ok(id)
    }

    fn remove_purchase(&self, id: u64) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .purchases
            .remove(&id);
    }

    fn remove_draft(&self, id: u64) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drafts
            .remove(&id);
    }
}
