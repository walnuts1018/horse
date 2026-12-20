use std::{fmt, str::FromStr};

/// journals と ledger_entries の source_kind に保存する仕訳の発生元。
/// 文字列リテラルを各所に散らすと大小文字の揺れが生まれ、読み取り側で大小文字を無視した照合が必要になるため、
/// 保存値と照合値をこの型に集約する。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JournalSourceKind {
    AccountIncome,
    AccountMovement,
    AccountOpeningBalance,
    Correction,
    Funding,
    Purchase,
    PurchaseReviewRejection,
    RepaymentCancellation,
    Transfer,
}

impl JournalSourceKind {
    pub const ALL: [Self; 9] = [
        Self::AccountIncome,
        Self::AccountMovement,
        Self::AccountOpeningBalance,
        Self::Correction,
        Self::Funding,
        Self::Purchase,
        Self::PurchaseReviewRejection,
        Self::RepaymentCancellation,
        Self::Transfer,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AccountIncome => "ACCOUNT_INCOME",
            Self::AccountMovement => "ACCOUNT_MOVEMENT",
            Self::AccountOpeningBalance => "ACCOUNT_OPENING_BALANCE",
            Self::Correction => "CORRECTION",
            Self::Funding => "FUNDING",
            Self::Purchase => "PURCHASE",
            Self::PurchaseReviewRejection => "PURCHASE_REVIEW_REJECTION",
            Self::RepaymentCancellation => "REPAYMENT_CANCELLATION",
            Self::Transfer => "TRANSFER",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownJournalSourceKind;

impl FromStr for JournalSourceKind {
    type Err = UnknownJournalSourceKind;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .ok_or(UnknownJournalSourceKind)
    }
}

impl fmt::Display for JournalSourceKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::JournalSourceKind;

    #[test]
    fn every_kind_round_trips_through_its_stored_value() {
        for kind in JournalSourceKind::ALL {
            assert_eq!(kind.as_str().parse::<JournalSourceKind>(), Ok(kind));
        }
    }

    #[test]
    fn legacy_lowercase_values_are_not_accepted() {
        assert!("purchase".parse::<JournalSourceKind>().is_err());
    }
}
