use super::{event_access_valid, load_event_batch, wait_for_shutdown};
use chrono::{Duration, Utc};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{
    household_events, household_members, households, members, oidc_sessions,
};
use uuid::Uuid;

#[tokio::test]
async fn shutdown_finishes_an_idle_event_stream() {
    use axum::{
        body::to_bytes,
        response::{
            IntoResponse,
            sse::{Event, Sse},
        },
    };
    use futures_util::{StreamExt, stream};
    use std::{convert::Infallible, time::Duration};

    let (shutdown, signal) = tokio::sync::watch::channel(false);
    let events =
        stream::pending::<Result<Event, Infallible>>().take_until(wait_for_shutdown(Some(signal)));
    let body = Sse::new(events).into_response().into_body();
    let read = to_bytes(body, 1024);
    tokio::pin!(read);
    assert!(futures_util::poll!(&mut read).is_pending());
    shutdown.send_replace(true);
    assert!(
        tokio::time::timeout(Duration::from_secs(1), read)
            .await
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn stream_access_requires_both_a_current_session_and_active_membership() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let member = Uuid::now_v7();
    let household = Uuid::now_v7();
    let token_hash = [1; 32];
    let mut conn = pool.get().await.unwrap();
    diesel::insert_into(members::table)
        .values((
            members::id.eq(member),
            members::oidc_subject.eq("event-stream-member"),
            members::display_name.eq("Event stream member"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    diesel::insert_into(households::table)
        .values((
            households::id.eq(household),
            households::name.eq("Event household"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    diesel::insert_into(household_members::table)
        .values((
            household_members::household_id.eq(household),
            household_members::member_id.eq(member),
            household_members::role.eq("OWNER"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    diesel::insert_into(oidc_sessions::table)
        .values((
            oidc_sessions::token_hash.eq(token_hash.as_slice()),
            oidc_sessions::member_id.eq(member),
            oidc_sessions::expiry.eq(Utc::now() + Duration::minutes(10)),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    drop(conn);

    assert!(
        event_access_valid(&pool, household, member, &token_hash)
            .await
            .unwrap()
    );
    assert!(
        !event_access_valid(&pool, household, member, &[2; 32])
            .await
            .unwrap()
    );
    assert!(
        !event_access_valid(&pool, Uuid::now_v7(), member, &token_hash)
            .await
            .unwrap()
    );

    let mut conn = pool.get().await.unwrap();
    // アクセス権はあるがイベントがない場合、イベント列がNULLの行からアクセス権だけ得られる。
    let (valid, events) = load_event_batch(&mut conn, household, member, &token_hash, 0)
        .await
        .unwrap();
    assert!(valid);
    assert!(events.is_empty());
    for entity_id in [Uuid::now_v7(), Uuid::now_v7()] {
        diesel::insert_into(household_events::table)
            .values((
                household_events::household_id.eq(household),
                household_events::event_type.eq("purchase.updated"),
                household_events::entity_kind.eq("purchase"),
                household_events::entity_id.eq(entity_id),
                household_events::revision.eq(1_i64),
                household_events::actor_id.eq(member),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let (valid, events) = load_event_batch(&mut conn, household, member, &token_hash, 0)
        .await
        .unwrap();
    assert!(valid);
    assert_eq!(events.len(), 2);
    let first_cursor = events[0].0;
    let (valid, events) = load_event_batch(&mut conn, household, member, &token_hash, first_cursor)
        .await
        .unwrap();
    assert!(valid);
    assert_eq!(events.len(), 1);
    // セッションが一致しなければ、イベントが存在していても行を返さない。
    let (valid, events) = load_event_batch(&mut conn, household, member, &[2; 32], 0)
        .await
        .unwrap();
    assert!(!valid);
    assert!(events.is_empty());
    drop(conn);

    let mut conn = pool.get().await.unwrap();
    diesel::update(
        household_members::table
            .filter(household_members::household_id.eq(household))
            .filter(household_members::member_id.eq(member)),
    )
    .set(household_members::left_at.eq(Some(Utc::now())))
    .execute(&mut conn)
    .await
    .unwrap();
    let (valid, events) = load_event_batch(&mut conn, household, member, &token_hash, 0)
        .await
        .unwrap();
    assert!(!valid);
    assert!(events.is_empty());
    drop(conn);
    assert!(
        !event_access_valid(&pool, household, member, &token_hash)
            .await
            .unwrap()
    );
    postgres.terminate().await.unwrap();
}

#[tokio::test]
async fn transient_polling_errors_keep_the_stream_alive_with_backoff() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    // マイグレーションを適用しないことで、ポーリング中の一時的なDBエラーを再現する。
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut state = super::EventsStreamState::new(
        pool,
        Uuid::now_v7(),
        Uuid::now_v7(),
        [3; 32],
        0,
    );
    let event = tokio::time::timeout(std::time::Duration::from_secs(5), state.next_event())
        .await
        .expect("stream must not end on a transient database error")
        .expect("stream must yield a keepalive");
    assert!(event.is_ok());
    assert_eq!(state.retry_delay(), std::time::Duration::from_secs(2));
}
