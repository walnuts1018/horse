use std::sync::atomic::{AtomicUsize, Ordering};

use bookkeeping_application::purchase_search_query::{
    PurchaseAmountTarget, PurchasePendingReason, PurchaseSearchFilter, PurchaseSearchQuery,
    PurchaseSourceKind,
};
use bookkeeping_domain::purchase_payer::PurchasePayer;
use cross_context_application::subscriptions::SubscriptionQuery;
use cross_context_postgres::{
    purchase_search_query::PostgresPurchaseSearchQuery,
    schema::public::{
        evidence_links, household_events, household_members, households, members,
        purchase_item_member_allocations, purchase_items, purchase_payers, purchases,
        source_documents,
    },
    subscriptions::PostgresSubscriptionQuery,
};
use diesel::connection::{Instrumentation, InstrumentationEvent, set_default_instrumentation};
use diesel::{ExpressionMethods, insert_into};
use diesel_async::{
    RunQueryDsl,
    pooled_connection::{AsyncDieselConnectionManager, RecyclingMethod, bb8::Pool},
};
use horse_postgres_common::AsyncPgConnection;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

static QUERY_COUNT: AtomicUsize = AtomicUsize::new(0);

fn count_queries() -> Option<Box<dyn Instrumentation>> {
    Some(Box::new(|event: InstrumentationEvent<'_>| {
        if let InstrumentationEvent::StartQuery { .. } = event {
            QUERY_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }))
}

