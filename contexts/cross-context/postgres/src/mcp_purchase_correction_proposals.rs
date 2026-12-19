use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, QueryableByName, sql_query,
    sql_types::{BigInt, Jsonb, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{PgPool, TransactionError, with_serializable_transaction};
use serde_json::Value;
use uuid::Uuid;

use crate::schema::public::{categories, purchase_items, purchases};

pub struct CorrectionProposalInput {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub purchase_id: Uuid,
    pub expected_revision: i64,
    pub idempotency_key: String,
    pub reason: String,
    pub proposed: Value,
    pub member_ids: Vec<Uuid>,
    pub category_ids: Vec<Uuid>,
    pub item_ids: Vec<Uuid>,
}

#[derive(Debug)]
pub enum CorrectionProposalError {
    NotFound,
    InvalidReference,
    Conflict,
    Persistence,
}

#[derive(QueryableByName)]
struct Saved {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    base_revision: i64,
    #[diesel(sql_type = Text)]
    reason: String,
    #[diesel(sql_type = Jsonb)]
    proposed: Value,
}

#[derive(QueryableByName)]
struct Snapshot {
    #[diesel(sql_type = Jsonb)]
    previous: Value,
}

pub async fn record(
    pool: &PgPool,
    input: CorrectionProposalInput,
) -> Result<Uuid, CorrectionProposalError> {
    let result = with_serializable_transaction(pool, move |conn| Box::pin(async move {
        let not_found = || TransactionError::Workflow(CorrectionProposalError::NotFound);
        let invalid = || TransactionError::Workflow(CorrectionProposalError::InvalidReference);
        let conflict = || TransactionError::Workflow(CorrectionProposalError::Conflict);
        if !household_postgres::household_access::lock_household_for_share(conn, input.household_id).await? {
            return Err(not_found());
        }
        let role = household_postgres::household_access::active_member_role(conn, input.household_id, input.actor_id).await?;
        authorize(role.as_deref(), Operation::FinancialData).map_err(|_| not_found())?;
        let existing = sql_query(
            "SELECT id, purchase_id, base_revision, reason, proposed
             FROM mcp_purchase_correction_proposals
             WHERE household_id = $1 AND proposed_by = $2 AND idempotency_key = $3",
        )
        .bind::<SqlUuid, _>(input.household_id)
        .bind::<SqlUuid, _>(input.actor_id)
        .bind::<Text, _>(&input.idempotency_key)
        .get_result::<Saved>(conn).await.optional()?;
        if let Some(existing) = existing {
            return if existing.purchase_id == input.purchase_id
                && existing.base_revision == input.expected_revision
                && existing.reason == input.reason && existing.proposed == input.proposed
            {
                Ok(existing.id)
            } else { Err(conflict()) };
        }
        let (review_status, revision) = purchases::table
            .filter(purchases::household_id.eq(input.household_id))
            .filter(purchases::id.eq(input.purchase_id))
            .for_share()
            .select((purchases::review_status, purchases::revision))
            .first::<(String, i64)>(conn).await.optional()?.ok_or_else(not_found)?;
        if review_status != "confirmed" || revision != input.expected_revision {
            return Err(conflict());
        }
        let active = household_postgres::household_access::member_ids_for_household(
            conn, input.household_id, &input.member_ids, true, false,
        ).await?;
        if active.len() != input.member_ids.len() {
            return Err(invalid());
        }
        let category_count = categories::table
            .filter(categories::household_id.eq(input.household_id))
            .filter(categories::id.eq_any(&input.category_ids))
            .count().get_result::<i64>(conn).await?;
        let item_count = purchase_items::table
            .filter(purchase_items::household_id.eq(input.household_id))
            .filter(purchase_items::purchase_id.eq(input.purchase_id))
            .filter(purchase_items::id.eq_any(&input.item_ids))
            .count().get_result::<i64>(conn).await?;
        if usize::try_from(category_count).ok() != Some(input.category_ids.len())
            || usize::try_from(item_count).ok() != Some(input.item_ids.len())
        {
            return Err(invalid());
        }
        // 訂正案を読み返したときに元の版が変わっている場合も比較できるよう、提示時の値を別に保存する。
        let snapshot = sql_query(
            r"
            SELECT jsonb_build_object(
                'merchant', p.merchant, 'occurred_at', p.occurred_at, 'date_precision', p.date_precision,
                'recorded_adjustments', COALESCE((
                    SELECT jsonb_agg(jsonb_build_object('id', a.id, 'occurred_at', a.occurred_at,
                        'amount_delta_yen', a.amount_delta_yen, 'reason', a.reason)
                        ORDER BY a.occurred_at, a.id)
                    FROM recorded_purchase_adjustments a
                    WHERE a.household_id = p.household_id AND a.purchase_id = p.id
                ), '[]'::jsonb),
                'payer', CASE WHEN payer.kind IS NOT NULL THEN
                    jsonb_build_object('kind', payer.kind, 'member_id', payer.member_id) ELSE NULL END,
                'items', COALESCE((
                    SELECT jsonb_agg(jsonb_build_object(
                        'item_id', i.id, 'name', i.name, 'amount_yen', i.amount_yen, 'category_id', i.category_id,
                        'member_allocations', COALESCE((
                            SELECT jsonb_agg(jsonb_build_object('member_id', a.member_id, 'weight', a.weight,
                                                               'amount_yen', a.amount_yen) ORDER BY a.member_id)
                            FROM purchase_item_member_allocations a
                            WHERE a.household_id = i.household_id AND a.purchase_id = i.purchase_id AND a.item_id = i.id
                        ), '[]'::jsonb)
                    ) ORDER BY i.created_at, i.id)
                    FROM purchase_items i WHERE i.household_id = p.household_id AND i.purchase_id = p.id
                ), '[]'::jsonb)
            ) AS previous
            FROM purchases p LEFT JOIN purchase_payers payer
              ON payer.household_id = p.household_id AND payer.purchase_id = p.id
            WHERE p.household_id = $1 AND p.id = $2
            ",
        )
        .bind::<SqlUuid, _>(input.household_id)
        .bind::<SqlUuid, _>(input.purchase_id)
        .get_result::<Snapshot>(conn).await?.previous;
        let id = Uuid::now_v7();
        sql_query(
            "INSERT INTO mcp_purchase_correction_proposals
             (id, household_id, purchase_id, proposed_by, base_revision, idempotency_key, reason, previous, proposed)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind::<SqlUuid, _>(id)
        .bind::<SqlUuid, _>(input.household_id)
        .bind::<SqlUuid, _>(input.purchase_id)
        .bind::<SqlUuid, _>(input.actor_id)
        .bind::<BigInt, _>(input.expected_revision)
        .bind::<Text, _>(input.idempotency_key)
        .bind::<Text, _>(input.reason)
        .bind::<Jsonb, _>(snapshot)
        .bind::<Jsonb, _>(input.proposed)
        .execute(conn).await?;
        Ok(id)
    })).await;
    match result {
        Ok(id) => Ok(id),
        Err(TransactionError::Workflow(error)) => Err(error),
        Err(TransactionError::Database(error))
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error)
                || horse_postgres_common::is_unique_violation(&error) =>
        {
            Err(CorrectionProposalError::Conflict)
        }
        _ => Err(CorrectionProposalError::Persistence),
    }
}
