use std::{borrow::Cow, io::Error, sync::Arc};

use axum::{
    body::{Body, Bytes},
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{Jsonb, Uuid as SqlUuid},
};
use diesel_async::{AsyncPgConnection, RunQueryDsl};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::{Semaphore, SemaphorePermit, mpsc, oneshot};
use uuid::Uuid;

use crate::{ApiState, SessionPrincipal, with_no_store};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Format {
    Csv,
    Json,
}

#[derive(Deserialize)]
pub(crate) struct ExportQuery {
    format: Format,
}

type Output = mpsc::Sender<Result<Bytes, Error>>;

static EXPORT_SLOTS: Semaphore = Semaphore::const_new(4);
pub(crate) type ExportSlot = SemaphorePermit<'static>;

pub(crate) fn reserve_slot() -> Option<ExportSlot> {
    EXPORT_SLOTS.try_acquire().ok()
}

#[derive(QueryableByName)]
struct Record {
    #[diesel(sql_type = Jsonb)]
    record: Value,
}

const BASIC_DATASETS: &[&str] = &[
    "account_incomes",
    "account_movements",
    "accounting_periods",
    "accounts",
    "allocation_defaults",
    "allocation_rule_weights",
    "allocation_rules",
    "budgets",
    "budget_versions",
    "categories",
    "correction_member_burdens",
    "evidence_link_rationale_revisions",
    "evidence_links",
    "funding_obligations",
    "funding_schedules",
    "household_member_allocation_defaults",
    "household_member_allocation_retirements",
    "journal_entries",
    "ledger_entries",
    "merchant_aliases",
    "payment_identifiers",
    "pool_funding_rules",
    "pool_funding_shares",
    "pools",
    "product_aliases",
    "product_concepts",
    "product_corrections",
    "product_variants",
    "purchase_allocations",
    "purchase_correction_allocations",
    "purchase_correction_payments",
    "purchase_corrections",
    "purchase_item_member_allocations",
    "purchase_item_tags",
    "purchase_items",
    "purchase_member_allocation_weights",
    "purchase_member_burdens",
    "purchase_memo_revisions",
    "purchase_merge_sources",
    "purchase_payers",
    "purchase_payment_funding_snapshots",
    "purchase_payments",
    "purchase_timestamp_corrections",
    "purchases",
    "recorded_purchase_adjustment_member_deltas",
    "recorded_purchase_adjustments",
    "recurring_expense_matches",
    "recurring_expenses",
    "settlement_adjustments",
    "settlement_run_adjustments",
    "settlement_run_lines",
    "settlement_run_purchase_snapshots",
    "settlement_runs",
    "shared_purchase_drafts",
    "source_document_attachments",
    "source_observations",
    "tags",
    "transfers",
];

