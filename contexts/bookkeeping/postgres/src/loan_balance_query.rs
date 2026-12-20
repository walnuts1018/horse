use chrono::{DateTime, Utc};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, QueryDsl, QueryableByName, sql_query,
    sql_types::{Array, BigInt, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use crate::{PgPool, schema::public};

#[derive(QueryableByName)]
pub(crate) struct ActiveRepayment {
    #[diesel(sql_type = SqlUuid)]
    pub loan_id: Uuid,
    #[diesel(sql_type = BigInt)]
    pub amount_yen: i64,
}

pub(crate) async fn active_repayments(
    conn: &mut diesel_async::AsyncPgConnection,
    household: Uuid,
    loan_ids: &[Uuid],
) -> Result<Vec<ActiveRepayment>, diesel::result::Error> {
    if loan_ids.is_empty() {
        return Ok(Vec::new());
    }
    sql_query(
        "SELECT loan_id, amount_yen FROM current_financial_transfers
         WHERE household_id = $1 AND loan_id = ANY($2)
           AND original_kind = 'REPAYMENT' AND state = 'active'",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<Array<SqlUuid>, _>(loan_ids)
    .load(conn)
    .await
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
            let repayments = active_repayments(conn, household_id, &ids).await?;
            let mut repaid_by_loan = std::collections::BTreeMap::<Uuid, i64>::new();
            for repayment in repayments {
                let total = repaid_by_loan.entry(repayment.loan_id).or_default();
                *total = total
                    .checked_add(repayment.amount_yen)
                    .ok_or(LoanBalanceQueryError::InvalidBalance)?;
            }
            loans
                .into_iter()
                .map(
                    |(id, lender_member_id, borrower_member_id, principal_yen, created_at)| {
                        let repaid_yen = repaid_by_loan.get(&id).copied().unwrap_or_default();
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
