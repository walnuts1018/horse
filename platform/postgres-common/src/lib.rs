use diesel::{ExpressionMethods, insert_into};
use diesel_async::{
    AsyncConnection, RunQueryDsl,
    pooled_connection::{
        AsyncDieselConnectionManager, PoolError,
        bb8::{Pool, RunError as PoolRunError},
    },
};
use std::{future::Future, pin::Pin};
use uuid::Uuid;

pub use diesel_async::AsyncPgConnection;
pub mod household_events;
pub mod schema;

/// 日本標準時。日付の境界や会計期間の判定は日本時間で行うため、各所で同じオフセットを組み立てずここを参照する。
pub const TOKYO_OFFSET: chrono::FixedOffset = match chrono::FixedOffset::east_opt(9 * 60 * 60) {
    Some(offset) => offset,
    None => panic!("JST offset is valid"),
};

/// UTC時刻を日本時間の日付へ変換する。会計期間は日本時間の暦日で区切られる。
pub fn tokyo_period_start(at: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDate {
    at.with_timezone(&TOKYO_OFFSET).date_naive()
}

pub type PgPool = Pool<AsyncPgConnection>;

#[derive(Debug)]
pub enum TransactionError<E> {
    Pool(PoolRunError),
    Database(diesel::result::Error),
    Workflow(E),
}

impl<E> From<diesel::result::Error> for TransactionError<E> {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn with_transaction<T, E>(
    pool: &PgPool,
    operation: impl for<'connection> FnOnce(
        &'connection mut AsyncPgConnection,
    ) -> Pin<
        Box<dyn Future<Output = Result<T, TransactionError<E>>> + Send + 'connection>,
    > + Send,
) -> Result<T, TransactionError<E>>
where
    T: Send,
    E: Send,
{
    let mut pooled = pool.get().await.map_err(TransactionError::Pool)?;
    (*pooled)
        .transaction::<T, TransactionError<E>, _>(async |conn| operation(conn).await)
        .await
}

pub async fn with_serializable_transaction<T, E>(
    pool: &PgPool,
    operation: impl for<'connection> FnOnce(
        &'connection mut AsyncPgConnection,
    ) -> Pin<
        Box<dyn Future<Output = Result<T, TransactionError<E>>> + Send + 'connection>,
    > + Send,
) -> Result<T, TransactionError<E>>
where
    T: Send,
    E: Send,
{
    let mut pooled = pool.get().await.map_err(TransactionError::Pool)?;
    pooled
        .build_transaction()
        .serializable()
        .run(async |conn| operation(conn).await)
        .await
}

pub fn is_unique_violation(error: &diesel::result::Error) -> bool {
    matches!(
        error,
        diesel::result::Error::DatabaseError(diesel::result::DatabaseErrorKind::UniqueViolation, _)
    )
}

pub fn is_retryable_serialization_or_deadlock(error: &diesel::result::Error) -> bool {
    match error {
        diesel::result::Error::DatabaseError(kind, info) => {
            matches!(
                kind,
                diesel::result::DatabaseErrorKind::SerializationFailure
            ) || info.message().contains("deadlock detected")
                || info.message().contains("could not serialize")
        }
        _ => false,
    }
}

pub async fn sleep_retry_backoff(attempt: u32) {
    let jitter_ms = u64::from(Uuid::now_v7().as_bytes()[15] % 15);
    let backoff_ms = 15_u64.saturating_mul(1_u64 << attempt.min(6)) + jitter_ms;
    tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
}

#[derive(Clone, Copy)]
enum IsolationLevel {
    ReadCommitted,
    Serializable,
}

/// トランザクション分離レベルを指定して、直列化失敗・デッドロック時にリトライする。
/// リトライ待機の前にコネクションをプールへ返すため、競合が続いても他のリクエストがプールを枯渇しない。
/// 呼び出し元が持つ可変状態はcontextとして渡す。クロージャに捕捉させると、接続のライフタイムに対する
/// 高階トレイト境界を満たせず、状態の借用がfutureに残ってしまうため。
async fn with_isolation_retry<T, E, C>(
    pool: &PgPool,
    isolation_level: IsolationLevel,
    context: &mut C,
    mut operation: impl for<'connection> FnMut(
        &'connection mut C,
        &'connection mut AsyncPgConnection,
    ) -> Pin<
        Box<dyn Future<Output = Result<T, TransactionError<E>>> + Send + 'connection>,
    > + Send,
) -> Result<T, TransactionError<E>>
where
    T: Send,
    E: Send,
    C: Send,
{
    const MAX_ATTEMPTS: u32 = 4;
    let mut attempt = 0_u32;
    loop {
        let mut pooled = pool.get().await.map_err(TransactionError::Pool)?;
        let result = {
            let transaction = pooled.build_transaction();
            let mut transaction = match isolation_level {
                IsolationLevel::ReadCommitted => transaction.read_committed(),
                IsolationLevel::Serializable => transaction.serializable(),
            };
            transaction
                .run(async |conn| operation(context, conn).await)
                .await
        };
        match result {
            Err(TransactionError::Database(ref err))
                if attempt + 1 < MAX_ATTEMPTS && is_retryable_serialization_or_deadlock(err) =>
            {
                attempt += 1;
                // 待機中にコネクションを保持したままだと、競合が続く間プールが枯渇する。
                drop(pooled);
                sleep_retry_backoff(attempt).await;
            }
            other => return other,
        }
    }
}

