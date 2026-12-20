use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use evidence_postgres::observation_ingestion::{self as storage, Error, Principal};
use horse_postgres_common::PgPool;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    ApiState, SessionPrincipal, decode_relay_uuid,
    mcp::observation_tools::{BatchArgs, MAX_BATCH_ROWS, RowArgs, SourceKind, SourcePeriod},
    require_household_member, with_no_store,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    preview: bool,
    source_kind: SourceKind,
    external_source: String,
    document_id: Option<Uuid>,
    input: Input,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    Rows { rows: Vec<RowArgs> },
    Delimited { text: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CsvRow {
    #[serde(alias = "明細ID")]
    external_line_id: String,
    #[serde(alias = "種類")]
    transaction_kind: String,
    #[serde(default, alias = "店名")]
    merchant: String,
    #[serde(alias = "日時")]
    occurred_at: Option<DateTime<Utc>>,
    #[serde(alias = "日付")]
    occurred_on: Option<String>,
    #[serde(alias = "対象期間の開始")]
    source_period_start: Option<String>,
    #[serde(alias = "対象期間の終了")]
    source_period_end: Option<String>,
    #[serde(alias = "金額")]
    amount_yen: Option<i64>,
    #[serde(alias = "注文ID")]
    external_order_id: Option<String>,
    #[serde(alias = "取引ID")]
    external_transaction_id: Option<String>,
    #[serde(alias = "カード末尾4桁")]
    card_last4: Option<String>,
    #[serde(alias = "メモ")]
    description: Option<String>,
}

impl CsvRow {
    fn into_row(self) -> Result<RowArgs, &'static str> {
        let source_period = match (self.source_period_start, self.source_period_end) {
            (Some(start), Some(end)) => Some(SourcePeriod {
                start: csv_date(&start)?,
                end: csv_date(&end)?,
            }),
            (None, None) => None,
            _ => return Err("対象期間は開始日と終了日の両方を入力してください。"),
        };
        let transaction_kind = match self.transaction_kind.as_str() {
            "レシート購入" => "RECEIPT_PURCHASE".to_owned(),
            "カード購入" => "CARD_PURCHASE".to_owned(),
            "支払い" => "PURCHASE_PAYMENT".to_owned(),
            "返金" => "REFUND".to_owned(),
            _ => self.transaction_kind,
        };
        Ok(RowArgs {
            external_line_id: self.external_line_id,
            transaction_kind,
            merchant: self.merchant,
            occurred_at: self.occurred_at,
            occurred_on: self.occurred_on.as_deref().map(csv_date).transpose()?,
            source_period,
            amount_yen: self.amount_yen,
            external_order_id: self.external_order_id,
            external_transaction_id: self.external_transaction_id,
            card_last4: self.card_last4,
            description: self.description,
        })
    }
}

fn csv_date(text: &str) -> Result<NaiveDate, &'static str> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(text, "%Y/%m/%d"))
        .map_err(|_| "日付は年・月・日を入力してください。")
}

fn read_delimited(text: &str) -> Result<Vec<RowArgs>, String> {
    let delimiter = if text.lines().next().is_some_and(|line| line.contains('\t')) {
        b'\t'
    } else {
        b','
    };
    let mut csv = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for (index, record) in csv.deserialize::<CsvRow>().enumerate() {
        if index >= MAX_BATCH_ROWS {
            return Err(format!(
                "一度に登録できる明細は{MAX_BATCH_ROWS}件までです。"
            ));
        }
        let index = index + 2;
        let record = record.map_err(|_| {
            format!("{index}行目を読み込めません。列名と日付、金額の形式を確認してください。")
        })?;
        rows.push(
            record
                .into_row()
                .map_err(|error| format!("{index}行目: {error}"))?,
        );
    }
    if rows.is_empty() {
        return Err("登録する明細がありません。".into());
    }
    Ok(rows)
}

pub(super) async fn handle(
    State(state): State<ApiState>,
    Path(raw_household_id): Path<String>,
    SessionPrincipal(actor): SessionPrincipal,
    Json(request): Json<Request>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&raw_household_id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    let actor = Principal {
        household_id,
        member_id: actor.member_id,
        subject: &actor.subject,
    };
    with_no_store(register(&state.pool, actor, request).await)
}

fn invalid(message: impl Into<String>) -> Response {
    let message: String = message.into();
    (StatusCode::BAD_REQUEST, Json(json!({"error": message}))).into_response()
}

pub(super) async fn register(pool: &PgPool, actor: Principal<'_>, request: Request) -> Response {
    if request.preview {
        let Ok(mut conn) = pool.get().await else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        if let Err(response) =
            require_household_member(&mut conn, actor.household_id, actor.member_id).await
        {
            return response;
        }
    }
    let rows = match request.input {
        Input::Rows { rows } => rows,
        Input::Delimited { text } => match read_delimited(&text) {
            Ok(rows) => rows,
            Err(error) => return invalid(error),
        },
    };
    let args = BatchArgs {
        household_id: actor.household_id,
        document_id: request.document_id,
        source_kind: request.source_kind,
        external_source: request.external_source,
        agent_name: None,
        rows,
    };
    let Ok(batch) = args.storage() else {
        return invalid("明細IDの重複、日付や対象期間、金額、入力できる文字数を確認してください。");
    };
    if request.preview {
        let rows: Vec<_> = batch
            .rows
            .into_iter()
            .map(|row| {
                json!({
                    "externalLineId": row.external_line_id,
                    "transactionKind": row.transaction_kind,
                    "merchant": row.merchant,
                    "occurredAt": row.occurred_at,
                    "occurredOn": row.source_data["occurred_on"],
                    "amountYen": row.amount_yen,
                })
            })
            .collect();
        return Json(json!({"rows": rows})).into_response();
    }
    match storage::register_observations(pool, actor, batch).await {
        Ok(rows) => {
            let created = rows.iter().filter(|row| row["created"] == Value::Bool(true)).count();
            Json(json!({"created": created, "existing": rows.len() - created})).into_response()
        }
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => (
            StatusCode::CONFLICT,
            Json(json!({"error": "同じ明細IDで内容の異なる記録が見つかりました。今回の明細は登録されていません。"})),
        )
            .into_response(),
        Err(Error::Pool | Error::Database(_) | Error::Document(_) | Error::Metadata(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
