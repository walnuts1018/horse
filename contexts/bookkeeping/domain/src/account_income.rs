use crate::{Description, OpenAccountingPeriod, PositiveYen};

use crate::{AccountId, MemberId, Side};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncomeAccountKind {
    Bank,
    Cash,
    Card,
    Other,
}

impl IncomeAccountKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bank => "BANK",
            Self::Cash => "CASH",
            Self::Card => "CARD",
            Self::Other => "OTHER",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordAccountIncomeCommand {
    pub actor_id: MemberId,
    pub account_id: AccountId,
    pub account_kind: IncomeAccountKind,
    pub amount: PositiveYen,
    pub description: String,
    pub accounting_period: OpenAccountingPeriod,
    pub statement_source: Option<StatementIncomeSource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementIncomeSource {
    pub source_document_id: String,
    pub source_reference: String,
    pub statement_account_id: AccountId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountIncomeJournalLine {
    pub line_no: u32,
    pub side: Side,
    pub account_id: Option<AccountId>,
    pub amount: PositiveYen,
    pub memo: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordAccountIncomeDecision {
    pub actor_id: MemberId,
    pub account_id: AccountId,
    pub account_kind: IncomeAccountKind,
    pub amount: PositiveYen,
    pub description: Description,
    pub accounting_period: OpenAccountingPeriod,
    pub journal_lines: [AccountIncomeJournalLine; 2],
    pub changed_fields: [&'static str; 3],
    pub statement_source: Option<StatementIncomeSource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkStatementIncomeCommand {
    pub source_document_id: String,
    pub source_reference: String,
    pub statement_account_id: AccountId,
    pub income_account_id: AccountId,
    pub income_amount: PositiveYen,
    pub statement_amount: i64,
    pub income_occurred_at: String,
    pub statement_occurred_at: String,
    pub statement_kind: String,
    pub statement_has_region: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkStatementIncomeDecision {
    pub source_document_id: String,
    pub source_reference: String,
    pub statement_account_id: AccountId,
    pub income_account_id: AccountId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountIncomeError {
    AccountingPeriodClosed,
    CardAccountNotAllowed,
    InvalidDescription,
    AmountOutOfRange,
    InvalidStatementSource,
    StatementIsNotExternalIncome,
    StatementIncomeMismatch,
    StatementAccountMismatch,
}

pub fn decide_record_account_income(
    command: RecordAccountIncomeCommand,
) -> Result<RecordAccountIncomeDecision, AccountIncomeError> {
    if command.amount.value() > 1_000_000_000_000 {
        return Err(AccountIncomeError::AmountOutOfRange);
    }
    let description = Description::parse(command.description)
        .map_err(|_| AccountIncomeError::InvalidDescription)?;
    if command.account_kind == IncomeAccountKind::Card {
        return Err(AccountIncomeError::CardAccountNotAllowed);
    }
    if let Some(source) = &command.statement_source {
        if source.source_document_id.is_empty()
            || source.source_reference.is_empty()
            || source.source_reference.len() > 256
        {
            return Err(AccountIncomeError::InvalidStatementSource);
        }
        if command.account_kind != IncomeAccountKind::Bank {
            return Err(AccountIncomeError::StatementAccountMismatch);
        }
        if source.statement_account_id != command.account_id {
            return Err(AccountIncomeError::StatementAccountMismatch);
        }
    }
    Ok(RecordAccountIncomeDecision {
        actor_id: command.actor_id,
        account_id: command.account_id.clone(),
        account_kind: command.account_kind,
        amount: command.amount,
        description,
        accounting_period: command.accounting_period,
        journal_lines: [
            AccountIncomeJournalLine {
                line_no: 1,
                side: Side::Debit,
                account_id: Some(command.account_id),
                amount: command.amount,
                memo: "External income",
            },
            AccountIncomeJournalLine {
                line_no: 2,
                side: Side::Credit,
                account_id: None,
                amount: command.amount,
                memo: "External income offset",
            },
        ],
        changed_fields: ["amountYen", "accountId", "occurredAt"],
        statement_source: command.statement_source,
    })
}

pub fn decide_link_statement_income(
    command: LinkStatementIncomeCommand,
) -> Result<LinkStatementIncomeDecision, AccountIncomeError> {
    if command.source_document_id.is_empty()
        || command.source_reference.is_empty()
        || command.source_reference.len() > 256
    {
        return Err(AccountIncomeError::InvalidStatementSource);
    }
    if !command.statement_has_region {
        return Err(AccountIncomeError::StatementIsNotExternalIncome);
    }
    if command.statement_kind != "EXTERNAL_INCOME" || command.statement_amount <= 0 {
        return Err(AccountIncomeError::StatementIsNotExternalIncome);
    }
    if command.statement_account_id != command.income_account_id {
        return Err(AccountIncomeError::StatementAccountMismatch);
    }
    if command.statement_amount != command.income_amount.value()
        || command.statement_occurred_at != command.income_occurred_at
    {
        return Err(AccountIncomeError::StatementIncomeMismatch);
    }
    Ok(LinkStatementIncomeDecision {
        source_document_id: command.source_document_id,
        source_reference: command.source_reference,
        statement_account_id: command.statement_account_id,
        income_account_id: command.income_account_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PositiveYen;

    fn command(account_kind: IncomeAccountKind) -> RecordAccountIncomeCommand {
        RecordAccountIncomeCommand {
            actor_id: MemberId::new("actor").unwrap(),
            account_id: AccountId::new("account").unwrap(),
            account_kind,
            amount: PositiveYen::new(500).unwrap(),
            description: "External income".to_owned(),
            accounting_period: OpenAccountingPeriod::new(
                crate::YearMonth::new(2025, 1).unwrap(),
                1,
            )
            .unwrap(),
            statement_source: None,
        }
    }

    #[test]
    fn income_debits_account_and_credits_offset() {
        let decision = decide_record_account_income(command(IncomeAccountKind::Bank)).unwrap();
        assert_eq!(decision.journal_lines[0].side, Side::Debit);
        assert_eq!(decision.journal_lines[1].side, Side::Credit);
        assert_eq!(decision.description.as_str(), "External income");
    }

    #[test]
    fn income_accepts_japanese_description_within_character_limit() {
        let mut input = command(IncomeAccountKind::Bank);
        input.description = "あ".repeat(100);
        let decision = decide_record_account_income(input).unwrap();
        assert_eq!(decision.description.as_str().chars().count(), 100);
    }

    #[test]
    fn income_rejects_card_accounts() {
        assert_eq!(
            decide_record_account_income(command(IncomeAccountKind::Card)),
            Err(AccountIncomeError::CardAccountNotAllowed)
        );
    }
}
