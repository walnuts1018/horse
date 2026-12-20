use std::collections::BTreeMap;

use bookkeeping_application::ui_changes::purchase_updated;
use bookkeeping_domain::MAX_YEN;
use bookkeeping_postgres::period_lock::is_period_frozen;
use chrono::{DateTime, Datelike, FixedOffset, Utc};
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{Array, BigInt, Bool, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TransactionError, insert_ui_change, with_serializable_transaction,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MAX_PURCHASES: usize = 50;
const MAX_ITEMS: i64 = 5_000;
type TxError = TransactionError<MergeError>;

// A merge changes the purchase revision without applying the suggestion. Use the committed
// merge history so earlier merges retire the same suggestions without rewriting their records.
pub(crate) const UNAPPLIED_SHARED_PROPOSAL_OUTSIDE_MERGE: &str = "
    q.approval IS NULL AND NOT (q.proposed ? 'webPatch')
    AND NOT EXISTS (
        SELECT 1 FROM purchase_merge_sources s
        WHERE s.household_id = q.household_id AND s.source_id = q.purchase_id
    )
    AND NOT EXISTS (
        SELECT 1 FROM purchase_merges m
        WHERE m.household_id = q.household_id AND m.destination_id = q.purchase_id
          AND m.destination_revision > q.base_revision
    )";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PurchaseVersion {
    pub purchase_id: Uuid,
    pub revision: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MergeCommand {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub destination: PurchaseVersion,
    pub sources: Vec<PurchaseVersion>,
    pub occurred_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MergePreview {
    pub destination: PurchaseVersion,
    pub sources: Vec<PurchaseVersion>,
    pub occurred_at: DateTime<Utc>,
    pub date_precision: String,
    pub total_yen: i64,
    pub member_amounts: BTreeMap<Uuid, i64>,
    pub item_count: i64,
    pub affected_proposal_ids: Vec<Uuid>,
    pub evidence_count: usize,
    pub evidence_fingerprint: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MergeOutcome {
    pub operation_id: Uuid,
    pub destination_id: Uuid,
    pub revision: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MergeError {
    InvalidSelection,
    NotFound,
    Changed,
    LegacyAccounting,
    DifferentPurchase,
    UnsupportedEvidence,
    InvalidAmounts,
    Persistence,
}

#[derive(QueryableByName)]
struct Purchase {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Text)]
    status: String,
    #[diesel(sql_type = Text)]
    review_status: String,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    date_precision: String,
    #[diesel(sql_type = Text)]
    merchant: String,
    #[diesel(sql_type = Nullable<Text>)]
    payer_kind: Option<String>,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    payer_member_id: Option<Uuid>,
    #[diesel(sql_type = Bool)]
    legacy: bool,
}

#[derive(QueryableByName)]
struct Id {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
}

#[derive(QueryableByName)]
struct Amounts {
    #[diesel(sql_type = BigInt)]
    item_count: i64,
    #[diesel(sql_type = BigInt)]
    purchase_count: i64,
    #[diesel(sql_type = BigInt)]
    total_yen: i64,
    #[diesel(sql_type = Bool)]
    complete: bool,
}

#[derive(QueryableByName)]
struct MemberAmount {
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
}

#[derive(QueryableByName)]
struct PriorMerge {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    destination_id: Uuid,
    #[diesel(sql_type = BigInt)]
    destination_revision: i64,
    #[diesel(sql_type = Jsonb)]
    preview: Value,
}

pub async fn preview(pool: &PgPool, command: MergeCommand) -> Result<MergePreview, MergeError> {
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            require_access(conn, command.household_id, command.actor_id).await?;
            load_preview(conn, command).await
        })
    })
    .await
    .map_err(map_error)
}

