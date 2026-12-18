use async_graphql::{Context, Error, ID, Result, SimpleObject, Union};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use bookkeeping_application::account_balance_analysis_query::{
    AccountBalanceAnalysisQuery, AccountBalanceAnalysisQueryError,
    AccountBalanceChange as AccountBalanceChangeModel,
};
use chrono::{Datelike, NaiveDate};
use uuid::Uuid;

use crate::{DateTime, Long, pagination::PageInfo, policy_mutations::YearMonth};

#[derive(Clone, Debug, SimpleObject)]
pub struct AccountBalanceAnalysis {
    account_id: ID,
    currency: String,
    from: YearMonth,
    to: YearMonth,
    opening_balance_yen: Long,
    closing_balance_yen: Long,
    changes: AccountBalanceChangeConnection,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct AccountBalanceChangeConnection {
    edges: Vec<AccountBalanceChangeEdge>,
    page_info: PageInfo,
    total_count: i32,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct AccountBalanceChangeEdge {
    cursor: String,
    node: AccountBalanceChange,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct AccountBalanceChange {
    occurred_at: DateTime,
    source: AccountBalanceSource,
    description: String,
    change_yen: Long,
    balance_yen: Long,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct AccountOpeningBalance {
    pub(crate) id: ID,
    pub(crate) account: crate::account_mutations::AccountObject,
}

#[derive(Clone, Debug, Union)]
pub enum AccountBalanceSource {
    AccountOpeningBalance(AccountOpeningBalance),
    Purchase(crate::purchase_mutations::PurchaseObject),
    PurchaseWideCorrection(crate::purchase_mutations::PurchaseWideCorrection),
    PurchaseItemCorrection(crate::purchase_mutations::PurchaseItemCorrection),
    CorrectionLedgerEntry(crate::ledger_entry::CorrectionLedgerEntry),
    FundingLedgerEntry(crate::ledger_entry::FundingLedgerEntry),
    PurchaseLedgerEntry(crate::ledger_entry::PurchaseLedgerEntry),
    AdvanceTransferLedgerEntry(crate::ledger_entry::AdvanceTransferLedgerEntry),
    LoanTransferLedgerEntry(crate::ledger_entry::LoanTransferLedgerEntry),
    RepaymentTransferLedgerEntry(crate::ledger_entry::RepaymentTransferLedgerEntry),
    GiftTransferLedgerEntry(crate::ledger_entry::GiftTransferLedgerEntry),
    AccountMovement(crate::account_mutations::AccountMovementObject),
    AccountIncome(crate::account_mutations::AccountIncomeObject),
}

pub async fn resolve_account_balance_analysis(
    ctx: &Context<'_>,
    household_node_id: ID,
    account_node_id: ID,
    from: YearMonth,
    to: YearMonth,
    first: Option<i32>,
    after: Option<String>,
) -> Result<AccountBalanceAnalysis> {
    let actor = crate::actor(ctx)?;
    let household_id = crate::decode_household_id(&household_node_id)?;
    let account_id = crate::node_query::decode_global_node_id(&account_node_id, "Account")?;
    let from_date = parse_month(from.as_str())?;
    let to_date = parse_month(to.as_str())?;
    if to_date < from_date || to_date > from_date + chrono::Months::new(120) {
        return Err(Error::new("to must be within ten years after from"));
    }
    let first = crate::PageLimit::new(first, 20)?;
    let start = from_date.and_hms_opt(0, 0, 0).unwrap().and_utc();
    let end = (to_date + chrono::Months::new(1))
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    let after_id = after
        .as_deref()
        .map(|cursor| {
            decode_cursor(cursor).map_err(|_| Error::new("invalid account balance change cursor"))
        })
        .transpose()?;

    let household_ids = ctx
        .data::<std::sync::Arc<dyn household_application::household_query::HouseholdQuery>>()?
        .list_household_ids(actor.0)
        .await
        .map_err(crate::internal_error)?;
    if !household_ids.contains(&household_id) {
        return Err(Error::new("not found"));
    }
    let analysis = ctx
        .data::<std::sync::Arc<dyn AccountBalanceAnalysisQuery>>()?
        .query(
            household_id,
            account_id,
            start,
            end,
            after_id,
            first.as_usize(),
        )
        .await
        .map_err(map_query_error)?;

    let resolved_sources =
        resolve_sources_batch(ctx, household_id, &analysis.changes).await?;

    let mut edges = Vec::with_capacity(analysis.changes.len());
    for change in analysis.changes {
        let source = resolve_source_from_batch(
            &resolved_sources,
            account_id,
            change.source_kind.as_str(),
            change.source_id,
            &analysis.account_name,
            &analysis.account_kind,
        )?;
        edges.push(AccountBalanceChangeEdge {
            cursor: encode_cursor(change.journal_id),
            node: AccountBalanceChange {
                occurred_at: change.occurred_at.into(),
                source,
                description: change.description,
                change_yen: Long(change.amount_yen),
                balance_yen: Long(change.balance_yen),
            },
        });
    }
    let total_count = i32::try_from(analysis.total_count)
        .map_err(|_| crate::internal_error("account balance change count exceeds GraphQL Int"))?;
    let page_info = PageInfo {
        has_next_page: analysis.has_next_page,
        has_previous_page: analysis.has_previous_page,
        start_cursor: edges.first().map(|edge| edge.cursor.clone()),
        end_cursor: edges.last().map(|edge| edge.cursor.clone()),
    };
    Ok(AccountBalanceAnalysis {
        account_id: crate::node_query::encode_global_node_id("Account", account_id),
        currency: "JPY".to_owned(),
        from,
        to,
        opening_balance_yen: Long(analysis.opening_balance_yen),
        closing_balance_yen: Long(analysis.closing_balance_yen),
        changes: AccountBalanceChangeConnection {
            edges,
            page_info,
            total_count,
        },
    })
}

fn parse_month(value: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{value}-01"), "%Y-%m-%d")
        .map_err(|_| Error::new("invalid YearMonth"))
}

struct ResolvedBalanceSources {
    purchase_nodes: std::collections::HashMap<(String, Uuid), crate::ledger_entry::Node>,
    ledger_nodes: std::collections::HashMap<Uuid, crate::ledger_entry::Node>,
    account_nodes: std::collections::HashMap<(String, Uuid), crate::ledger_entry::Node>,
    transfer_nodes: std::collections::HashMap<Uuid, crate::ledger_entry::Node>,
}

async fn resolve_sources_batch(
    ctx: &Context<'_>,
    household_id: Uuid,
    changes: &[AccountBalanceChangeModel],
) -> Result<ResolvedBalanceSources> {
    let mut purchase_keys = Vec::new();
    let mut ledger_entry_ids = Vec::new();
    let mut account_keys = Vec::new();
    let mut transfer_ids = Vec::new();

    for change in changes {
        match change.source_kind.as_str() {
            "PURCHASE" => {
                let key = ("Purchase".to_owned(), change.source_id);
                if !purchase_keys.contains(&key) {
                    purchase_keys.push(key);
                }
            }
            "CORRECTION" => {
                let key = ("PurchaseCorrection".to_owned(), change.source_id);
                if !purchase_keys.contains(&key) {
                    purchase_keys.push(key);
                }
            }
            "FUNDING" | "PURCHASE_LEDGER_ENTRY" | "CORRECTION_LEDGER_ENTRY" => {
                if !ledger_entry_ids.contains(&change.source_id) {
                    ledger_entry_ids.push(change.source_id);
                }
            }
            "ACCOUNT_MOVEMENT" => {
                let key = ("AccountMovement".to_owned(), change.source_id);
                if !account_keys.contains(&key) {
                    account_keys.push(key);
                }
            }
            "ACCOUNT_INCOME" => {
                let key = ("AccountIncome".to_owned(), change.source_id);
                if !account_keys.contains(&key) {
                    account_keys.push(key);
                }
            }
            "TRANSFER" => {
                if !transfer_ids.contains(&change.source_id) {
                    transfer_ids.push(change.source_id);
                }
            }
            "ACCOUNT_OPENING_BALANCE" => {}
            other => {
                return Err(crate::internal_error(format!(
                    "unsupported account balance source kind {other}"
                )));
            }
        }
    }

    let purchase_nodes = if purchase_keys.is_empty() {
        std::collections::HashMap::new()
    } else {
        crate::node_purchase_batch::load(ctx, &[household_id], &purchase_keys).await?
    };
    let ledger_nodes = if ledger_entry_ids.is_empty() {
        std::collections::HashMap::new()
    } else {
        crate::node_ledger_entry_batch::load(ctx, &[household_id], &ledger_entry_ids).await?
    };
    let account_nodes = if account_keys.is_empty() {
        std::collections::HashMap::new()
    } else {
        crate::node_query::load_account_nodes(ctx, &[household_id], &account_keys).await?
    };
    let transfer_nodes = if transfer_ids.is_empty() {
        std::collections::HashMap::new()
    } else {
        let now = chrono::Utc::now();
        let next_month = if now.month() == 12 {
            NaiveDate::from_ymd_opt(now.year() + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(now.year(), now.month() + 1, 1)
        }
        .ok_or_else(|| crate::internal_error("invalid next month"))?;
        let period_end = chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(
            next_month
                .checked_add_signed(chrono::Duration::days(i64::from(now.day() - 1)))
                .ok_or_else(|| crate::internal_error("invalid next month date"))?
                .and_time(now.time()),
            chrono::Utc,
        );
        let projection = ctx
            .data::<std::sync::Arc<
                dyn cross_context_application::node_financial_batch::NodeFinancialBatchQuery,
            >>()?
            .load(
                cross_context_application::node_financial_batch::NodeFinancialBatchInput {
                    household_ids: vec![household_id],
                    funding_schedule_ids: Vec::new(),
                    budget_ids: Vec::new(),
                    loan_balance_ids: Vec::new(),
                    ledger_entry_ids: Vec::new(),
                    transfer_ids,
                    period_start: now,
                    period_end,
                },
            )
            .await
            .map_err(crate::internal_error)?;
        let mut map = std::collections::HashMap::new();
        for (transfer_id, value) in projection.transfers_by_id {
            let entry = crate::ledger_entry::LedgerEntry::try_from(value)
                .map(crate::ledger_entry::Node::from)
                .map_err(crate::internal_error)?;
            map.insert(transfer_id, entry);
        }
        map
    };

    Ok(ResolvedBalanceSources {
        purchase_nodes,
        ledger_nodes,
        account_nodes,
        transfer_nodes,
    })
}

fn resolve_source_from_batch(
    batch: &ResolvedBalanceSources,
    account_id: Uuid,
    source_kind: &str,
    source_id: Uuid,
    account_name: &str,
    account_kind_value: &str,
) -> Result<AccountBalanceSource> {
    use crate::ledger_entry::Node;

    if source_kind == "ACCOUNT_OPENING_BALANCE" {
        return Ok(AccountBalanceSource::AccountOpeningBalance(
            AccountOpeningBalance {
                id: crate::node_query::encode_global_node_id("AccountOpeningBalance", account_id),
                account: crate::account_mutations::AccountObject {
                    id: crate::node_query::encode_global_node_id("Account", account_id),
                    name: account_name.to_owned(),
                    kind: account_kind(account_kind_value)?,
                    card_last4: None,
                    pool_id: None,
                },
            },
        ));
    }

    let node = match source_kind {
        "PURCHASE" => batch
            .purchase_nodes
            .get(&("Purchase".to_owned(), source_id))
            .cloned(),
        "CORRECTION" => batch
            .purchase_nodes
            .get(&("PurchaseCorrection".to_owned(), source_id))
            .cloned(),
        "FUNDING" | "PURCHASE_LEDGER_ENTRY" | "CORRECTION_LEDGER_ENTRY" => {
            batch.ledger_nodes.get(&source_id).cloned()
        }
        "ACCOUNT_MOVEMENT" => batch
            .account_nodes
            .get(&("AccountMovement".to_owned(), source_id))
            .cloned(),
        "ACCOUNT_INCOME" => batch
            .account_nodes
            .get(&("AccountIncome".to_owned(), source_id))
            .cloned(),
        "TRANSFER" => batch.transfer_nodes.get(&source_id).cloned(),
        other => {
            return Err(crate::internal_error(format!(
                "unsupported account balance source kind {other}"
            )));
        }
    }
    .ok_or_else(|| Error::new("not found"))?;

    match node {
        Node::Purchase(value) if source_kind == "PURCHASE" => {
            Ok(AccountBalanceSource::Purchase(value))
        }
        Node::PurchaseWideCorrection(value) if source_kind == "CORRECTION" => {
            Ok(AccountBalanceSource::PurchaseWideCorrection(value))
        }
        Node::PurchaseItemCorrection(value) if source_kind == "CORRECTION" => {
            Ok(AccountBalanceSource::PurchaseItemCorrection(value))
        }
        Node::AccountMovement(value) if source_kind == "ACCOUNT_MOVEMENT" => {
            Ok(AccountBalanceSource::AccountMovement(value))
        }
        Node::AccountIncome(value) if source_kind == "ACCOUNT_INCOME" => {
            Ok(AccountBalanceSource::AccountIncome(value))
        }
        Node::FundingLedgerEntry(value) if source_kind == "FUNDING" => {
            Ok(AccountBalanceSource::FundingLedgerEntry(value))
        }
        Node::PurchaseLedgerEntry(value) if source_kind == "PURCHASE_LEDGER_ENTRY" => {
            Ok(AccountBalanceSource::PurchaseLedgerEntry(value))
        }
        Node::CorrectionLedgerEntry(value) if source_kind == "CORRECTION_LEDGER_ENTRY" => {
            Ok(AccountBalanceSource::CorrectionLedgerEntry(value))
        }
        Node::AdvanceTransferLedgerEntry(value) if source_kind == "TRANSFER" => {
            Ok(AccountBalanceSource::AdvanceTransferLedgerEntry(value))
        }
        Node::LoanTransferLedgerEntry(value) if source_kind == "TRANSFER" => {
            Ok(AccountBalanceSource::LoanTransferLedgerEntry(value))
        }
        Node::RepaymentTransferLedgerEntry(value) if source_kind == "TRANSFER" => {
            Ok(AccountBalanceSource::RepaymentTransferLedgerEntry(value))
        }
        Node::GiftTransferLedgerEntry(value) if source_kind == "TRANSFER" => {
            Ok(AccountBalanceSource::GiftTransferLedgerEntry(value))
        }
        _ => Err(crate::internal_error(
            "account balance source resolved to an unexpected node type",
        )),
    }
}

fn encode_cursor(id: Uuid) -> String {
    let mut payload = Vec::with_capacity(b"AccountBalanceChange:".len() + 16);
    payload.extend_from_slice(b"AccountBalanceChange:");
    payload.extend_from_slice(id.as_bytes());
    URL_SAFE_NO_PAD.encode(payload)
}

fn decode_cursor(value: &str) -> std::result::Result<Uuid, ()> {
    let bytes = URL_SAFE_NO_PAD.decode(value).map_err(|_| ())?;
    let separator = bytes.iter().position(|byte| *byte == b':').ok_or(())?;
    let (kind, raw_id) = bytes.split_at(separator);
    let raw_id = &raw_id[1..];
    if kind != b"AccountBalanceChange" || raw_id.len() != 16 {
        return Err(());
    }
    Uuid::from_slice(raw_id).map_err(|_| ())
}

fn account_kind(value: &str) -> Result<crate::account_mutations::AccountKind> {
    use crate::account_mutations::AccountKind;
    match value {
        "BANK" => Ok(AccountKind::Bank),
        "CASH" => Ok(AccountKind::Cash),
        "CARD" => Ok(AccountKind::Card),
        "OTHER" => Ok(AccountKind::Other),
        _ => Err(crate::internal_error("invalid persisted account kind")),
    }
}

fn map_query_error(error: AccountBalanceAnalysisQueryError) -> Error {
    use AccountBalanceAnalysisQueryError as E;
    match error {
        E::AccountNotFound => Error::new("not found"),
        E::InvalidInput => Error::new("bad input"),
        E::BalanceOverflow => crate::internal_error(error),
        E::Infrastructure(error) => crate::internal_error(error),
    }
}
