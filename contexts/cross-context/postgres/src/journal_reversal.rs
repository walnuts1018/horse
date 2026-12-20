use bookkeeping_domain::JournalSourceKind;
use chrono::{DateTime, Utc};
use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::AsyncPgConnection;
use uuid::Uuid;

use crate::schema::public::{journal_entries, journals};

pub(crate) enum Error {
    Database(diesel::result::Error),
    InvalidOriginal,
    Unbalanced,
}

impl From<diesel::result::Error> for Error {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

pub(crate) struct Reversal {
    pub household_id: Uuid,
    pub source_id: Uuid,
    pub actor_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub now: DateTime<Utc>,
    pub original_kind: JournalSourceKind,
    pub reversal_kind: JournalSourceKind,
}

pub(crate) async fn reverse(conn: &mut AsyncPgConnection, input: Reversal) -> Result<Uuid, Error> {
    let Reversal {
        household_id,
        source_id,
        actor_id,
        occurred_at,
        now,
        original_kind,
        reversal_kind,
    } = input;
    let original_ids = journals::table
        .filter(journals::household_id.eq(household_id))
        .filter(journals::source_kind.eq(original_kind.as_str()))
        .filter(journals::source_id.eq(source_id))
        .for_update()
        .select(journals::id)
        .load::<Uuid>(conn)
        .await?;
    let [original_id] = original_ids.as_slice() else {
        return Err(Error::InvalidOriginal);
    };
    let lines = journal_entries::table
        .filter(journal_entries::household_id.eq(household_id))
        .filter(journal_entries::journal_id.eq(*original_id))
        .order(journal_entries::line_no)
        .select((
            journal_entries::line_no,
            journal_entries::account_id,
            journal_entries::pool_id,
            journal_entries::member_id,
            journal_entries::debit_yen,
            journal_entries::credit_yen,
            journal_entries::memo,
        ))
        .load::<(
            i32,
            Option<Uuid>,
            Option<Uuid>,
            Option<Uuid>,
            i64,
            i64,
            String,
        )>(conn)
        .await?;
    if lines.len() < 2
        || lines
            .iter()
            .map(|line| i128::from(line.4) - i128::from(line.5))
            .sum::<i128>()
            != 0
    {
        return Err(Error::Unbalanced);
    }

    let reversal_id = Uuid::now_v7();
    let reversal_source = reversal_kind.as_str();
    insert_into(journals::table)
        .values((
            journals::id.eq(reversal_id),
            journals::household_id.eq(household_id),
            journals::source_kind.eq(reversal_source),
            journals::source_id.eq(source_id),
            journals::occurred_at.eq(occurred_at),
            journals::created_by.eq(actor_id),
            journals::created_at.eq(now),
            journals::idempotency_key.eq(format!("{reversal_source}:{source_id}")),
        ))
        .execute(conn)
        .await?;
    insert_into(journal_entries::table)
        .values(
            lines
                .into_iter()
                .map(|(line_no, account, pool, member, debit, credit, memo)| {
                    (
                        journal_entries::household_id.eq(household_id),
                        journal_entries::journal_id.eq(reversal_id),
                        journal_entries::line_no.eq(line_no),
                        journal_entries::account_id.eq(account),
                        journal_entries::pool_id.eq(pool),
                        journal_entries::member_id.eq(member),
                        journal_entries::debit_yen.eq(credit),
                        journal_entries::credit_yen.eq(debit),
                        journal_entries::memo.eq(memo),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .execute(conn)
        .await?;
    Ok(reversal_id)
}