pub async fn apply(
    pool: &PgPool,
    command: MergeCommand,
    expected: MergePreview,
    idempotency_key: String,
) -> Result<MergeOutcome, MergeError> {
    if !(1..=200).contains(&idempotency_key.len())
        || idempotency_key.trim() != idempotency_key
        || idempotency_key.chars().any(char::is_control)
    {
        return Err(MergeError::InvalidSelection);
    }
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            require_access(conn, command.household_id, command.actor_id).await?;
            let household = command.household_id;
            let actor = command.actor_id;
            let destination = command.destination.purchase_id;
            let request = json!({"command": command, "preview": expected});
            if let Some(prior) = sql_query(
                "SELECT id, destination_id, destination_revision, preview
                 FROM purchase_merges
                 WHERE household_id = $1 AND merged_by = $2 AND idempotency_key = $3",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(actor)
            .bind::<Text, _>(&idempotency_key)
            .get_result::<PriorMerge>(conn)
            .await
            .optional()?
            {
                if prior.preview != request {
                    return Err(reject(MergeError::Changed));
                }
                return Ok(MergeOutcome {
                    operation_id: prior.id,
                    destination_id: prior.destination_id,
                    revision: prior.destination_revision,
                });
            }
            let actual = load_preview(conn, command).await?;
            if actual != expected {
                return Err(reject(MergeError::Changed));
            }
            let now = Utc::now();
            let operation = Uuid::now_v7();
            let next_revision = actual.destination.revision + 1;
            let source_ids: Vec<_> = actual
                .sources
                .iter()
                .map(|source| source.purchase_id)
                .collect();
            sql_query(
                "INSERT INTO purchase_merges
                    (id, household_id, destination_id, merged_by, idempotency_key, preview,
                     merged_at, destination_revision)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind::<SqlUuid, _>(operation)
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(destination)
            .bind::<SqlUuid, _>(actor)
            .bind::<Text, _>(&idempotency_key)
            .bind::<Jsonb, _>(&request)
            .bind::<Timestamptz, _>(now)
            .bind::<BigInt, _>(next_revision)
            .execute(conn)
            .await?;
            sql_query(
                "INSERT INTO purchase_merge_sources
                    (household_id, source_id, merge_id, original_purchase, item_ids, evidence_ids)
                 SELECT p.household_id, p.id, $3, to_jsonb(p),
                    ARRAY(SELECT i.id FROM purchase_items i
                          WHERE i.household_id = p.household_id AND i.purchase_id = p.id
                          ORDER BY i.id),
                    ARRAY(SELECT e.id FROM evidence_links e
                          WHERE e.household_id = p.household_id AND e.purchase_id = p.id
                          ORDER BY e.id)
                 FROM purchases p WHERE p.household_id = $1 AND p.id = ANY($2)",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<Array<SqlUuid>, _>(&source_ids)
            .bind::<SqlUuid, _>(operation)
            .execute(conn)
            .await?;

            conn.batch_execute(
                "SET CONSTRAINTS purchase_merge_item_shares_fk, purchase_merge_item_tags_fk,
                   purchase_merge_item_products_fk, purchase_merge_item_evidence_fk DEFERRED",
            )
            .await?;
            for statement in [
                "UPDATE purchase_items SET purchase_id = $3
                 WHERE household_id = $1 AND purchase_id = ANY($2)",
                "UPDATE purchase_item_member_allocations SET purchase_id = $3
                 WHERE household_id = $1 AND purchase_id = ANY($2)",
                "UPDATE purchase_item_tags SET purchase_id = $3
                 WHERE household_id = $1 AND purchase_id = ANY($2)",
                "UPDATE product_corrections SET purchase_id = $3
                 WHERE household_id = $1 AND purchase_id = ANY($2)",
                "UPDATE evidence_links SET entity_id = $3
                 WHERE household_id = $1 AND purchase_id = ANY($2)",
                "UPDATE source_confirmations SET entity_id = $3
                 WHERE household_id = $1 AND purchase_id = ANY($2) AND status = 'confirmed'",
            ] {
                sql_query(statement)
                    .bind::<SqlUuid, _>(household)
                    .bind::<Array<SqlUuid>, _>(&source_ids)
                    .bind::<SqlUuid, _>(destination)
                    .execute(conn)
                    .await?;
            }
            // 移動後の会計に統合前と同じ品目数・負担額が残らなければ、一覧と精算で同じ集計にならない。
            let (amounts, members) = read_amounts(conn, household, &[destination]).await?;
            if amounts.item_count != actual.item_count
                || amounts.total_yen != actual.total_yen
                || !amounts.complete
                || members != actual.member_amounts
            {
                return Err(reject(MergeError::InvalidAmounts));
            }
            sql_query(
                "UPDATE purchases SET status = 'DRAFT', review_status = 'deleted',
                    confirmed_by_member_id = NULL, confirmed_at = NULL,
                    revision = revision + 1, updated_at = $3
                 WHERE household_id = $1 AND id = ANY($2)",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<Array<SqlUuid>, _>(&source_ids)
            .bind::<Timestamptz, _>(now)
            .execute(conn)
            .await?;
            sql_query(
                "UPDATE purchases SET occurred_at = $3, date_precision = $4,
                    revision = revision + 1, updated_at = $5
                 WHERE household_id = $1 AND id = $2",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(destination)
            .bind::<Timestamptz, _>(actual.occurred_at)
            .bind::<Text, _>(&actual.date_precision)
            .bind::<Timestamptz, _>(now)
            .execute(conn)
            .await?;
            for source in &actual.sources {
                insert_ui_change(
                    conn,
                    household,
                    source.purchase_id,
                    source.revision + 1,
                    actor,
                    now,
                    purchase_updated(["reviewStatus", "status", "items"]).with_payload(json!({
                        "before": {"reviewStatus": "confirmed"},
                        "after": {"reviewStatus": "deleted"},
                        "canReopen": false,
                        "mergedInto": destination,
                        "mergeId": operation,
                    })),
                )
                .await?;
            }
            insert_ui_change(
                conn,
                household,
                destination,
                next_revision,
                actor,
                now,
                purchase_updated(["occurredAt", "items"]).with_payload(json!({
                    "mergedSources": source_ids,
                    "mergeId": operation,
                })),
            )
            .await?;
            Ok(MergeOutcome {
                operation_id: operation,
                destination_id: destination,
                revision: next_revision,
            })
        })
    })
    .await
    .map_err(map_error)
}

pub async fn merged_into(
    pool: &PgPool,
    household: Uuid,
    actor: Uuid,
    source: Uuid,
) -> Result<Option<Uuid>, MergeError> {
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            require_access(conn, household, actor).await?;
            let row = sql_query(
                "SELECT m.destination_id AS id FROM purchase_merge_sources s
                 JOIN purchase_merges m ON m.household_id = s.household_id AND m.id = s.merge_id
                 WHERE s.household_id = $1 AND s.source_id = $2",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(source)
            .get_result::<Id>(conn)
            .await
            .optional()?;
            Ok(row.map(|row| row.id))
        })
    })
    .await
    .map_err(map_error)
}

