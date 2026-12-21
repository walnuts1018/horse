use chrono::{DateTime, Utc};
use cross_context_application::settlement_workflow::{
    ActivityKind, ActivityPosition, ActivitySource, SettlementActivityFailure,
    SettlementActivityPage, SettlementActivityQuery, SettlementActivityRow,
};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{Array, BigInt, Bool, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::PgPool;
use household_postgres::household_access::active_member_role_in_snapshot;
use uuid::Uuid;

const ACTIVITY_SQL: &str = r#"
WITH activity (id, source, kind, occurred_at, amount_yen, from_member_id, to_member_id,
               description, cancelled, revision, editable, affects_settlement) AS (
    SELECT id, 'deposit', 'SHARED_DEPOSIT', occurred_at, amount_yen, member_id, NULL::uuid,
           description, state = 'cancelled', revision, state = 'active', state = 'active'
    FROM current_shared_deposits
    WHERE household_id = $1
    UNION ALL
    SELECT entry.id, 'legacy_funding', 'SHARED_DEPOSIT', entry.occurred_at, entry.amount_yen,
           entry.from_member_id, NULL::uuid, entry.description, false, 1, false, true
    FROM ledger_entries entry
    JOIN pools pool ON pool.household_id = entry.household_id AND pool.id = entry.pool_id
    WHERE entry.household_id = $1 AND entry.source_kind = 'FUNDING'
      AND entry.from_member_id IS NOT NULL AND pool.kind = 'SHARED'
    UNION ALL
    SELECT id, 'transfer', CASE kind WHEN 'ADVANCE' THEN 'SETTLEMENT_TRANSFER' ELSE kind END,
           occurred_at, amount_yen, from_member_id, to_member_id, description, state = 'cancelled',
           revision, editable AND state = 'active',
           state = 'active' AND kind = 'ADVANCE' AND settlement_treatment = 'normal'
    FROM current_financial_transfers
    WHERE household_id = $1 AND review_status = $8
    UNION ALL
    SELECT transfer.id, 'transfer', transfer.kind, journal.occurred_at, transfer.amount_yen,
           transfer.from_member_id, transfer.to_member_id, transfer.description, false, 1, false, false
    FROM transfers transfer
    JOIN journals journal ON journal.household_id = transfer.household_id AND journal.id = transfer.journal_id
    WHERE transfer.household_id = $1 AND transfer.review_status = $8
      AND transfer.kind = 'LOAN'
), page AS (
    SELECT * FROM activity
    WHERE (cardinality($2) = 0 OR kind = ANY($2))
      AND ($3 IS NULL OR from_member_id = $3 OR to_member_id = $3)
      AND ($4 OR NOT cancelled)
      AND ($5 IS NULL OR (occurred_at, id, source) < ($5, $6, $7))
      AND ($10 IS NULL OR from_member_id = $10)
      AND ($11 IS NULL OR to_member_id = $11)
      AND ($12 IS NULL OR occurred_at >= $12)
      AND ($13 IS NULL OR occurred_at < $13)
      AND ($14 IS NULL OR amount_yen = $14)
      AND ($15 IS NULL OR cancelled = $15)
    ORDER BY occurred_at DESC, id DESC, source DESC
    LIMIT $9
)
SELECT page.*, sender.display_name AS from_member_name, recipient.display_name AS to_member_name
FROM page
JOIN members sender ON sender.id = page.from_member_id
LEFT JOIN members recipient ON recipient.id = page.to_member_id
ORDER BY occurred_at DESC, id DESC, source DESC
"#;

#[derive(QueryableByName)]
struct RawActivityRow {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = Text)]
    source: String,
    #[diesel(sql_type = Text)]
    kind: String,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
    #[diesel(sql_type = SqlUuid)]
    from_member_id: Uuid,
    #[diesel(sql_type = Text)]
    from_member_name: String,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    to_member_id: Option<Uuid>,
    #[diesel(sql_type = Nullable<Text>)]
    to_member_name: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    description: Option<String>,
    #[diesel(sql_type = Bool)]
    cancelled: bool,
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Bool)]
    editable: bool,
    #[diesel(sql_type = Bool)]
    affects_settlement: bool,
}