const CUSTOM_DATASETS: &[(&str, &str)] = &[
    (
        "households",
        "SELECT to_jsonb(t) AS record FROM households t WHERE id = $1",
    ),
    (
        "household_members",
        "SELECT to_jsonb(hm) || jsonb_build_object('display_name', m.display_name) AS record
                           FROM household_members hm JOIN members m ON m.id = hm.member_id
                           WHERE hm.household_id = $1",
    ),
    (
        "household_invitations",
        "SELECT to_jsonb(t) - 'token_hash' AS record FROM household_invitations t WHERE household_id = $1",
    ),
    (
        "journals",
        "SELECT to_jsonb(t) - 'idempotency_key' AS record FROM journals t WHERE household_id = $1",
    ),
    (
        "mcp_purchase_correction_proposals",
        "SELECT (to_jsonb(t) - 'idempotency_key' - 'approval') ||
                jsonb_build_object('approval', approval - 'preview_id') AS record
         FROM mcp_purchase_correction_proposals t
         WHERE household_id = $1 AND (approval IS NOT NULL OR NOT (proposed ? 'webPatch'))",
    ),
    (
        "purchase_merges",
        "SELECT to_jsonb(t) - 'idempotency_key' AS record FROM purchase_merges t WHERE household_id = $1",
    ),
    (
        "shared_deposits",
        "SELECT to_jsonb(t) - 'idempotency_key' AS record FROM shared_deposits t WHERE household_id = $1",
    ),
    (
        "shared_deposit_revisions",
        "SELECT to_jsonb(t) - 'idempotency_key' AS record FROM shared_deposit_revisions t WHERE household_id = $1",
    ),
    (
        "personal_transfer_revisions",
        "SELECT to_jsonb(t) - 'idempotency_key' AS record FROM personal_transfer_revisions t WHERE household_id = $1",
    ),
    (
        "source_observation_actions",
        "SELECT jsonb_build_object(
                    'id', action.id,
                    'household_id', action.household_id,
                    'document_id', action.document_id,
                    'observation_id', action.observation_id,
                    'actor_id', action.actor_id,
                    'action', action.action,
                    'purchase_id', purchase.id,
                    'reason', action.reason,
                    'agent_name', action.agent_name,
                    'previous_links', previous.links,
                    'created_at', action.created_at
                ) AS record
         FROM source_observation_actions action
         LEFT JOIN purchases purchase
            ON purchase.household_id = action.household_id AND purchase.id = action.purchase_id
         CROSS JOIN LATERAL (
            SELECT COALESCE(jsonb_agg(jsonb_build_object(
                       'purchase_id', purchase.id,
                       'item_id', item.id,
                       'created_by', member.member_id
                   ) ORDER BY link.ordinality), '[]'::jsonb) AS links
            FROM jsonb_array_elements(action.previous_links) WITH ORDINALITY AS link(value, ordinality)
            LEFT JOIN purchase_items item
                ON item.household_id = action.household_id AND item.purchase_id = purchase.id
                AND item.id::text = link.value->>'item_id'
            LEFT JOIN household_members member
                ON member.household_id = action.household_id
                AND member.member_id::text = link.value->>'created_by'
            WHERE purchase.id::text = link.value->>'purchase_id'
              AND action.household_id::text = link.value->>'household_id'
              AND action.document_id::text = link.value->>'source_document_id'
         ) previous
         WHERE action.household_id = $1",
    ),
    (
        "source_confirmations",
        "SELECT to_jsonb(t) - 'idempotency_key' AS record FROM source_confirmations t WHERE household_id = $1",
    ),
    (
        "source_documents",
        "SELECT to_jsonb(t) - 'object_key' - 'analysis_object_key' AS record FROM source_documents t WHERE household_id = $1",
    ),
];