async fn require_access(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    actor: Uuid,
) -> Result<(), TxError> {
    if !household_postgres::household_access::lock_household_for_share(conn, household).await? {
        return Err(reject(MergeError::NotFound));
    }
    let role =
        household_postgres::household_access::active_member_role(conn, household, actor).await?;
    authorize(role.as_deref(), Operation::FinancialData)
        .map_err(|_| reject(MergeError::NotFound))?;
    Ok(())
}

async fn load_preview(
    conn: &mut AsyncPgConnection,
    mut command: MergeCommand,
) -> Result<MergePreview, TxError> {
    let household = command.household_id;
    let destination = command.destination.purchase_id;
    if command.sources.is_empty() || command.sources.len() >= MAX_PURCHASES {
        return Err(reject(MergeError::InvalidSelection));
    }
    command
        .sources
        .sort_unstable_by_key(|source| source.purchase_id);
    let versions: BTreeMap<_, _> = std::iter::once(command.destination)
        .chain(command.sources.iter().copied())
        .map(|row| (row.purchase_id, row.revision))
        .collect();
    if versions.len() != command.sources.len() + 1
        || versions
            .values()
            .any(|revision| !(1..i64::MAX).contains(revision))
    {
        return Err(reject(MergeError::InvalidSelection));
    }
    let ids: Vec<_> = versions.keys().copied().collect();
    let rows = sql_query(
        "SELECT p.id, p.revision, p.status, p.review_status, p.occurred_at, p.date_precision,
            p.merchant, payer.kind AS payer_kind, payer.member_id AS payer_member_id,
            (p.payment_account_id IS NOT NULL OR
             EXISTS (SELECT 1 FROM purchase_payments WHERE household_id = p.household_id AND purchase_id = p.id) OR
             EXISTS (SELECT 1 FROM purchase_allocations WHERE household_id = p.household_id AND purchase_id = p.id) OR
             EXISTS (SELECT 1 FROM purchase_member_burdens WHERE household_id = p.household_id AND purchase_id = p.id) OR
             EXISTS (SELECT 1 FROM journals WHERE household_id = p.household_id AND source_id = p.id) OR
             EXISTS (SELECT 1 FROM ledger_entries WHERE household_id = p.household_id AND source_id = p.id) OR
             EXISTS (SELECT 1 FROM purchase_corrections WHERE household_id = p.household_id AND purchase_id = p.id) OR
             EXISTS (SELECT 1 FROM recorded_purchase_adjustments WHERE household_id = p.household_id AND purchase_id = p.id)
            ) AS legacy
         FROM purchases p LEFT JOIN purchase_payers payer
           ON payer.household_id = p.household_id AND payer.purchase_id = p.id
         WHERE p.household_id = $1 AND p.id = ANY($2) ORDER BY p.id FOR UPDATE OF p",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<Array<SqlUuid>, _>(&ids)
    .load::<Purchase>(conn)
    .await?;
    if rows.len() != ids.len() {
        return Err(reject(MergeError::NotFound));
    }
    let target = rows
        .iter()
        .find(|row| row.id == destination)
        .ok_or_else(|| reject(MergeError::NotFound))?;
    let tokyo = FixedOffset::east_opt(9 * 3600).expect("valid Tokyo offset");
    let date = target.occurred_at.with_timezone(&tokyo).date_naive();
    let occurred_at = command.occurred_at.unwrap_or(target.occurred_at);
    let purchase_times = rows.iter().map(|row| row.occurred_at);
    if occurred_at.with_timezone(&tokyo).date_naive() != date
        || !all_merge_times_elapsed(Utc::now(), occurred_at, purchase_times)
    {
        return Err(reject(MergeError::DifferentPurchase));
    }
    let month = date
        .with_day(1)
        .ok_or_else(|| reject(MergeError::InvalidSelection))?;
    if is_period_frozen(conn, household, month).await? {
        return Err(reject(MergeError::LegacyAccounting));
    }
    for row in &rows {
        if row.revision != versions[&row.id]
            || row.status != "POSTED"
            || row.review_status != "confirmed"
        {
            return Err(reject(MergeError::Changed));
        }
        if row.legacy || row.payer_kind.is_none() {
            return Err(reject(MergeError::LegacyAccounting));
        }
        if row.payer_kind.as_deref() == Some("UNKNOWN")
            || row.payer_kind != target.payer_kind
            || row.payer_member_id != target.payer_member_id
            || row.merchant.trim() != target.merchant.trim()
            || row.occurred_at.with_timezone(&tokyo).date_naive() != date
        {
            return Err(reject(MergeError::DifferentPurchase));
        }
    }
    // 過去の統合元のURLを一段で解決できるよう、すでに統合先になった会計は移動元にしない。
    let source_ids: Vec<_> = command
        .sources
        .iter()
        .map(|source| source.purchase_id)
        .collect();
    if sql_query("SELECT id FROM purchase_merges WHERE household_id = $1 AND destination_id = ANY($2) LIMIT 1")
        .bind::<SqlUuid, _>(household)
        .bind::<Array<SqlUuid>, _>(&source_ids)
        .get_result::<Id>(conn)
        .await
        .optional()?
        .is_some()
    {
        return Err(reject(MergeError::InvalidSelection));
    }
    // 同一の証憑が会計単位で複数の元会計に紐づくと、単純移動は一意制約に触れ、
    // 片方を削除すると対応する登録理由や訂正履歴が失われる。
    if sql_query(
        "SELECT min(id::text)::uuid AS id FROM evidence_links
         WHERE household_id = $1 AND purchase_id = ANY($2) AND item_id IS NULL
         GROUP BY source_document_id, source_reference HAVING count(*) > 1 LIMIT 1",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<Array<SqlUuid>, _>(&ids)
    .get_result::<Id>(conn)
    .await
    .optional()?
    .is_some()
    {
        return Err(reject(MergeError::UnsupportedEvidence));
    }
    let (amounts, member_amounts) = read_amounts(conn, household, &ids).await?;
    if !amounts.complete
        || amounts.purchase_count != ids.len() as i64
        || !(1..=MAX_ITEMS).contains(&amounts.item_count)
        || !(-MAX_YEN..=MAX_YEN).contains(&amounts.total_yen)
    {
        return Err(reject(MergeError::InvalidAmounts));
    }
    let affected_proposal_ids = sql_query(format!(
        "SELECT q.id FROM mcp_purchase_correction_proposals q
         WHERE q.household_id = $1 AND q.purchase_id = ANY($2)
           AND {UNAPPLIED_SHARED_PROPOSAL_OUTSIDE_MERGE} AND q.withdrawn_at IS NULL
         ORDER BY q.id LIMIT 1001"
    ))
    .bind::<SqlUuid, _>(household)
    .bind::<Array<SqlUuid>, _>(&ids)
    .load::<Id>(conn)
    .await?;
    if affected_proposal_ids.len() > 1_000 {
        return Err(reject(MergeError::InvalidSelection));
    }
    let evidence_ids = sql_query(
        "SELECT id FROM evidence_links WHERE household_id = $1 AND purchase_id = ANY($2)
         ORDER BY id LIMIT 5001",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<Array<SqlUuid>, _>(&ids)
    .load::<Id>(conn)
    .await?;
    if evidence_ids.len() > 5_000 {
        return Err(reject(MergeError::UnsupportedEvidence));
    }
    Ok(MergePreview {
        destination: command.destination,
        sources: command.sources,
        occurred_at,
        date_precision: if command.occurred_at.is_some() {
            "DATE_TIME".into()
        } else {
            target.date_precision.clone()
        },
        total_yen: amounts.total_yen,
        member_amounts,
        item_count: amounts.item_count,
        affected_proposal_ids: affected_proposal_ids
            .into_iter()
            .map(|row| row.id)
            .collect(),
        evidence_count: evidence_ids.len(),
        evidence_fingerprint: hex::encode(
            evidence_ids
                .iter()
                .fold(Sha256::new(), |mut hash, row| {
                    hash.update(row.id.as_bytes());
                    hash
                })
                .finalize(),
        ),
    })
}

async fn read_amounts(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchases: &[Uuid],
) -> Result<(Amounts, BTreeMap<Uuid, i64>), TxError> {
    let amounts = sql_query(
        "SELECT count(*) AS item_count, count(DISTINCT i.purchase_id) AS purchase_count,
                COALESCE(sum(i.amount_yen), 0)::bigint AS total_yen,
                COALESCE(bool_and(i.amount_yen = a.allocated), false) AS complete
         FROM purchase_items i CROSS JOIN LATERAL (
             SELECT COALESCE(sum(a.amount_yen), 0) AS allocated
             FROM purchase_item_member_allocations a
             WHERE a.household_id = i.household_id AND a.purchase_id = i.purchase_id
               AND a.item_id = i.id
         ) a WHERE i.household_id = $1 AND i.purchase_id = ANY($2)",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<Array<SqlUuid>, _>(purchases)
    .get_result::<Amounts>(conn)
    .await?;
    let members = sql_query(
        "SELECT member_id, sum(amount_yen)::bigint AS amount_yen
         FROM purchase_item_member_allocations
         WHERE household_id = $1 AND purchase_id = ANY($2)
         GROUP BY member_id HAVING sum(amount_yen) <> 0",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<Array<SqlUuid>, _>(purchases)
    .load::<MemberAmount>(conn)
    .await?;
    Ok((
        amounts,
        members
            .into_iter()
            .map(|row| (row.member_id, row.amount_yen))
            .collect(),
    ))
}

fn all_merge_times_elapsed(
    now: DateTime<Utc>,
    merged_at: DateTime<Utc>,
    purchase_times: impl IntoIterator<Item = DateTime<Utc>>,
) -> bool {
    // The balance excludes purchases at or after its cutoff. Moving an item across that cutoff
    // would change the current balance even when the item's amount and allocation stay unchanged.
    std::iter::once(merged_at)
        .chain(purchase_times)
        .all(|occurred_at| occurred_at < now)
}

fn reject(error: MergeError) -> TxError {
    TransactionError::Workflow(error)
}

fn map_error(error: TxError) -> MergeError {
    match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error)
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error)
                || horse_postgres_common::is_unique_violation(&error) =>
        {
            MergeError::Changed
        }
        TransactionError::Database(_) | TransactionError::Pool(_) => MergeError::Persistence,
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};

    use super::all_merge_times_elapsed;

    #[test]
    fn merge_cannot_pull_a_same_day_future_purchase_into_current_settlement() {
        let at = |value: &str| value.parse::<DateTime<Utc>>().unwrap();
        let midnight = at("2026-12-20T00:00:00+09:00");
        let now = at("2026-12-20T00:30:00+09:00");
        let before = at("2026-12-20T00:15:00+09:00");
        let after = at("2026-12-20T01:00:00+09:00");

        assert!(all_merge_times_elapsed(now, before, [midnight, before]));
        assert!(!all_merge_times_elapsed(now, before, [midnight, after]));
        assert!(!all_merge_times_elapsed(now, after, [midnight, before]));
        assert!(!all_merge_times_elapsed(now, before, [midnight, now]));
    }
}
