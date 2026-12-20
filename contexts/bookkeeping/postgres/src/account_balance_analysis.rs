use chrono::{DateTime, Utc};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl,
    result::Error as DieselError,
};
use diesel_async::RunQueryDsl;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

use bookkeeping_application::account_balance_analysis_query::{
    AccountBalanceAnalysis, AccountBalanceAnalysisQuery, AccountBalanceAnalysisQueryError,
    AccountBalanceChange,
};
use bookkeeping_domain::JournalSourceKind;

use crate::{PgPool, schema::public};

const OPENING_BALANCE_SOURCE_KIND: &str =
    bookkeeping_domain::JournalSourceKind::AccountOpeningBalance.as_str();

const PURCHASE_REJECTION_SOURCE_KIND: &str = JournalSourceKind::PurchaseReviewRejection.as_str();
const REPAYMENT_CANCELLATION_SOURCE_KIND: &str = JournalSourceKind::RepaymentCancellation.as_str();

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum JournalChangeOrder {
    Opening,
    Posted,
    Reversal,
}

// 取消仕訳は元の期に反映するため、UUIDの順序では元仕訳より先に残高へ加算されることがある。
// 同一時刻の残高計算とページ境界に同じ種別順位を使い、通常仕訳の後に取消を反映する。
fn change_sort_key(
    occurred_at: DateTime<Utc>,
    source_kind: &str,
    journal_id: Uuid,
) -> (DateTime<Utc>, JournalChangeOrder, Uuid) {
    let order = match source_kind {
        OPENING_BALANCE_SOURCE_KIND => JournalChangeOrder::Opening,
        PURCHASE_REJECTION_SOURCE_KIND | REPAYMENT_CANCELLATION_SOURCE_KIND => {
            JournalChangeOrder::Reversal
        }
        _ => JournalChangeOrder::Posted,
    };
    (occurred_at, order, journal_id)
}

#[derive(Debug)]
pub enum AccountBalanceAnalysisError {
    Pool(String),
    Database(DieselError),
    InvalidPeriod,
    InvalidPageSize,
    AccountNotFound,
    InvalidAccountKind(String),
    CursorNotFound,
    BalanceOverflow,
}

pub struct PostgresAccountBalanceAnalysisQuery {
    pool: PgPool,
}

impl PostgresAccountBalanceAnalysisQuery {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl AccountBalanceAnalysisQuery for PostgresAccountBalanceAnalysisQuery {
    fn query<'a>(
        &'a self,
        household_id: Uuid,
        account_id: Uuid,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        after: Option<Uuid>,
        page_size: usize,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<AccountBalanceAnalysis, AccountBalanceAnalysisQueryError>,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            account_balance_analysis_for_period(
                &self.pool,
                household_id,
                account_id,
                start,
                end,
                after,
                page_size,
            )
            .await
            .map_err(|error| match error {
                AccountBalanceAnalysisError::InvalidPeriod
                | AccountBalanceAnalysisError::InvalidPageSize
                | AccountBalanceAnalysisError::CursorNotFound => {
                    AccountBalanceAnalysisQueryError::InvalidInput
                }
                AccountBalanceAnalysisError::AccountNotFound => {
                    AccountBalanceAnalysisQueryError::AccountNotFound
                }
                AccountBalanceAnalysisError::BalanceOverflow => {
                    AccountBalanceAnalysisQueryError::BalanceOverflow
                }
                other => AccountBalanceAnalysisQueryError::Infrastructure(format!("{other:?}")),
            })
        })
    }
}

impl From<DieselError> for AccountBalanceAnalysisError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug)]
struct JournalChangeRow {
    journal_id: Uuid,
    source_kind: String,
    source_id: Uuid,
    occurred_at: DateTime<Utc>,
    amount_yen: i128,
}

