use chrono::NaiveDate;
use uuid::Uuid;

const MAX_AMOUNT_YEN: i64 = 1_000_000_000_000;

macro_rules! recurring_expense_id {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(Uuid);

        impl $name {
            pub fn from_persisted(value: Uuid) -> Self {
                Self(value)
            }

            pub const fn value(self) -> Uuid {
                self.0
            }
        }
    };
}

recurring_expense_id!(RecurringExpenseActorId);
recurring_expense_id!(RecurringExpenseHouseholdId);
recurring_expense_id!(RecurringExpenseId);
recurring_expense_id!(RecurringExpenseCategoryId);
recurring_expense_id!(RecurringExpensePaymentAccountId);
recurring_expense_id!(RecurringExpensePurchaseId);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    Weekly,
    Monthly,
    Yearly,
}

impl Cadence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Weekly => "WEEKLY",
            Self::Monthly => "MONTHLY",
            Self::Yearly => "YEARLY",
        }
    }
    pub fn parse(value: &str) -> Result<Self, RecurringExpenseError> {
        match value {
            "WEEKLY" => Ok(Self::Weekly),
            "MONTHLY" => Ok(Self::Monthly),
            "YEARLY" => Ok(Self::Yearly),
            _ => Err(RecurringExpenseError::InvalidCadence),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringExpense {
    pub id: RecurringExpenseId,
    pub household_id: RecurringExpenseHouseholdId,
    pub name: String,
    pub merchant: String,
    pub amount_yen: RecurringExpenseAmountYen,
    pub currency: String,
    pub category_id: Option<RecurringExpenseCategoryId>,
    pub payment_account_id: Option<RecurringExpensePaymentAccountId>,
    pub cadence: Cadence,
    pub starts_on: NaiveDate,
    pub next_due_on: NaiveDate,
    pub ends_on: Option<NaiveDate>,
    pub archived: bool,
    pub revision: RecurringExpenseRevision,
}

pub const CURRENCY: &str = "JPY";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecurringExpenseAmountYen(i64);

impl RecurringExpenseAmountYen {
    pub const fn value(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for RecurringExpenseAmountYen {
    type Error = RecurringExpenseError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        if (1..=MAX_AMOUNT_YEN).contains(&value) {
            Ok(Self(value))
        } else {
            Err(RecurringExpenseError::InvalidAmount)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RecurringExpenseRevision(i64);

impl RecurringExpenseRevision {
    pub const fn value(self) -> i64 {
        self.0
    }

    pub fn next(self) -> Result<Self, RecurringExpenseError> {
        self.0
            .checked_add(1)
            .map(Self)
            .ok_or(RecurringExpenseError::InvalidRevision)
    }
}

impl TryFrom<i64> for RecurringExpenseRevision {
    type Error = RecurringExpenseError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        if value > 0 {
            Ok(Self(value))
        } else {
            Err(RecurringExpenseError::InvalidRevision)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRecurringExpenseCommand {
    pub actor_id: RecurringExpenseActorId,
    pub household_id: RecurringExpenseHouseholdId,
    pub id: RecurringExpenseId,
    pub name: String,
    pub merchant: String,
    pub amount_yen: i64,
    pub category_id: Option<RecurringExpenseCategoryId>,
    pub payment_account_id: Option<RecurringExpensePaymentAccountId>,
    pub cadence: String,
    pub starts_on: NaiveDate,
    pub next_due_on: NaiveDate,
    pub ends_on: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRecurringExpenseCommand {
    pub actor_id: RecurringExpenseActorId,
    pub household_id: RecurringExpenseHouseholdId,
    pub id: RecurringExpenseId,
    pub expected_revision: i64,
    pub name: String,
    pub merchant: String,
    pub amount_yen: i64,
    pub category_id: Option<RecurringExpenseCategoryId>,
    pub payment_account_id: Option<RecurringExpensePaymentAccountId>,
    pub cadence: String,
    pub starts_on: NaiveDate,
    pub next_due_on: NaiveDate,
    pub ends_on: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveRecurringExpenseCommand {
    pub actor_id: RecurringExpenseActorId,
    pub household_id: RecurringExpenseHouseholdId,
    pub id: RecurringExpenseId,
    pub expected_revision: i64,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchRecurringExpenseCommand {
    pub actor_id: RecurringExpenseActorId,
    pub household_id: RecurringExpenseHouseholdId,
    pub id: RecurringExpenseId,
    pub purchase_id: RecurringExpensePurchaseId,
    pub expected_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRecurringExpenseDecision {
    pub actor_id: RecurringExpenseActorId,
    pub id: RecurringExpenseId,
    pub household_id: RecurringExpenseHouseholdId,
    pub name: String,
    pub merchant: String,
    pub amount_yen: RecurringExpenseAmountYen,
    pub category_id: Option<RecurringExpenseCategoryId>,
    pub payment_account_id: Option<RecurringExpensePaymentAccountId>,
    pub cadence: Cadence,
    pub starts_on: NaiveDate,
    pub next_due_on: NaiveDate,
    pub ends_on: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRecurringExpenseDecision {
    pub actor_id: RecurringExpenseActorId,
    pub id: RecurringExpenseId,
    pub household_id: RecurringExpenseHouseholdId,
    pub expected_revision: RecurringExpenseRevision,
    pub name: String,
    pub merchant: String,
    pub amount_yen: RecurringExpenseAmountYen,
    pub category_id: Option<RecurringExpenseCategoryId>,
    pub payment_account_id: Option<RecurringExpensePaymentAccountId>,
    pub cadence: Cadence,
    pub starts_on: NaiveDate,
    pub next_due_on: NaiveDate,
    pub ends_on: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveRecurringExpenseDecision {
    pub actor_id: RecurringExpenseActorId,
    pub id: RecurringExpenseId,
    pub household_id: RecurringExpenseHouseholdId,
    pub expected_revision: RecurringExpenseRevision,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchRecurringExpenseDecision {
    pub actor_id: RecurringExpenseActorId,
    pub household_id: RecurringExpenseHouseholdId,
    pub id: RecurringExpenseId,
    pub purchase_id: RecurringExpensePurchaseId,
    pub expected_revision: RecurringExpenseRevision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecurringExpenseError {
    InvalidActorId,
    InvalidHouseholdId,
    InvalidId,
    InvalidCategoryId,
    InvalidPaymentAccountId,
    InvalidName,
    InvalidMerchant,
    InvalidAmount,
    InvalidCadence,
    InvalidDateRange,
    InvalidRevision,
    InvalidPurchaseId,
}

pub fn decide_match(
    command: MatchRecurringExpenseCommand,
) -> Result<MatchRecurringExpenseDecision, RecurringExpenseError> {
    let expected_revision = RecurringExpenseRevision::try_from(command.expected_revision)?;
    Ok(MatchRecurringExpenseDecision {
        actor_id: command.actor_id,
        household_id: command.household_id,
        id: command.id,
        purchase_id: command.purchase_id,
        expected_revision,
    })
}

pub fn next_due_on(
    starts_on: NaiveDate,
    due_on: NaiveDate,
    cadence: Cadence,
) -> Result<NaiveDate, RecurringExpenseError> {
    use chrono::Datelike;
    let next = match cadence {
        Cadence::Weekly => due_on.checked_add_days(chrono::Days::new(7)),
        Cadence::Monthly => due_on
            .with_day(1)
            .and_then(|date| date.checked_add_months(chrono::Months::new(1)))
            .and_then(|month_start| {
                let last_day = month_start
                    .checked_add_months(chrono::Months::new(1))?
                    .pred_opt()?
                    .day();
                month_start.with_day(starts_on.day().min(last_day))
            }),
        Cadence::Yearly => NaiveDate::from_ymd_opt(due_on.year() + 1, starts_on.month(), 1)
            .and_then(|year_start| {
                let last_day = year_start
                    .checked_add_months(chrono::Months::new(1))?
                    .pred_opt()?
                    .day();
                year_start.with_day(starts_on.day().min(last_day))
            }),
    }
    .ok_or(RecurringExpenseError::InvalidDateRange)?;
    Ok(next)
}

pub fn decide_create(
    command: CreateRecurringExpenseCommand,
) -> Result<CreateRecurringExpenseDecision, RecurringExpenseError> {
    let fields = validate_fields(
        command.name,
        command.merchant,
        command.category_id,
        command.payment_account_id,
        command.amount_yen,
        &command.cadence,
    )?;
    validate_dates(command.starts_on, command.next_due_on, command.ends_on)?;
    Ok(CreateRecurringExpenseDecision {
        actor_id: command.actor_id,
        id: command.id,
        household_id: command.household_id,
        name: fields.name,
        merchant: fields.merchant,
        amount_yen: fields.amount_yen,
        category_id: fields.category_id,
        payment_account_id: fields.payment_account_id,
        cadence: fields.cadence,
        starts_on: command.starts_on,
        next_due_on: command.next_due_on,
        ends_on: command.ends_on,
    })
}

pub fn decide_update(
    command: UpdateRecurringExpenseCommand,
) -> Result<UpdateRecurringExpenseDecision, RecurringExpenseError> {
    let expected_revision = RecurringExpenseRevision::try_from(command.expected_revision)?;
    let fields = validate_fields(
        command.name,
        command.merchant,
        command.category_id,
        command.payment_account_id,
        command.amount_yen,
        &command.cadence,
    )?;
    validate_dates(command.starts_on, command.next_due_on, command.ends_on)?;
    Ok(UpdateRecurringExpenseDecision {
        actor_id: command.actor_id,
        id: command.id,
        household_id: command.household_id,
        expected_revision,
        name: fields.name,
        merchant: fields.merchant,
        amount_yen: fields.amount_yen,
        category_id: fields.category_id,
        payment_account_id: fields.payment_account_id,
        cadence: fields.cadence,
        starts_on: command.starts_on,
        next_due_on: command.next_due_on,
        ends_on: command.ends_on,
    })
}

pub fn decide_archive(
    command: ArchiveRecurringExpenseCommand,
) -> Result<ArchiveRecurringExpenseDecision, RecurringExpenseError> {
    let expected_revision = RecurringExpenseRevision::try_from(command.expected_revision)?;
    Ok(ArchiveRecurringExpenseDecision {
        actor_id: command.actor_id,
        id: command.id,
        household_id: command.household_id,
        expected_revision,
        archived: command.archived,
    })
}

struct ValidatedRecurringExpenseFields {
    name: String,
    merchant: String,
    amount_yen: RecurringExpenseAmountYen,
    category_id: Option<RecurringExpenseCategoryId>,
    payment_account_id: Option<RecurringExpensePaymentAccountId>,
    cadence: Cadence,
}

fn validate_fields(
    name: String,
    merchant: String,
    category: Option<RecurringExpenseCategoryId>,
    account: Option<RecurringExpensePaymentAccountId>,
    amount: i64,
    cadence: &str,
) -> Result<ValidatedRecurringExpenseFields, RecurringExpenseError> {
    let name = name.trim().to_owned();
    let merchant = merchant.trim().to_owned();
    if name.is_empty() || name.chars().count() > 160 {
        return Err(RecurringExpenseError::InvalidName);
    }
    if merchant.chars().count() > 240 {
        return Err(RecurringExpenseError::InvalidMerchant);
    }
    let amount_yen = RecurringExpenseAmountYen::try_from(amount)?;
    Ok(ValidatedRecurringExpenseFields {
        name,
        merchant,
        amount_yen,
        category_id: category,
        payment_account_id: account,
        cadence: Cadence::parse(cadence)?,
    })
}
fn validate_dates(
    starts: NaiveDate,
    due: NaiveDate,
    ends: Option<NaiveDate>,
) -> Result<(), RecurringExpenseError> {
    if due < starts || ends.is_some_and(|end| end < starts) {
        Err(RecurringExpenseError::InvalidDateRange)
    } else {
        Ok(())
    }
}