pub(crate) async fn download(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Path(household): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Response {
    let household_id = match horse_graphql_api::node_id::decode(
        &household,
        horse_graphql_api::node_id::NodeKind::Household,
    ) {
        Ok(id) => id,
        Err(_) => return with_no_store(StatusCode::NOT_FOUND.into_response()),
    };
    download_snapshot(state.pool, household_id, principal.member_id, query.format).await
}

async fn download_snapshot(
    pool: horse_postgres_common::PgPool,
    household_id: Uuid,
    actor_id: Uuid,
    format: Format,
) -> Response {
    let Some(slot) = reserve_slot() else {
        return with_no_store(StatusCode::TOO_MANY_REQUESTS.into_response());
    };
    download_snapshot_with_slot(pool, household_id, actor_id, format, slot).await
}

pub(crate) async fn download_snapshot_with_slot(
    pool: horse_postgres_common::PgPool,
    household_id: Uuid,
    actor_id: Uuid,
    format: Format,
    slot: ExportSlot,
) -> Response {
    let (writer, reader) = mpsc::channel::<Result<Bytes, Error>>(16);
    let (ready, authorized) = oneshot::channel();
    // 接続が切断されても、DBトランザクションが終了するまでは次の書き出し枠を空けない。
    let stream_slot = Arc::new(slot);
    let producer_slot = Arc::clone(&stream_slot);
    tokio::spawn(async move {
        let _slot = producer_slot;
        let mut conn = match pool.get().await {
            Ok(conn) => conn,
            Err(error) => {
                tracing::error!(?error, "Household export connection failed");
                let _ = ready.send(StatusCode::SERVICE_UNAVAILABLE);
                return;
            }
        };
        let result = conn
            .build_transaction()
            .read_only()
            .repeatable_read()
            .run::<_, ExportError, _>(async |conn| {
                let role = household_postgres::household_access::active_member_role_in_snapshot(
                    conn,
                    household_id,
                    actor_id,
                )
                .await?;
                if role.as_deref() != Some("OWNER") {
                    let _ = ready.send(StatusCode::NOT_FOUND);
                    return Ok(());
                }
                if ready.send(StatusCode::OK).is_err() {
                    return Ok(());
                }
                write_export(conn, household_id, format, &writer).await
            })
            .await;
        match result {
            Ok(()) if matches!(format, Format::Json) => {
                let _ = send(&writer, "}}\n").await;
            }
            Err(error) if !matches!(error, ExportError::Disconnected) => {
                tracing::error!(%error, "Household export failed");
                let _ = writer
                    .send(Err(Error::other("Household export failed")))
                    .await;
            }
            _ => {}
        }
    });
    let status = authorized.await.unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
    if status != StatusCode::OK {
        return with_no_store(status.into_response());
    }
    let (content_type, disposition) = match format {
        Format::Csv => (
            "text/csv; charset=utf-8",
            "attachment; filename=\"horse.csv\"",
        ),
        Format::Json => ("application/json", "attachment; filename=\"horse.json\""),
    };
    let body = Body::from_stream(stream::unfold(
        (reader, stream_slot),
        |(mut receiver, slot)| async {
            receiver.recv().await.map(|chunk| (chunk, (receiver, slot)))
        },
    ));
    let mut response = with_no_store(body.into_response());
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static(disposition),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

#[derive(Debug)]
enum ExportError {
    Database(diesel::result::Error),
    Csv(csv::Error),
    Disconnected,
}

impl From<diesel::result::Error> for ExportError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

impl From<csv::Error> for ExportError {
    fn from(error: csv::Error) -> Self {
        Self::Csv(error)
    }
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => error.fmt(formatter),
            Self::Csv(error) => error.fmt(formatter),
            Self::Disconnected => formatter.write_str("Export reader disconnected"),
        }
    }
}

async fn write_export(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    format: Format,
    output: &Output,
) -> Result<(), ExportError> {
    // 送信待ちの行を制限し、ダウンロードが遅い場合も家計簿全体をプロセスに保持しない。
    match format {
        Format::Csv => {
            send(
                output,
                "\u{feff}dataset,record_id,date,label,amount_yen,record_json\r\n",
            )
            .await?
        }
        Format::Json => send(output, "{\"format_version\":1,\"datasets\":{").await?,
    }
    let queries = CUSTOM_DATASETS
        .iter()
        .map(|&(name, sql)| (name, Cow::Borrowed(sql)))
        .chain(BASIC_DATASETS.iter().map(|&table| {
            (
                table,
                Cow::Owned(format!(
                    "SELECT to_jsonb(t) AS record FROM {table} t WHERE household_id = $1"
                )),
            )
        }));
    for (index, (name, sql)) in queries.enumerate() {
        if matches!(format, Format::Json) {
            let prefix = if index == 0 { "" } else { "," };
            send(output, format!("{prefix}\"{name}\":[")).await?;
        }
        let mut records = sql_query(sql.into_owned())
            .bind::<SqlUuid, _>(household_id)
            .load_stream::<Record>(conn)
            .await?;
        let mut first = true;
        while let Some(record) = records.next().await {
            let record = record?.record;
            let line = match format {
                Format::Csv => csv_record(name, &record)?,
                Format::Json => {
                    let prefix = if first { "" } else { "," };
                    format!("{prefix}{record}").into_bytes()
                }
            };
            send(output, line).await?;
            first = false;
        }
        if matches!(format, Format::Json) {
            send(output, "]").await?;
        }
    }
    Ok(())
}

async fn send(output: &Output, content: impl Into<Bytes>) -> Result<(), ExportError> {
    output
        .send(Ok(content.into()))
        .await
        .map_err(|_| ExportError::Disconnected)
}