pub async fn account_balance_analysis_for_period(
    pool: &PgPool,
    household_id: Uuid,
    account_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    after: Option<Uuid>,
    page_size: usize,
) -> Result<AccountBalanceAnalysis, AccountBalanceAnalysisError> {
    if start >= end {
        return Err(AccountBalanceAnalysisError::InvalidPeriod);
    }
    if page_size == 0 {
        return Err(AccountBalanceAnalysisError::InvalidPageSize);
    }

    use public::accounts::dsl as accounts;
    use public::journal_entries::dsl as entries;
    use public::journals::dsl as journals;

    let mut conn = pool
        .get()
        .await
        .map_err(|error| AccountBalanceAnalysisError::Pool(error.to_string()))?;
    let account = accounts::accounts
        .filter(accounts::household_id.eq(household_id))
        .filter(accounts::id.eq(account_id))
        .select((accounts::name, accounts::kind))
        .first::<(String, String)>(&mut *conn)
        .await
        .optional()?
        .ok_or(AccountBalanceAnalysisError::AccountNotFound)?;
    if !matches!(account.1.as_str(), "BANK" | "CASH" | "CARD" | "OTHER") {
        return Err(AccountBalanceAnalysisError::InvalidAccountKind(
            account.1.clone(),
        ));
    }

    let raw_changes = journals::journals
        .inner_join(
            entries::journal_entries.on(entries::journal_id
                .eq(journals::id)
                .and(entries::household_id.eq(journals::household_id))),
        )
        .filter(journals::household_id.eq(household_id))
        .filter(entries::account_id.eq(Some(account_id)))
        .filter(journals::occurred_at.lt(end))
        .select((
            journals::id,
            journals::source_kind,
            journals::source_id,
            journals::occurred_at,
            entries::debit_yen,
            entries::credit_yen,
        ))
        .load::<(Uuid, String, Uuid, DateTime<Utc>, i64, i64)>(&mut *conn)
        .await?
        .into_iter()
        .collect::<Vec<_>>();

    let mut grouped_changes = BTreeMap::<Uuid, JournalChangeRow>::new();
    for (journal_id, source_kind, source_id, occurred_at, debit_yen, credit_yen) in raw_changes {
        let amount_yen = signed_amount(&account.1, debit_yen, credit_yen)?;
        match grouped_changes.get_mut(&journal_id) {
            Some(change) => {
                change.amount_yen += i128::from(amount_yen);
            }
            None => {
                grouped_changes.insert(
                    journal_id,
                    JournalChangeRow {
                        journal_id,
                        source_kind,
                        source_id,
                        occurred_at,
                        amount_yen: i128::from(amount_yen),
                    },
                );
            }
        }
    }

    let opening_at = grouped_changes
        .values()
        .filter(|row| row.source_kind == OPENING_BALANCE_SOURCE_KIND && row.source_id == account_id)
        .map(|row| row.occurred_at)
        .min();
    let mut changes = Vec::with_capacity(grouped_changes.len());
    for (_, row) in grouped_changes {
        if opening_at
            .as_ref()
            .is_some_and(|opened_at| row.occurred_at < *opened_at)
        {
            continue;
        }
        let amount_yen = i64::try_from(row.amount_yen)
            .map_err(|_| AccountBalanceAnalysisError::BalanceOverflow)?;
        changes.push((row, amount_yen));
    }
    changes
        .sort_by_key(|(row, _)| change_sort_key(row.occurred_at, &row.source_kind, row.journal_id));

    let mut balance = 0_i64;
    let mut opening_balance_yen = 0_i64;
    let mut period_changes = Vec::new();
    for (row, amount_yen) in changes {
        balance = checked_balance_add(balance, amount_yen)?;
        if row.occurred_at < start {
            opening_balance_yen = balance;
        } else {
            period_changes.push(AccountBalanceChange {
                journal_id: row.journal_id,
                source_kind: row.source_kind.clone(),
                source_id: row.source_id,
                occurred_at: row.occurred_at,
                amount_yen,
                balance_yen: balance,
                description: if row.source_kind == OPENING_BALANCE_SOURCE_KIND
                    && row.source_id == account_id
                {
                    format!("期首残高: {}", account.0)
                } else {
                    source_description(&row.source_kind)
                },
            });
        }
    }

    let closing_balance_yen = balance;
    let total_count = period_changes.len();
    if let Some(cursor_id) = after {
        let cursor = period_changes
            .iter()
            .find(|change| change.journal_id == cursor_id)
            .ok_or(AccountBalanceAnalysisError::CursorNotFound)?;
        let cursor_key =
            change_sort_key(cursor.occurred_at, &cursor.source_kind, cursor.journal_id);
        period_changes.retain(|change| {
            change_sort_key(change.occurred_at, &change.source_kind, change.journal_id) < cursor_key
        });
    }
    period_changes.reverse();
    let has_next_page = period_changes.len() > page_size;
    period_changes.truncate(page_size);
    load_descriptions(&mut conn, household_id, &mut period_changes).await?;

    Ok(AccountBalanceAnalysis {
        account_id,
        account_name: account.0,
        account_kind: account.1,
        opening_balance_yen,
        closing_balance_yen,
        changes: period_changes,
        total_count,
        has_next_page,
        has_previous_page: after.is_some(),
    })
}