type Failure = SettlementActivityFailure;

impl TryFrom<RawActivityRow> for SettlementActivityRow {
    type Error = Failure;

    fn try_from(row: RawActivityRow) -> Result<Self, Self::Error> {
        Ok(Self {
            position: ActivityPosition {
                occurred_at: row.occurred_at,
                id: row.id,
                source: ActivitySource::from_key(&row.source).ok_or_else(|| {
                    Failure::Infrastructure("invalid settlement activity source".to_owned())
                })?,
            },
            kind: ActivityKind::from_key(&row.kind).ok_or_else(|| {
                Failure::Infrastructure("invalid settlement activity kind".to_owned())
            })?,
            amount_yen: row.amount_yen,
            from_member_id: row.from_member_id,
            from_member_name: row.from_member_name,
            to_member_id: row.to_member_id,
            to_member_name: row.to_member_name,
            description: row.description,
            cancelled: row.cancelled,
            revision: row.revision,
            editable: row.editable,
            affects_settlement: row.affects_settlement,
        })
    }
}

pub async fn load(
    pool: &PgPool,
    query: SettlementActivityQuery,
) -> Result<SettlementActivityPage, Failure> {
    if !(1..=100).contains(&query.first)
        || query
            .filters
            .from
            .zip(query.filters.before)
            .is_some_and(|(from, before)| from >= before)
        || query
            .filters
            .amount_yen
            .is_some_and(|amount| !(1..=bookkeeping_domain::MAX_YEN).contains(&amount))
    {
        return Err(Failure::InvalidInput);
    }
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| Failure::Infrastructure(error.to_string()))?;
    let mut rows = pooled
        .build_transaction()
        .repeatable_read()
        .read_only()
        .run(async move |conn| {
            let role =
                active_member_role_in_snapshot(conn, query.household_id, query.actor_id).await?;
            if authorize(role.as_deref(), Operation::FinancialData).is_err() {
                return Ok::<_, diesel::result::Error>(None);
            }
            let kinds: Vec<_> = query.kinds.into_iter().map(ActivityKind::key).collect();
            let rows = sql_query(ACTIVITY_SQL)
                .bind::<SqlUuid, _>(query.household_id)
                .bind::<Array<Text>, _>(kinds)
                .bind::<Nullable<SqlUuid>, _>(query.member_id)
                .bind::<Bool, _>(query.include_cancelled)
                .bind::<Nullable<Timestamptz>, _>(query.after.map(|position| position.occurred_at))
                .bind::<Nullable<SqlUuid>, _>(query.after.map(|position| position.id))
                .bind::<Nullable<Text>, _>(query.after.map(|position| position.source.key()))
                .bind::<Text, _>(bookkeeping_domain::review::ReviewStatus::Confirmed.as_str())
                .bind::<BigInt, _>(i64::from(query.first) + 1)
                .bind::<Nullable<SqlUuid>, _>(query.filters.from_member_id)
                .bind::<Nullable<SqlUuid>, _>(query.filters.to_member_id)
                .bind::<Nullable<Timestamptz>, _>(query.filters.from)
                .bind::<Nullable<Timestamptz>, _>(query.filters.before)
                .bind::<Nullable<BigInt>, _>(query.filters.amount_yen)
                .bind::<Nullable<Bool>, _>(query.filters.cancelled)
                .load::<RawActivityRow>(conn)
                .await?;
            Ok(Some(rows))
        })
        .await
        .map_err(|error| Failure::Infrastructure(error.to_string()))?
        .ok_or(Failure::NotFound)?;
    let first = usize::from(query.first);
    let has_next_page = rows.len() > first;
    rows.truncate(first);
    Ok(SettlementActivityPage {
        rows: rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?,
        has_next_page,
    })
}
