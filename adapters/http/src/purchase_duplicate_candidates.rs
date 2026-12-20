use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Date, Jsonb, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_graphql_api::node_id::{NodeKind, encode};
use horse_postgres_common::AsyncPgConnection;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    ApiState, SessionPrincipal, decode_relay_uuid, require_household_member, with_no_store,
};

#[derive(QueryableByName)]
struct ResultJson {
    #[diesel(sql_type = Jsonb)]
    payload: Value,
}

#[derive(Clone, Copy)]
pub(crate) enum Invalid {
    Merchant,
    Amount,
}

pub(crate) struct Search<'a> {
    date: NaiveDate,
    amount_yen: i64,
    merchant: &'a str,
    limit: i64,
}

impl<'a> Search<'a> {
    pub(crate) fn new(
        date: NaiveDate,
        amount_yen: i64,
        merchant: &'a str,
        limit: i64,
    ) -> Result<Self, Invalid> {
        let merchant = merchant.trim();
        if merchant.is_empty() || merchant.chars().count() > 200 {
            return Err(Invalid::Merchant);
        }
        if !(0..=bookkeeping_domain::MAX_YEN).contains(&amount_yen) {
            return Err(Invalid::Amount);
        }
        Ok(Self {
            date,
            amount_yen,
            merchant,
            limit,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    date: NaiveDate,
    amount_yen: i64,
    merchant: String,
}

pub(super) async fn web(
    State(state): State<ApiState>,
    Path(household): Path<String>,
    SessionPrincipal(actor): SessionPrincipal,
    Json(request): Json<Request>,
) -> Response {
    with_no_store(web_response(&state.pool, &household, actor.member_id, request).await)
}

pub(super) async fn web_response(
    pool: &horse_postgres_common::PgPool,
    household: &str,
    actor_id: Uuid,
    request: Request,
) -> Response {
    let Some(household_id) = decode_relay_uuid(household, "Household") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let input = match Search::new(request.date, request.amount_yen, &request.merchant, 25) {
        Ok(input) => input,
        Err(error) => {
            let message = match error {
                Invalid::Merchant => "店名を1〜200文字で入力してください。",
                Invalid::Amount => "金額は登録可能な範囲で入力してください。",
            };
            return (StatusCode::BAD_REQUEST, Json(json!({"message": message}))).into_response();
        }
    };
    let Ok(mut conn) = pool.get().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if let Err(response) = require_household_member(&mut conn, household_id, actor_id).await {
        return response;
    }
    match execute(&mut conn, household_id, actor_id, input).await {
        Ok(candidates) => Json(candidates).into_response(),
        Err(error) => {
            tracing::warn!(%error, "Unable to read purchase duplicate candidates");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

// 日付と金額の近さはスコアにしか使っておらず、全購入・全観測をスコアリングしていた。
// 明細の計上日は購入日から最大1か月程度ずれ、金額も手数料程度の差はあり得るため、
// その範囲を先にWHERE句で絞り、インデックスで候補を減らしてからスコアを計算する。
pub(crate) async fn execute(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
    query: Search<'_>,
) -> Result<Value, diesel::result::Error> {
    sql_query(
        r"
        WITH allowed AS (
            SELECT 1 FROM household_members
            WHERE household_id = $1 AND member_id = $2 AND left_at IS NULL
        ), windows AS (
            SELECT ($3::date - 31)::timestamp AT TIME ZONE 'Asia/Tokyo' AS occurred_from,
                   ($3::date + 32)::timestamp AT TIME ZONE 'Asia/Tokyo' AS occurred_to,
                   GREATEST(1000::bigint, $4 / 10) AS amount_tolerance
        ), candidates AS (
            SELECT 'purchase'::text AS kind, p.id, p.occurred_at, p.merchant, p.review_status,
                   pa.amount_yen, NULL::uuid AS document_id, NULL::text AS source_reference
            FROM purchases p
            CROSS JOIN windows w
            LEFT JOIN LATERAL (
                SELECT sum(amount_yen) AS amount_yen
                FROM active_purchase_items
                WHERE household_id = $1 AND purchase_id = p.id
            ) pa ON true
            WHERE p.household_id = $1 AND EXISTS (SELECT 1 FROM allowed)
              AND p.review_status NOT IN ('rejected', 'deleted')
              AND (pa.amount_yen IS NOT NULL OR NOT EXISTS (
                  SELECT 1 FROM recorded_purchase_adjustments a
                  WHERE a.purchase_id = p.id AND a.cancelled_item_id IS NOT NULL
              ))
              AND p.occurred_at >= w.occurred_from AND p.occurred_at < w.occurred_to
              AND (pa.amount_yen IS NULL OR abs(pa.amount_yen - $4) <= w.amount_tolerance)
            UNION ALL
            SELECT 'observation', o.id, o.occurred_at, o.merchant, NULL, o.amount_yen, o.source_document_id, o.source_reference
            FROM source_observations o
            CROSS JOIN windows w
            WHERE o.household_id = $1 AND o.currency_code = 'JPY' AND EXISTS (SELECT 1 FROM allowed)
              AND (o.occurred_at IS NULL
                   OR (o.occurred_at >= w.occurred_from AND o.occurred_at < w.occurred_to))
              AND (o.amount_yen IS NULL OR abs(o.amount_yen - $4) <= w.amount_tolerance)
        ), compared AS (
            SELECT candidates.*, (occurred_at AT TIME ZONE 'Asia/Tokyo')::date - $3 AS date_difference_days,
                   amount_yen - $4 AS amount_difference_yen,
                   CASE
                       WHEN normalized.candidate = '' THEN NULL
                       WHEN normalized.candidate = normalized.requested THEN 1.0
                       WHEN strpos(normalized.candidate, normalized.requested) > 0
                         OR strpos(normalized.requested, normalized.candidate) > 0
                         THEN 0.5
                       ELSE 0.0
                   END AS merchant_similarity
            FROM candidates
            CROSS JOIN LATERAL (
                SELECT lower(regexp_replace(trim(candidates.merchant), '\s+', ' ', 'g')) AS candidate,
                       lower(regexp_replace(trim($5), '\s+', ' ', 'g')) AS requested
            ) normalized
        ), ranked AS (
            SELECT compared.*,
                   COALESCE(merchant_similarity, 0)
                     + COALESCE(1.0 / (1 + abs(date_difference_days::numeric)), 0)
                     + COALESCE(1.0 / (1 + abs(amount_difference_yen) / 100), 0) AS score
            FROM compared
            ORDER BY score DESC, kind, id LIMIT $6
        )
        SELECT COALESCE(jsonb_agg(
            jsonb_build_object(
                'kind', r.kind, 'uuid', r.id, 'occurred_at', r.occurred_at, 'merchant', r.merchant,
                'amount_yen', r.amount_yen, 'review_status', r.review_status, 'document_uuid', r.document_id,
                'source_reference', r.source_reference, 'date_difference_days', r.date_difference_days,
                'amount_difference_yen', r.amount_difference_yen, 'merchant_similarity', r.merchant_similarity,
                'item_count', COALESCE(i.count, 0), 'items', COALESCE(i.payload, '[]'::jsonb),
                'evidence_count', COALESCE(e.count, 0), 'evidence', COALESCE(e.payload, '[]'::jsonb)
            ) ORDER BY r.score DESC, r.kind, r.id
        ), '[]'::jsonb) AS payload
        FROM ranked r
        LEFT JOIN LATERAL (
            SELECT max(total_count) AS count, jsonb_agg(to_jsonb(i) - 'total_count' ORDER BY i.id) AS payload
            FROM (
                SELECT id, name, amount_yen, count(*) OVER () AS total_count
                FROM active_purchase_items WHERE r.kind = 'purchase' AND household_id = $1 AND purchase_id = r.id
                ORDER BY id LIMIT 50
            ) i
        ) i ON true
        LEFT JOIN LATERAL (
            SELECT max(total_count) AS count, jsonb_agg(to_jsonb(e) - 'total_count'
                ORDER BY e.document_uuid, e.source_reference, e.link_kind, e.item_uuid) AS payload
            FROM (
                SELECT *, count(*) OVER () AS total_count FROM (
                    SELECT e.source_document_id AS document_uuid, e.source_reference,
                           e.observation_id AS observation_uuid, e.purchase_id AS purchase_uuid,
                           e.item_id AS item_uuid, 'evidence'::text AS link_kind, sd.source_kind,
                           o.merchant AS observation_merchant, o.occurred_at AS observation_occurred_at,
                           o.amount_yen AS observation_amount_yen
                    FROM evidence_links e
                    JOIN source_documents sd ON sd.household_id = e.household_id AND sd.id = e.source_document_id
                    LEFT JOIN source_observations o ON o.household_id = e.household_id AND o.id = e.observation_id
                    WHERE e.household_id = $1 AND (
                        (r.kind = 'purchase' AND e.purchase_id = r.id) OR
                        (r.kind = 'observation' AND e.observation_id = r.id)
                    )
                    UNION ALL
                    SELECT c.source_document_id, c.source_reference, c.observation_id, c.purchase_id, NULL,
                           'confirmed_match', sd.source_kind, o.merchant, o.occurred_at, o.amount_yen
                    FROM source_confirmations c
                    JOIN source_documents sd ON sd.household_id = c.household_id AND sd.id = c.source_document_id
                    LEFT JOIN source_observations o ON o.household_id = c.household_id AND o.id = c.observation_id
                    WHERE c.household_id = $1 AND c.status = 'confirmed' AND (
                        (r.kind = 'purchase' AND c.purchase_id = r.id) OR
                        (r.kind = 'observation' AND c.source_document_id = r.document_id AND c.source_reference = r.source_reference)
                    )
                ) links ORDER BY document_uuid, source_reference, link_kind, item_uuid LIMIT 50
            ) e
        ) e ON true
        ",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(actor_id)
    .bind::<Date, _>(query.date)
    .bind::<BigInt, _>(query.amount_yen)
    .bind::<Text, _>(query.merchant)
    .bind::<BigInt, _>(query.limit)
    .get_result::<ResultJson>(conn)
    .await
    .map(|row| {
        let mut candidates = row.payload;
        if let Some(rows) = candidates.as_array_mut() {
            for row in rows {
                if row.get("kind").and_then(Value::as_str) == Some("purchase") {
                    add_purchase_id(row, "uuid");
                }
                if let Some(evidence) = row.get_mut("evidence").and_then(Value::as_array_mut) {
                    for link in evidence {
                        add_purchase_id(link, "purchase_uuid");
                    }
                }
            }
        }
        json!({ "candidates": candidates })
    })
}

pub(crate) fn add_purchase_id(row: &mut Value, uuid_field: &str) {
    if let Some(id) = row
        .get(uuid_field)
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
    {
        row["purchase_id"] = Value::String(encode(NodeKind::Purchase, id).to_string());
    }
}