fn signed_amount(
    account_kind: &str,
    debit_yen: i64,
    credit_yen: i64,
) -> Result<i64, AccountBalanceAnalysisError> {
    match account_kind {
        "CARD" => credit_yen.checked_sub(debit_yen),
        "CASH" | "BANK" | "OTHER" => debit_yen.checked_sub(credit_yen),
        _ => return Err(AccountBalanceAnalysisError::AccountNotFound),
    }
    .ok_or(AccountBalanceAnalysisError::BalanceOverflow)
}

fn checked_balance_add(balance: i64, amount: i64) -> Result<i64, AccountBalanceAnalysisError> {
    balance
        .checked_add(amount)
        .ok_or(AccountBalanceAnalysisError::BalanceOverflow)
}

fn source_description(source_kind: &str) -> String {
    match source_kind.parse::<JournalSourceKind>() {
        Ok(JournalSourceKind::AccountOpeningBalance) => "初期残高",
        Ok(JournalSourceKind::Purchase) => "購入",
        Ok(JournalSourceKind::PurchaseReviewRejection) => "購入の取消",
        Ok(JournalSourceKind::RepaymentCancellation) => "返済の取消",
        Ok(JournalSourceKind::Correction) => "訂正",
        Ok(JournalSourceKind::Funding) => "資金拠出",
        Ok(JournalSourceKind::Transfer) => "送金",
        Ok(JournalSourceKind::AccountMovement) => "口座振替",
        Ok(JournalSourceKind::AccountIncome) => "外部入金",
        Err(_) => "仕訳",
    }
    .to_owned()
}

async fn load_descriptions(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    changes: &mut [AccountBalanceChange],
) -> Result<(), AccountBalanceAnalysisError> {
    use public::account_incomes::dsl as incomes;
    use public::account_movements::dsl as movements;
    use public::ledger_entries::dsl as ledger_entries;
    use public::purchase_corrections::dsl as corrections;
    use public::purchases::dsl as purchases;
    use public::transfers::dsl as transfers;

    let mut purchase_ids = source_ids(changes, JournalSourceKind::Purchase);
    purchase_ids.extend(source_ids(
        changes,
        JournalSourceKind::PurchaseReviewRejection,
    ));
    if !purchase_ids.is_empty() {
        let rows = purchases::purchases
            .filter(purchases::household_id.eq(household_id))
            .filter(purchases::id.eq_any(&purchase_ids))
            .select((purchases::id, purchases::merchant))
            .load::<(Uuid, String)>(conn)
            .await?;
        apply_descriptions(changes, JournalSourceKind::Purchase, rows.clone());
        apply_descriptions(
            changes,
            JournalSourceKind::PurchaseReviewRejection,
            rows.into_iter()
                .map(|(id, merchant)| (id, format!("{merchant}の購入を取り消し")))
                .collect(),
        );
    }

    let correction_ids = source_ids(changes, JournalSourceKind::Correction);
    if !correction_ids.is_empty() {
        let rows = corrections::purchase_corrections
            .filter(corrections::household_id.eq(household_id))
            .filter(corrections::id.eq_any(&correction_ids))
            .select((corrections::id, corrections::reason))
            .load::<(Uuid, String)>(conn)
            .await?;
        apply_descriptions(changes, JournalSourceKind::Correction, rows);
    }

    let funding_ids = source_ids(changes, JournalSourceKind::Funding);
    if !funding_ids.is_empty() {
        let rows = ledger_entries::ledger_entries
            .filter(ledger_entries::household_id.eq(household_id))
            .filter(ledger_entries::id.eq_any(&funding_ids))
            .select((ledger_entries::id, ledger_entries::description))
            .load::<(Uuid, String)>(conn)
            .await?;
        apply_descriptions(changes, JournalSourceKind::Funding, rows);
    }

    let transfer_ids = source_ids(changes, JournalSourceKind::Transfer);
    if !transfer_ids.is_empty() {
        let rows = transfers::transfers
            .filter(transfers::household_id.eq(household_id))
            .filter(transfers::id.eq_any(&transfer_ids))
            .select((transfers::id, transfers::description))
            .load::<(Uuid, String)>(conn)
            .await?;
        apply_descriptions(changes, JournalSourceKind::Transfer, rows);
    }

    let movement_ids = source_ids(changes, JournalSourceKind::AccountMovement);
    if !movement_ids.is_empty() {
        let rows = movements::account_movements
            .filter(movements::household_id.eq(household_id))
            .filter(movements::id.eq_any(&movement_ids))
            .select((movements::id, movements::description))
            .load::<(Uuid, String)>(conn)
            .await?;
        apply_descriptions(changes, JournalSourceKind::AccountMovement, rows);
    }

    let income_ids = source_ids(changes, JournalSourceKind::AccountIncome);
    if !income_ids.is_empty() {
        let rows = incomes::account_incomes
            .filter(incomes::household_id.eq(household_id))
            .filter(incomes::id.eq_any(&income_ids))
            .select((incomes::id, incomes::description))
            .load::<(Uuid, String)>(conn)
            .await?;
        apply_descriptions(changes, JournalSourceKind::AccountIncome, rows);
    }
    Ok(())
}