#[tokio::test]
async fn purchase_events_and_multiple_purchase_snapshots_use_bounded_queries() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    set_default_instrumentation(count_queries).unwrap();
    let mut manager_config =
        diesel_async::pooled_connection::ManagerConfig::<AsyncPgConnection>::default();
    manager_config.recycling_method = RecyclingMethod::Fast;
    let manager = AsyncDieselConnectionManager::<AsyncPgConnection>::new_with_config(
        postgres.connection_url(),
        manager_config,
    );
    let pool = Pool::builder().build(manager).await.unwrap();

    let household_id = Uuid::now_v7();
    let member_id = Uuid::now_v7();
    let purchase_ids = [Uuid::now_v7(), Uuid::now_v7()];
    let occurred_at = "2026-10-16T12:00:00Z"
        .parse::<chrono::DateTime<chrono::Utc>>()
        .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        insert_into(households::table)
            .values((
                households::id.eq(household_id),
                households::name.eq("Subscription batch hydration"),
                households::default_allocation_version.eq(1_i64),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(members::table)
            .values((
                members::id.eq(member_id),
                members::oidc_subject.eq(format!("subscription-batch-{member_id}")),
                members::display_name.eq("Subscription batch test"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(household_id),
                household_members::member_id.eq(member_id),
                household_members::role.eq("OWNER"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        for (index, purchase_id) in purchase_ids.iter().copied().enumerate() {
            insert_into(purchases::table)
                .values((
                    purchases::id.eq(purchase_id),
                    purchases::household_id.eq(household_id),
                    purchases::occurred_at.eq(occurred_at),
                    purchases::merchant.eq(format!("Market {index}")),
                    purchases::status.eq("DRAFT"),
                    purchases::revision.eq(1_i64),
                    purchases::created_by.eq(member_id),
                    purchases::allocation_rule_version.eq(0_i64),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
            insert_into(household_events::table)
                .values((
                    household_events::household_id.eq(household_id),
                    household_events::event_type.eq("purchase.updated"),
                    household_events::entity_kind.eq("purchase"),
                    household_events::entity_id.eq(purchase_id),
                    household_events::revision.eq(2_i64),
                    household_events::changed_fields.eq(vec![Some("merchant".to_owned())]),
                    household_events::payload.eq(serde_json::json!({})),
                    household_events::actor_id.eq(member_id),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
        }
    }

    QUERY_COUNT.store(0, Ordering::Relaxed);
    let query = PostgresSubscriptionQuery::new(pool.clone());
    let events = query
        .purchase_events(vec![(household_id, 0)])
        .await
        .unwrap();
    assert_eq!(events.len(), 2);
    let snapshots = query
        .purchase_snapshots(
            purchase_ids
                .iter()
                .map(|purchase_id| (household_id, *purchase_id))
                .collect(),
        )
        .await
        .unwrap();
    assert_eq!(snapshots.len(), 2);
    assert_eq!(
        snapshots[&(household_id, purchase_ids[0])].merchant,
        "Market 0"
    );
    assert_eq!(
        snapshots[&(household_id, purchase_ids[1])].merchant,
        "Market 1"
    );
    let two_purchase_query_count = AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed);
    // 購読スナップショットは同じ読取トランザクションで本体・品目・証跡を取得し、購読に含まれない財務詳細は読まない。
    const SNAPSHOT_QUERY_LIMIT: usize = 10;
    assert!(
        two_purchase_query_count <= SNAPSHOT_QUERY_LIMIT + 1,
        "event and snapshot queries: {two_purchase_query_count}",
    );

    let additional_purchase_ids = (0..6).map(|_| Uuid::now_v7()).collect::<Vec<_>>();
    {
        let mut conn = pool.get().await.unwrap();
        for (index, purchase_id) in additional_purchase_ids.iter().copied().enumerate() {
            let purchase_index = index + purchase_ids.len();
            insert_into(purchases::table)
                .values((
                    purchases::id.eq(purchase_id),
                    purchases::household_id.eq(household_id),
                    purchases::occurred_at.eq(occurred_at),
                    purchases::merchant.eq(format!("Market {purchase_index}")),
                    purchases::status.eq("DRAFT"),
                    purchases::revision.eq(1_i64),
                    purchases::created_by.eq(member_id),
                    purchases::allocation_rule_version.eq(0_i64),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
            insert_into(household_events::table)
                .values((
                    household_events::household_id.eq(household_id),
                    household_events::event_type.eq("purchase.updated"),
                    household_events::entity_kind.eq("purchase"),
                    household_events::entity_id.eq(purchase_id),
                    household_events::revision.eq(2_i64),
                    household_events::changed_fields.eq(vec![Some("merchant".to_owned())]),
                    household_events::payload.eq(serde_json::json!({})),
                    household_events::actor_id.eq(member_id),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
        }
    }

    QUERY_COUNT.store(0, Ordering::Relaxed);
    let all_purchase_ids = purchase_ids
        .into_iter()
        .chain(additional_purchase_ids)
        .collect::<Vec<_>>();
    let events = query
        .purchase_events(vec![(household_id, 0)])
        .await
        .unwrap();
    assert_eq!(events.len(), all_purchase_ids.len());
    QUERY_COUNT.store(0, Ordering::Relaxed);
    let snapshots = query
        .purchase_snapshots(
            all_purchase_ids
                .iter()
                .map(|purchase_id| (household_id, *purchase_id))
                .collect(),
        )
        .await
        .unwrap();
    assert_eq!(snapshots.len(), all_purchase_ids.len());
    let eight_purchase_snapshot_query_count = AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed);
    assert!(
        eight_purchase_snapshot_query_count <= SNAPSHOT_QUERY_LIMIT,
        "snapshot queries: {eight_purchase_snapshot_query_count}",
    );
    assert_eq!(
        eight_purchase_snapshot_query_count,
        two_purchase_query_count - 1
    );

    let search = PostgresPurchaseSearchQuery::new(pool.clone());
    let filter = PurchaseSearchFilter {
        household_id,
        own_confirmed_manual: false,
        from: None,
        to: None,
        origin: None,
        status: None,
        review_status: None,
        spending_scope: None,
        has_evidence: None,
        search: None,
        reporting_merchant: None,
        category_id: None,
        uncategorized: false,
        tag_id: None,
        payment_account_id: None,
        pool_id: None,
        payer: None,
        allocation_member_id: None,
        source_kind: None,
        pending_reason: None,
        minimum_amount: None,
        maximum_amount: None,
        amount_target: PurchaseAmountTarget::Purchase,
        highest_amount_first: false,
    };
    QUERY_COUNT.store(0, Ordering::Relaxed);
    let first = search
        .query(member_id, filter.clone(), None, None, Some(2), None)
        .await
        .unwrap();
    let first_query_count = AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed);
    QUERY_COUNT.store(0, Ordering::Relaxed);
    let all = search
        .query(member_id, filter.clone(), None, None, Some(8), None)
        .await
        .unwrap();
    assert_eq!(
        AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed),
        first_query_count
    );
    assert_eq!(all.rows.len(), 8);
    assert_eq!(first.rows, all.rows[..2]);
    assert_eq!(all.sync_cursor, events.last().unwrap().cursor);

    let second_household_id = Uuid::now_v7();
    let second_purchase_id = Uuid::now_v7();
    {
        let mut conn = pool.get().await.unwrap();
        insert_into(households::table)
            .values((
                households::id.eq(second_household_id),
                households::name.eq("Another subscription household"),
                households::default_allocation_version.eq(1_i64),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(second_household_id),
                household_members::member_id.eq(member_id),
                household_members::role.eq("OWNER"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(purchases::table)
            .values((
                purchases::id.eq(second_purchase_id),
                purchases::household_id.eq(second_household_id),
                purchases::occurred_at.eq(occurred_at),
                purchases::merchant.eq("Other household market"),
                purchases::status.eq("DRAFT"),
                purchases::revision.eq(1_i64),
                purchases::created_by.eq(member_id),
                purchases::allocation_rule_version.eq(0_i64),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
    }

    QUERY_COUNT.store(0, Ordering::Relaxed);
    let cross_household_snapshots = query
        .purchase_snapshots(
            all_purchase_ids
                .iter()
                .map(|purchase_id| (household_id, *purchase_id))
                .chain(std::iter::once((second_household_id, second_purchase_id)))
                .collect(),
        )
        .await
        .unwrap();
    assert_eq!(cross_household_snapshots.len(), all_purchase_ids.len() + 1);
    assert_eq!(
        cross_household_snapshots[&(second_household_id, second_purchase_id)].merchant,
        "Other household market"
    );
    assert_eq!(
        AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed),
        eight_purchase_snapshot_query_count
    );

    QUERY_COUNT.store(0, Ordering::Relaxed);
    let two_purchases = search
        .purchases_by_ids(member_id, &[household_id], &all_purchase_ids[..2])
        .await
        .unwrap();
    let two_purchase_batch_query_count = AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed);
    assert_eq!(two_purchases.len(), 2);
    QUERY_COUNT.store(0, Ordering::Relaxed);
    let many_purchases = search
        .purchases_by_ids(member_id, &[household_id], &all_purchase_ids)
        .await
        .unwrap();
    assert_eq!(many_purchases.len(), all_purchase_ids.len());
    assert_eq!(
        AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed),
        two_purchase_batch_query_count
    );
    let unauthorized = search
        .purchases_by_ids(member_id, &[Uuid::now_v7()], &[all_purchase_ids[0]])
        .await
        .unwrap();
    assert!(unauthorized.is_empty());

    let earlier_household_event = Uuid::now_v7();
    {
        let mut conn = pool.get().await.unwrap();
        for _ in 0..200 {
            insert_into(household_events::table)
                .values((
                    household_events::household_id.eq(second_household_id),
                    household_events::event_type.eq("purchase.updated"),
                    household_events::entity_kind.eq("purchase"),
                    household_events::entity_id.eq(Uuid::now_v7()),
                    household_events::revision.eq(1_i64),
                    household_events::actor_id.eq(member_id),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
        }
        insert_into(household_events::table)
            .values((
                household_events::household_id.eq(second_household_id),
                household_events::event_type.eq("purchase.updated"),
                household_events::entity_kind.eq("purchase"),
                household_events::entity_id.eq(earlier_household_event),
                household_events::revision.eq(1_i64),
                household_events::actor_id.eq(member_id),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        for _ in 0..101 {
            insert_into(household_events::table)
                .values((
                    household_events::household_id.eq(household_id),
                    household_events::event_type.eq("purchase.updated"),
                    household_events::entity_kind.eq("purchase"),
                    household_events::entity_id.eq(Uuid::now_v7()),
                    household_events::revision.eq(1_i64),
                    household_events::actor_id.eq(member_id),
                ))
                .execute(&mut *conn)
                .await
                .unwrap();
        }
    }
    let events = query
        .purchase_events(vec![(household_id, 8), (second_household_id, 200)])
        .await
        .unwrap();
    assert_eq!(events.len(), 100);
    assert_eq!(events[0].entity_id, earlier_household_event);
    assert!(
        events
            .iter()
            .any(|event| event.entity_id == earlier_household_event)
    );
    let oldest_purchase = all.rows.last().unwrap().id;
    let item_id = Uuid::now_v7();
    let source_id = Uuid::now_v7();
    {
        let conn = &mut *pool.get().await.unwrap();
        diesel::update(purchases::table)
            .filter(purchases::id.eq(oldest_purchase))
            .set(purchases::review_status.eq("pending"))
            .execute(conn)
            .await
            .unwrap();
        insert_into(purchase_payers::table)
            .values((
                purchase_payers::household_id.eq(household_id),
                purchase_payers::purchase_id.eq(oldest_purchase),
                purchase_payers::kind.eq("MEMBER"),
                purchase_payers::member_id.eq(Some(member_id)),
            ))
            .execute(conn)
            .await
            .unwrap();
        insert_into(purchase_items::table)
            .values((
                purchase_items::id.eq(item_id),
                purchase_items::household_id.eq(household_id),
                purchase_items::purchase_id.eq(oldest_purchase),
                purchase_items::name.eq("Coffee"),
                purchase_items::amount_yen.eq(300_i64),
            ))
            .execute(conn)
            .await
            .unwrap();
        insert_into(purchase_item_member_allocations::table)
            .values((
                purchase_item_member_allocations::household_id.eq(household_id),
                purchase_item_member_allocations::purchase_id.eq(oldest_purchase),
                purchase_item_member_allocations::item_id.eq(item_id),
                purchase_item_member_allocations::member_id.eq(member_id),
                purchase_item_member_allocations::weight.eq(1),
                purchase_item_member_allocations::amount_yen.eq(300_i64),
            ))
            .execute(conn)
            .await
            .unwrap();
        insert_into(source_documents::table)
            .values((
                source_documents::id.eq(source_id),
                source_documents::household_id.eq(household_id),
                source_documents::sha256.eq("a".repeat(64)),
                source_documents::object_key.eq(format!("receipt/{source_id}")),
                source_documents::mime_type.eq("image/jpeg"),
                source_documents::source_kind.eq("receipt"),
                source_documents::created_by.eq(member_id),
            ))
            .execute(conn)
            .await
            .unwrap();
        insert_into(evidence_links::table)
            .values((
                evidence_links::id.eq(Uuid::now_v7()),
                evidence_links::household_id.eq(household_id),
                evidence_links::source_document_id.eq(source_id),
                evidence_links::entity_kind.eq("purchase"),
                evidence_links::entity_id.eq(oldest_purchase),
                evidence_links::created_by.eq(member_id),
            ))
            .execute(conn)
            .await
            .unwrap();
    }
    let newer_purchase = all.rows[0].id;
    {
        let conn = &mut *pool.get().await.unwrap();
        diesel::update(purchases::table)
            .filter(purchases::id.eq(newer_purchase))
            .set(purchases::review_status.eq("pending"))
            .execute(conn)
            .await
            .unwrap();
        insert_into(purchase_items::table)
            .values((
                purchase_items::id.eq(Uuid::now_v7()),
                purchase_items::household_id.eq(household_id),
                purchase_items::purchase_id.eq(newer_purchase),
                purchase_items::name.eq("Tea"),
                purchase_items::amount_yen.eq(100_i64),
            ))
            .execute(conn)
            .await
            .unwrap();
    }
    QUERY_COUNT.store(0, Ordering::Relaxed);
    let snapshot = query
        .purchase_snapshot(household_id, oldest_purchase)
        .await
        .unwrap()
        .unwrap();
    let with_items_query_count = AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed);
    assert!(
        with_items_query_count <= SNAPSHOT_QUERY_LIMIT + 2,
        "snapshot queries with items: {with_items_query_count}",
    );
    assert_eq!(snapshot.total_yen, 300);
    assert_eq!(snapshot.source_kinds, ["receipt"]);
    assert_eq!(snapshot.items[0].id, item_id);
    QUERY_COUNT.store(0, Ordering::Relaxed);
    let snapshots = query
        .purchase_snapshots(vec![
            (household_id, oldest_purchase),
            (household_id, newer_purchase),
        ])
        .await
        .unwrap();
    let batched_with_items_query_count = AtomicUsize::load(&QUERY_COUNT, Ordering::Relaxed);
    assert_eq!(batched_with_items_query_count, with_items_query_count);
    assert_eq!(
        snapshots[&(household_id, oldest_purchase)].items[0].id,
        item_id
    );
    assert_eq!(snapshots[&(household_id, newer_purchase)].total_yen, 100);

    let review_filter = PurchaseSearchFilter {
        review_status: Some(bookkeeping_domain::review::ReviewStatus::Pending),
        highest_amount_first: true,
        ..filter.clone()
    };
    let review_page = search
        .query(member_id, review_filter.clone(), None, None, Some(1), None)
        .await
        .unwrap();
    assert_eq!(review_page.total_count, 2);
    assert!(review_page.has_extra);
    let top = &review_page.rows[0];
    assert_eq!(top.id, oldest_purchase);
    let next = search
        .query(
            member_id,
            review_filter,
            Some(
                bookkeeping_application::purchase_search_query::PurchaseSearchCursor {
                    id: top.id,
                    occurred_at: Some(top.occurred_at),
                    total_yen: Some(top.purchase.total_yen),
                },
            ),
            None,
            Some(1),
            None,
        )
        .await
        .unwrap();
    assert_eq!(next.rows[0].id, newer_purchase);
    assert!(!next.has_extra);

    let filtered = search
        .query(
            member_id,
            PurchaseSearchFilter {
                payer: Some(PurchasePayer::Member(member_id)),
                allocation_member_id: Some(member_id),
                source_kind: Some(PurchaseSourceKind::Receipt),
                pending_reason: Some(PurchasePendingReason::NeedsReview),
                ..filter
            },
            None,
            None,
            Some(1),
            None,
        )
        .await
        .unwrap();
    assert_eq!(filtered.total_count, 1);
    assert_eq!(filtered.rows[0].id, oldest_purchase);
}
