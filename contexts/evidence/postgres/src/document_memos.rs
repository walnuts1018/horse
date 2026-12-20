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
struct EditableMemoRow {
    #[diesel(sql_type = SqlUuid)]
    document_id: Uuid,
    #[diesel(sql_type = Text)]
    name: String,
    #[diesel(sql_type = Text)]
    text: String,
    #[diesel(sql_type = Integer)]
    revision: i32,
    #[diesel(sql_type = Integer)]
    max_length: i32,
}

pub async fn list_editable(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
    search: &str,
    after: Option<Uuid>,
) -> Result<Value, Error> {
    let rows = sql_query(
        "SELECT v.document_id, COALESCE(d.metadata->>'evidenceTitle', d.original_filename) AS name,
                v.text, v.revision, v.max_length
         FROM source_document_memos v
         JOIN source_documents d ON d.household_id = v.household_id AND d.id = v.document_id
         JOIN household_members hm ON hm.household_id = v.household_id
         WHERE v.household_id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
           AND (v.kind = 'text' OR v.created_by = $2)
           AND ($3 IS NULL OR v.document_id < $3)
           AND ($4 = '' OR strpos(lower(COALESCE(d.metadata->>'evidenceTitle', d.original_filename)),
                                  lower($4)) > 0)
         ORDER BY v.document_id DESC LIMIT $5",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(actor_id)
    .bind::<Nullable<SqlUuid>, _>(after)
    .bind::<Text, _>(search)
    .bind::<diesel::sql_types::BigInt, _>((MAX_MEMOS + 1) as i64)
    .load::<EditableMemoRow>(conn)
    .await?;
    let next_cursor = if rows.len() > MAX_MEMOS {
        rows.get(MAX_MEMOS - 1).map(|row| row.document_id)
    } else {
        None
    };
    let memos = rows
        .into_iter()
        .take(MAX_MEMOS)
        .map(|row| {
            json!({
                "documentId": row.document_id,
                "name": row.name,
                "memo": Memo {
                    text: row.text,
                    revision: row.revision,
                    editable: true,
                    max_length: row.max_length,
                }.json(),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({"memos": memos, "nextCursor": next_cursor, "maximum": MAX_MEMOS}))
}

#[derive(QueryableByName)]
struct PurchaseMemoRow {
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    document_id: Option<Uuid>,
    #[diesel(sql_type = Text)]
    text: String,
    #[diesel(sql_type = Integer)]
    revision: i32,
    #[diesel(sql_type = Bool)]
    editable: bool,
    #[diesel(sql_type = Integer)]
    max_length: i32,
}

pub struct PurchaseMemos {
    pub purchases: BTreeMap<Uuid, Vec<Uuid>>,
    pub memos: BTreeMap<Uuid, Memo>,
    pub next_cursor: Option<PurchaseMemoCursor>,
}

#[derive(Clone, Copy)]
pub struct PurchaseMemoCursor {
    pub purchase_id: Uuid,
    pub document_id: Option<Uuid>,
}

pub async fn lookup_purchases(
    pool: &PgPool,
    household_id: Uuid,
    actor_id: Uuid,
    purchase_ids: &[Uuid],
    cursor: Option<PurchaseMemoCursor>,
) -> Result<PurchaseMemos, Error> {
    let mut ids = purchase_ids.to_vec();
    validate_ids(&mut ids)?;
    if cursor.is_some_and(|cursor| !ids.contains(&cursor.purchase_id)) {
        return Err(Error::Invalid);
    }
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    let rows = sql_query(
        "SELECT p.id AS purchase_id, linked.document_id,
                COALESCE(linked.text, '') AS text, COALESCE(linked.revision, 0) AS revision,
                COALESCE(linked.kind = 'text' OR linked.created_by = $2, false) AS editable,
                COALESCE(linked.max_length, 0) AS max_length
         FROM purchases p
         JOIN household_members hm ON hm.household_id = p.household_id
         LEFT JOIN LATERAL (
             SELECT DISTINCT v.document_id, v.text, v.revision, v.kind, v.created_by, v.max_length
             FROM evidence_links l
             JOIN source_document_memos v
               ON v.household_id = l.household_id AND v.document_id = l.source_document_id
             WHERE l.household_id = p.household_id AND l.entity_kind = 'purchase' AND l.entity_id = p.id
         ) linked ON true
         WHERE p.household_id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
           AND p.id = ANY($3)
           AND ($4 IS NULL OR (p.id, COALESCE(linked.document_id, '00000000-0000-0000-0000-000000000000'::uuid))
                    > ($4, COALESCE($5, '00000000-0000-0000-0000-000000000000'::uuid)))
         ORDER BY p.id, linked.document_id
         LIMIT $6",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(actor_id)
    .bind::<Array<SqlUuid>, _>(&ids)
    .bind::<Nullable<SqlUuid>, _>(cursor.map(|cursor| cursor.purchase_id))
    .bind::<Nullable<SqlUuid>, _>(cursor.and_then(|cursor| cursor.document_id))
    .bind::<diesel::sql_types::BigInt, _>((MAX_MEMOS + 1) as i64)
    .load::<PurchaseMemoRow>(&mut *conn)
    .await?;
    let next_cursor = if rows.len() > MAX_MEMOS {
        rows.get(MAX_MEMOS - 1).map(|row| PurchaseMemoCursor {
            purchase_id: row.purchase_id,
            document_id: row.document_id,
        })
    } else {
        None
    };
    let mut purchases: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    let mut memos = BTreeMap::new();
    for row in rows.into_iter().take(MAX_MEMOS) {
        let documents = purchases.entry(row.purchase_id).or_default();
        if let Some(document_id) = row.document_id {
            documents.push(document_id);
            memos.entry(document_id).or_insert(Memo {
                text: row.text,
                revision: row.revision,
                editable: row.editable,
                max_length: row.max_length,
            });
        }
    }
    Ok(PurchaseMemos {
        purchases,
        memos,
        next_cursor,
    })
}

#[derive(QueryableByName)]
struct LockedRow {
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
}

pub(crate) async fn lock_documents(
    conn: &mut AsyncPgConnection,
    household_id: Option<Uuid>,
    actor: Actor<'_>,
    ids: &[Uuid],
) -> Result<Uuid, Error> {
    // 同じ順で文書を排他ロックし、メモの一括編集や原本を参照する明細登録との競合を避ける。
    let rows = sql_query(
        "SELECT d.household_id
         FROM source_documents d
         JOIN household_members hm ON hm.household_id = d.household_id
         JOIN members m ON m.id = hm.member_id
         WHERE hm.member_id = $1 AND hm.left_at IS NULL AND m.oidc_subject = $2
           AND ($3::uuid IS NULL OR d.household_id = $3) AND d.id = ANY($4)
         ORDER BY d.id FOR UPDATE OF d FOR SHARE OF hm, m",
    )
    .bind::<SqlUuid, _>(actor.member_id)
    .bind::<Text, _>(actor.subject)
    .bind::<Nullable<SqlUuid>, _>(household_id)
    .bind::<Array<SqlUuid>, _>(ids)
    .load::<LockedRow>(conn)
    .await?;
    let household = rows.as_slice().first().ok_or(Error::NotFound)?.household_id;
    if rows.len() != ids.len() || rows.iter().any(|row| row.household_id != household) {
        return Err(Error::NotFound);
    }
    Ok(household)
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
        let household = lock_documents(conn, household_id, actor, &ids).await?;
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