fn source_ids(
    changes: &[AccountBalanceChange],
    source_kind: bookkeeping_domain::JournalSourceKind,
) -> Vec<Uuid> {
    changes
        .iter()
        .filter(|change| change.source_kind == source_kind.as_str())
        .map(|change| change.source_id)
        .collect()
}

fn apply_descriptions(
    changes: &mut [AccountBalanceChange],
    source_kind: bookkeeping_domain::JournalSourceKind,
    descriptions: Vec<(Uuid, String)>,
) {
    let descriptions = descriptions.into_iter().collect::<HashMap<_, _>>();
    for change in changes {
        if change.source_kind == source_kind.as_str()
            && let Some(description) = descriptions.get(&change.source_id)
        {
            change.description = description.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AccountBalanceAnalysisError, AccountBalanceChange, apply_descriptions, signed_amount,
        source_description,
    };
    use chrono::Utc;
    use uuid::Uuid;

    #[test]
    fn account_balance_sign_follows_account_kind_and_rejects_overflow() {
        assert_eq!(signed_amount("BANK", 120, 30).unwrap(), 90);
        assert_eq!(signed_amount("CARD", 30, 120).unwrap(), 90);
        assert!(matches!(
            super::checked_balance_add(i64::MAX, 1),
            Err(AccountBalanceAnalysisError::BalanceOverflow)
        ));
    }

    #[test]
    fn source_descriptions_are_resolved_from_canonical_values() {
        assert_eq!(source_description("PURCHASE"), "購入");
        assert_eq!(source_description("TRANSFER"), "送金");
        assert_eq!(
            source_description("PURCHASE_REVIEW_REJECTION"),
            "購入の取消"
        );
        assert_eq!(source_description("FUNDING"), "資金拠出");
    }

    #[test]
    fn descriptions_apply_to_every_change_with_the_same_source() {
        let source_id = Uuid::now_v7();
        let change = |journal_id, source_kind: &str| AccountBalanceChange {
            journal_id,
            source_kind: source_kind.to_owned(),
            source_id,
            occurred_at: Utc::now(),
            amount_yen: 0,
            balance_yen: 0,
            description: "仕訳".to_owned(),
        };
        let mut changes = vec![
            change(Uuid::now_v7(), "TRANSFER"),
            change(Uuid::now_v7(), "TRANSFER"),
        ];
        apply_descriptions(
            &mut changes,
            bookkeeping_domain::JournalSourceKind::Transfer,
            vec![(source_id, "共用口座への送金".to_owned())],
        );
        assert!(
            changes
                .iter()
                .all(|change| change.description == "共用口座への送金")
        );
    }
}
