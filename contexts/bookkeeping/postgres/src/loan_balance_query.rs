use std::collections::HashMap;

use chrono::{DateTime, Utc};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, QueryDsl, QueryableByName, sql_query,
    sql_types::{Array, BigInt, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use crate::{PgPool, schema::public};

#[derive(QueryableByName)]
struct ActiveRepaymentTotal {
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    loan_id: Uuid,
    #[diesel(sql_type = BigInt)]
    repaid_yen: i64,
}

pub async fn active_repayment_totals(
    conn: &mut diesel_async::AsyncPgConnection,
    household_ids: &[Uuid],
    loan_ids: &[Uuid],
) -> Result<HashMap<(Uuid, Uuid), i64>, diesel::result::Error> {
    if household_ids.is_empty() || loan_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let totals = sql_query(
        "SELECT household_id, loan_id, SUM(amount_yen)::bigint AS repaid_yen
         FROM current_financial_transfers
         WHERE household_id = ANY($1) AND loan_id = ANY($2)
           AND original_kind = 'REPAYMENT' AND state = 'active'
         GROUP BY household_id, loan_id",
    )
    .bind::<Array<SqlUuid>, _>(household_ids)
    .bind::<Array<SqlUuid>, _>(loan_ids)
    .load::<ActiveRepaymentTotal>(conn)
    .await?;
    Ok(totals
        .into_iter()
        .map(|total| ((total.household_id, total.loan_id), total.repaid_yen))
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoanBalanceRow {
    pub id: Uuid,
    pub lender_member_id: Uuid,
    pub borrower_member_id: Uuid,
    pub principal_yen: i64,
    pub repaid_yen: i64,
    pub balance_yen: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug)]
pub enum LoanBalanceQueryError {
    Pool(String),
    Database(diesel::result::Error),
    InvalidBalance,
}

impl From<diesel::result::Error> for LoanBalanceQueryError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn list(
    pool: &PgPool,
    household_id: Uuid,
) -> Result<Vec<LoanBalanceRow>, LoanBalanceQueryError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|error| LoanBalanceQueryError::Pool(error.to_string()))?;
    conn.build_transaction()
        .repeatable_read()
        .read_only()
        .run(async |conn| {
            use public::{ledger_entries, transfers};

            let loans = transfers::table
                .inner_join(
                    ledger_entries::table.on(ledger_entries::source_id.eq(transfers::id).and(
                        ledger_entries::source_kind
                            .eq(bookkeeping_domain::JournalSourceKind::Transfer.as_str()),
                    )),
                )
                .filter(transfers::household_id.eq(household_id))
                .filter(transfers::kind.eq("LOAN"))
                .filter(ledger_entries::household_id.eq(household_id))
                .order((ledger_entries::created_at.desc(), transfers::id.asc()))
                .select((
                    transfers::id,
                    transfers::from_member_id,
                    transfers::to_member_id,
                    transfers::amount_yen,
                    ledger_entries::created_at,
                ))
                .load::<(Uuid, Uuid, Uuid, i64, DateTime<Utc>)>(&mut *conn)
                .await?;
            let ids = loans.iter().map(|loan| loan.0).collect::<Vec<_>>();
            let repaid_by_loan = active_repayment_totals(conn, &[household_id], &ids).await?;
            loans
                .into_iter()
                .map(
                    |(id, lender_member_id, borrower_member_id, principal_yen, created_at)| {
                        let repaid_yen = repaid_by_loan
                            .get(&(household_id, id))
                            .copied()
                            .unwrap_or_default();
                        let balance_yen = principal_yen
                            .checked_sub(repaid_yen)
                            .filter(|balance| {
                                principal_yen >= 0 && repaid_yen >= 0 && *balance >= 0
                            })
                            .ok_or(LoanBalanceQueryError::InvalidBalance)?;
                        Ok(LoanBalanceRow {
                            id,
                            lender_member_id,
                            borrower_member_id,
                            principal_yen,
                            repaid_yen,
                            balance_yen,
                            created_at,
                        })
                    },
                )
                .collect()
        })
        .await
}
