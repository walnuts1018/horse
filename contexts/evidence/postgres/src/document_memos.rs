use std::collections::BTreeMap;

use diesel::{
    QueryableByName, sql_query,
    sql_types::{Array, Bool, Integer, Nullable, Text, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{AsyncPgConnection, PgPool};

pub const MAX_MEMOS: usize = 25;

#[derive(Debug)]
pub enum Error {
    Invalid,
    NotFound,
    Conflict,
    Unavailable,
    Database(diesel::result::Error),
}

impl From<diesel::result::Error> for Error {
    fn from(error: diesel::result::Error) -> Self {
        Error::Database(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memo {
    pub text: String,
    pub revision: i32,
    pub editable: bool,
    pub max_length: i32,
}

impl Memo {
    pub fn json(&self) -> Value {
        json!({
            "text": self.text, "revision": self.revision,
            "editable": self.editable, "maxLength": self.max_length
        })
    }
}

#[derive(Debug)]
pub struct Update {
    pub document_id: Uuid,
    pub expected_revision: i32,
    pub text: String,
}

#[derive(Clone, Copy)]
pub struct Actor<'a> {
    pub member_id: Uuid,
    pub subject: &'a str,
}

#[derive(QueryableByName)]
struct ReadRow {
    #[diesel(sql_type = SqlUuid)]
    document_id: Uuid,
    #[diesel(sql_type = Text)]
    text: String,
    #[diesel(sql_type = Integer)]
    revision: i32,
    #[diesel(sql_type = Bool)]
    editable: bool,
    #[diesel(sql_type = Integer)]
    max_length: i32,
}

pub async fn read(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
    document_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, Memo>, Error> {
    if document_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = sql_query(
        "SELECT v.document_id, v.text, v.revision, v.max_length,
                (v.kind = 'text' OR v.created_by = $2) AS editable
         FROM source_document_memos v
         JOIN household_members hm ON hm.household_id = v.household_id
         WHERE v.household_id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
           AND v.document_id = ANY($3)",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(actor_id)
    .bind::<Array<SqlUuid>, _>(document_ids)
    .load::<ReadRow>(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.document_id,
                Memo {
                    text: row.text,
                    revision: row.revision,
                    editable: row.editable,
                    max_length: row.max_length,
                },
            )
        })
        .collect())
}

pub async fn lookup(
    pool: &PgPool,
    household_id: Uuid,
    actor_id: Uuid,
    document_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, Memo>, Error> {
    let mut ids = document_ids.to_vec();
    validate_ids(&mut ids)?;
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    read(&mut conn, household_id, actor_id, &ids).await
}

#[derive(QueryableByName)]
struct LockedRow {
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
}

pub async fn update(
    pool: &PgPool,
    household_id: Option<Uuid>,
    actor: Actor<'_>,
    updates: Vec<Update>,
) -> Result<BTreeMap<Uuid, Memo>, Error> {
    let mut ids = updates
        .iter()
        .map(|update| update.document_id)
        .collect::<Vec<_>>();
    validate_ids(&mut ids)?;
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        // 原本の行を同じ順でロックしてから最新版を読むため、複数の一括更新が交差しても版を取り違えない。
        let rows = sql_query(
            "SELECT d.household_id
             FROM source_documents d
             JOIN household_members hm ON hm.household_id = d.household_id
             JOIN members m ON m.id = hm.member_id
             WHERE hm.member_id = $1 AND hm.left_at IS NULL AND m.oidc_subject = $2
               AND ($3 IS NULL OR d.household_id = $3) AND d.id = ANY($4)
             ORDER BY d.id FOR NO KEY UPDATE OF d FOR SHARE OF hm, m",
        )
        .bind::<SqlUuid, _>(actor.member_id)
        .bind::<Text, _>(actor.subject)
        .bind::<Nullable<SqlUuid>, _>(household_id)
        .bind::<Array<SqlUuid>, _>(&ids)
        .load::<LockedRow>(conn)
        .await?;
        let household = rows.as_slice().first().ok_or(Error::NotFound)?.household_id;
        if rows.len() != ids.len() || rows.iter().any(|row| row.household_id != household) {
            return Err(Error::NotFound);
        }
        let mut current = read(conn, household, actor.member_id, &ids).await?;
        for change in &updates {
            let memo = current.get(&change.document_id).ok_or(Error::NotFound)?;
            if !memo.editable {
                return Err(Error::NotFound);
            }
            if change.expected_revision < 1 {
                return Err(Error::Invalid);
            }
            if change.expected_revision != memo.revision {
                return Err(Error::Conflict);
            }
            let max_chars = memo.max_length as usize;
            if change.text.len() > max_chars * 4
                || change.text.trim().is_empty()
                || change.text.chars().count() > max_chars
                || change
                    .text
                    .chars()
                    .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
            {
                return Err(Error::Invalid);
            }
        }
        for change in updates {
            let memo = current
                .get_mut(&change.document_id)
                .ok_or(Error::NotFound)?;
            if memo.text == change.text {
                continue;
            }
            let revision = memo.revision.checked_add(1).ok_or(Error::Conflict)?;
            sql_query(
                "INSERT INTO source_document_memo_revisions
                    (household_id, document_id, revision, text, edited_by_member_id)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(change.document_id)
            .bind::<Integer, _>(revision)
            .bind::<Text, _>(&change.text)
            .bind::<SqlUuid, _>(actor.member_id)
            .execute(conn)
            .await?;
            memo.revision = revision;
            memo.text = change.text;
        }
        Ok(current)
    })
    .await
}

fn validate_ids(ids: &mut [Uuid]) -> Result<(), Error> {
    if !(1..=MAX_MEMOS).contains(&ids.len()) || ids.iter().any(Uuid::is_nil) {
        return Err(Error::Invalid);
    }
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(Error::Invalid);
    }
    Ok(())
}