fn text_field<'a>(record: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|key| record.get(key).and_then(Value::as_str))
        .unwrap_or("")
}

fn csv_record(dataset: &str, record: &Value) -> Result<Vec<u8>, csv::Error> {
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(Vec::new());
    let id = text_field(record, &["id", "purchase_id", "member_id"]);
    let date = text_field(
        record,
        &[
            "occurred_at",
            "period_start",
            "effective_from",
            "created_at",
        ],
    );
    let label = text_field(
        record,
        &[
            "name",
            "merchant",
            "label",
            "description",
            "original_filename",
            "display_name",
            "reason",
        ],
    );
    let amount = ["amount_yen", "amount_delta_yen", "paid_yen"]
        .into_iter()
        .find_map(|key| record.get(key).and_then(Value::as_i64))
        .map_or(String::new(), |amount| amount.to_string());
    writer.write_record([
        dataset,
        &spreadsheet_text(id),
        &spreadsheet_text(date),
        &spreadsheet_text(label),
        &amount,
        &record.to_string(),
    ])?;
    writer
        .into_inner()
        .map_err(|error| csv::Error::from(error.into_error()))
}

fn spreadsheet_text(value: &str) -> Cow<'_, str> {
    let leading = value
        .trim_start_matches(|character: char| character.is_whitespace() || character.is_control());
    if leading.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || value.starts_with(['\t', '\r', '\n'])
    {
        return Cow::Owned(format!("'{value}"));
    }
    Cow::Borrowed(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn export_requires_ownership_and_keeps_the_snapshot_tenant_scoped() {
        use axum::body::to_bytes;
        use diesel_async::SimpleAsyncConnection;

        let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
        horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
        let pool = horse_postgres_common::connect(postgres.connection_url())
            .await
            .unwrap();
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            "INSERT INTO households(id, name) VALUES
                ('00000000-0000-0000-0000-000000000001', 'First'),
                ('00000000-0000-0000-0000-000000000002', 'Second');
            INSERT INTO members(id, oidc_subject, display_name) VALUES
                ('00000000-0000-0000-0000-000000000010', 'private-oidc-id', 'First member'),
                ('00000000-0000-0000-0000-000000000011', 'other-oidc-id', 'Second member');
            INSERT INTO household_members(household_id, member_id, role) VALUES
                ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER'),
                ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000011', 'OWNER'),
                ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000011', 'MEMBER');
            INSERT INTO categories(household_id, id, name) VALUES
                ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000021', '=first-category'),
                ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000022', 'other-category');
            INSERT INTO merchant_aliases (household_id, alias_name, display_name)
            VALUES ('00000000-0000-0000-0000-000000000001', 'first-alias', 'first-merchant'),
                   ('00000000-0000-0000-0000-000000000002', 'other-alias', 'other-merchant');
            INSERT INTO purchases (id, household_id, occurred_at, merchant, status, review_status, created_by, allocation_rule_version)
            VALUES ('00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000001', '2026-05-02T00:00:00Z', 'first-alias', 'POSTED', 'confirmed', '00000000-0000-0000-0000-000000000010', 0),
                   ('00000000-0000-0000-0000-000000000032', '00000000-0000-0000-0000-000000000002', '2026-05-02T00:00:00Z', 'other-alias', 'POSTED', 'confirmed', '00000000-0000-0000-0000-000000000011', 0);
            INSERT INTO purchase_memo_revisions (household_id, purchase_id, revision, text, edited_by_member_id)
            SELECT household_id, id, 1, merchant || '-memo', created_by FROM purchases;
            INSERT INTO mcp_purchase_correction_proposals (id, household_id, purchase_id, proposed_by, base_revision, idempotency_key, reason, previous, proposed)
            VALUES ('00000000-0000-0000-0000-000000000041', '00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000010', 1, 'private-idempotency', 'exported-proposal', '{}', '{}'),
                   ('00000000-0000-0000-0000-000000000042', '00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000010', 1, 'preview-idempotency', 'private-preview', '{}', jsonb_build_object('webPatch', '{}'::jsonb));",
        ).await.unwrap();
        drop(conn);
        let first = Uuid::from_u128(1);
        let denied =
            download_snapshot(pool.clone(), first, Uuid::from_u128(0x11), Format::Json).await;
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);
        let other_household = download_snapshot(
            pool.clone(),
            Uuid::from_u128(2),
            Uuid::from_u128(0x10),
            Format::Csv,
        )
        .await;
        assert_eq!(other_household.status(), StatusCode::NOT_FOUND);
        static TEST_SLOTS: Semaphore = Semaphore::const_new(1);
        let receive_slot = || async {
            tokio::time::timeout(std::time::Duration::from_secs(5), TEST_SLOTS.acquire())
                .await
                .unwrap()
                .unwrap()
        };
        let disconnected = download_snapshot_with_slot(
            pool.clone(),
            first,
            Uuid::from_u128(0x10),
            Format::Json,
            receive_slot().await,
        )
        .await;
        assert_eq!(disconnected.status(), StatusCode::OK);
        assert!(TEST_SLOTS.try_acquire().is_err());
        drop(disconnected);
        let authorized = download_snapshot_with_slot(
            pool.clone(),
            first,
            Uuid::from_u128(0x10),
            Format::Json,
            receive_slot().await,
        )
        .await;
        assert_eq!(authorized.status(), StatusCode::OK);
        assert_eq!(
            authorized.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let json = to_bytes(authorized.into_body(), 65_536).await.unwrap();
        let data: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(data["datasets"]["categories"][0]["name"], "=first-category");
        assert_eq!(data["datasets"]["categories"].as_array().unwrap().len(), 1);
        assert_eq!(
            data["datasets"]["household_members"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let datasets = &data["datasets"];
        assert_eq!(
            datasets["merchant_aliases"][0]["display_name"],
            "first-merchant"
        );
        assert_eq!(
            datasets["purchase_memo_revisions"][0]["text"],
            "first-alias-memo"
        );
        assert_eq!(
            datasets["mcp_purchase_correction_proposals"][0]["reason"],
            "exported-proposal"
        );
        let payload = String::from_utf8(json.to_vec()).unwrap();
        for excluded in ["other-alias", "private-idempotency", "private-preview"] {
            assert!(!payload.contains(excluded), "{excluded}");
        }
        assert!(!payload.contains("private-oidc-id"));
        assert!(!payload.contains("other-category"));

        let authorized_csv = download_snapshot_with_slot(
            pool,
            first,
            Uuid::from_u128(0x10),
            Format::Csv,
            receive_slot().await,
        )
        .await;
        assert_eq!(authorized_csv.status(), StatusCode::OK);
        assert_eq!(
            authorized_csv.headers()[header::CONTENT_TYPE],
            "text/csv; charset=utf-8"
        );
        let csv = to_bytes(authorized_csv.into_body(), 65_536).await.unwrap();
        let mut reader = csv::Reader::from_reader(csv.as_ref());
        let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert!(rows.iter().any(|row| {
            row.get(0) == Some("purchase_memo_revisions")
                && row
                    .get(5)
                    .is_some_and(|json| json.contains("first-alias-memo"))
        }));
        let categories = rows
            .iter()
            .filter(|row| row.get(0) == Some("categories"))
            .collect::<Vec<_>>();
        assert_eq!(categories.len(), 1);
        let category = categories[0];
        assert_eq!(&category[3], "'=first-category");
        let raw: Value = serde_json::from_str(&category[5]).unwrap();
        assert_eq!(raw["name"], "=first-category");
        postgres.terminate().await.unwrap();
    }

    #[test]
    fn csv_keeps_original_json_but_never_treats_record_labels_as_formulas() {
        let row = serde_json::json!({
            "id": "abc", "merchant": " \t=SUM(1,2)\n\"a\"", "amount_yen": -200,
        });
        let text = csv_record("purchases", &row).unwrap();
        let decoded = csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(text.as_slice())
            .records()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(&decoded[3], "' \t=SUM(1,2)\n\"a\"");
        assert_eq!(&decoded[4], "-200");
        assert_eq!(serde_json::from_str::<Value>(&decoded[5]).unwrap(), row);
    }
}