pub async fn with_serializable_retry<T, E, C>(
    pool: &PgPool,
    context: &mut C,
    operation: impl for<'connection> FnMut(
        &'connection mut C,
        &'connection mut AsyncPgConnection,
    ) -> Pin<
        Box<dyn Future<Output = Result<T, TransactionError<E>>> + Send + 'connection>,
    > + Send,
) -> Result<T, TransactionError<E>>
where
    T: Send,
    E: Send,
    C: Send,
{
    with_isolation_retry(pool, IsolationLevel::Serializable, context, operation).await
}

pub async fn with_read_committed_retry<T, E, C>(
    pool: &PgPool,
    context: &mut C,
    operation: impl for<'connection> FnMut(
        &'connection mut C,
        &'connection mut AsyncPgConnection,
    ) -> Pin<
        Box<dyn Future<Output = Result<T, TransactionError<E>>> + Send + 'connection>,
    > + Send,
) -> Result<T, TransactionError<E>>
where
    T: Send,
    E: Send,
    C: Send,
{
    with_isolation_retry(pool, IsolationLevel::ReadCommitted, context, operation).await
}

pub async fn connect(database_url: impl Into<String>) -> Result<PgPool, PoolError> {
    let manager = AsyncDieselConnectionManager::<AsyncPgConnection>::new(database_url.into());
    Pool::builder().build(manager).await
}

pub use household_events::insert_ui_change;

/// 文字列のUUIDを各クレート固有のエラー型へ変換するparse_uuidを生成する。
/// 同じ変換とエラー生成を各所で書き分けると、フィールド名の扱いや変換方法がずれるため共通化する。
#[macro_export]
macro_rules! define_parse_uuid {
    ($error:ty, $to_error:expr) => {
        fn parse_uuid(value: &str, field: &'static str) -> Result<uuid::Uuid, $error> {
            uuid::Uuid::parse_str(value).map_err(|_| $to_error(field, value))
        }
    };
}

pub async fn insert_evidence_link(
    conn: &mut AsyncPgConnection,
    link: evidence_application::EvidenceLink,
) -> Result<usize, diesel::result::Error> {
    use schema::public::evidence_links;

    let query = insert_into(evidence_links::table).values((
        evidence_links::id.eq(Uuid::now_v7()),
        evidence_links::household_id.eq(link.household_id),
        evidence_links::source_document_id.eq(link.source_document_id),
        evidence_links::observation_id.eq(None::<Uuid>),
        evidence_links::source_reference.eq(link.source_reference),
        evidence_links::entity_kind.eq(link.entity_kind),
        evidence_links::entity_id.eq(link.entity_id),
        evidence_links::item_id.eq(link.item_id),
        evidence_links::evidence_region.eq(link.evidence_region),
        evidence_links::observation.eq(link.observation),
        evidence_links::created_by.eq(link.actor_id),
        evidence_links::created_at.eq(link.created_at),
    ));
    if link.ignore_duplicate {
        query.on_conflict_do_nothing().execute(conn).await
    } else {
        query.execute(conn).await
    }
}

/// カーソルページネーションで `page_size + 1` 件取得した結果を切り詰め、逆方向時は元の並び順へ戻す。
pub fn truncate_and_orient_page<T>(
    mut rows: Vec<T>,
    page_size: usize,
    backward: bool,
) -> (Vec<T>, bool) {
    let has_extra = rows.len() > page_size;
    rows.truncate(page_size);
    if backward {
        rows.reverse();
    }
    (rows, has_extra)
}

#[cfg(test)]
mod tests {
    use super::truncate_and_orient_page;

    #[test]
    fn backward_pagination_truncates_sentinel_before_reversing() {
        let rows = vec!["item_3", "item_2", "item_1"];
        let (page, has_extra) = truncate_and_orient_page(rows, 2, true);
        assert_eq!(page, vec!["item_2", "item_3"]);
        assert!(has_extra);
    }

    #[test]
    fn forward_pagination_truncates_sentinel_without_reversing() {
        let rows = vec!["item_1", "item_2", "item_3"];
        let (page, has_extra) = truncate_and_orient_page(rows, 2, false);
        assert_eq!(page, vec!["item_1", "item_2"]);
        assert!(has_extra);
    }
}
