use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{Bool, Integer, Nullable, Text, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use uuid::Uuid;

use crate::{
    PgPool,
    document_memos::{Error, Memo},
};

pub const MAX_LENGTH: i32 = 16_000;

#[derive(QueryableByName)]
struct CurrentMemo {
    #[diesel(sql_type = Text)]
    text: String,
    #[diesel(sql_type = Integer)]
    revision: i32,
    #[diesel(sql_type = Bool)]
    editable: bool,
}

#[derive(QueryableByName)]
struct Household {
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
}

pub async fn read(pool: &PgPool, purchase_id: Uuid, member_id: Uuid) -> Result<Memo, Error> {
    read_matching(pool, purchase_id, member_id, None).await
}

pub async fn read_in_household(
    pool: &PgPool,
    purchase_id: Uuid,
    member_id: Uuid,
    household_id: Uuid,
) -> Result<Memo, Error> {
    read_matching(pool, purchase_id, member_id, Some(household_id)).await
}

async fn read_matching(
    pool: &PgPool,
    purchase_id: Uuid,
    member_id: Uuid,
    household_id: Option<Uuid>,
) -> Result<Memo, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    let row = sql_query(
        "SELECT COALESCE(latest.text, '') AS text, COALESCE(latest.revision, 0) AS revision,
                p.review_status <> 'deleted' AS editable
         FROM purchases p
         JOIN household_members hm ON hm.household_id = p.household_id
         LEFT JOIN LATERAL (
             SELECT m.text, m.revision FROM purchase_memo_revisions m
             WHERE m.household_id = p.household_id AND m.purchase_id = p.id
             ORDER BY m.revision DESC LIMIT 1
         ) latest ON true
         WHERE p.id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
           AND ($3 IS NULL OR p.household_id = $3)",
    )
    .bind::<SqlUuid, _>(purchase_id)
    .bind::<SqlUuid, _>(member_id)
    .bind::<Nullable<SqlUuid>, _>(household_id)
    .get_result::<CurrentMemo>(&mut *conn)
    .await
    .optional()?
    .ok_or(Error::NotFound)?;
    Ok(Memo {
        text: row.text,
        revision: row.revision,
        editable: row.editable,
        max_length: MAX_LENGTH,
    })
}

pub async fn update(
    pool: &PgPool,
    purchase_id: Uuid,
    member_id: Uuid,
    expected_revision: i32,
    text: String,
) -> Result<Memo, Error> {
    update_matching(pool, purchase_id, member_id, None, expected_revision, text).await
}

pub async fn update_in_household(
    pool: &PgPool,
    purchase_id: Uuid,
    member_id: Uuid,
    household_id: Uuid,
    expected_revision: i32,
    text: String,
) -> Result<Memo, Error> {
    update_matching(
        pool,
        purchase_id,
        member_id,
        Some(household_id),
        expected_revision,
        text,
    )
    .await
}

async fn update_matching(
    pool: &PgPool,
    purchase_id: Uuid,
    member_id: Uuid,
    household_id: Option<Uuid>,
    expected_revision: i32,
    text: String,
) -> Result<Memo, Error> {
    if expected_revision < 0
        || text.chars().count() > MAX_LENGTH as usize
        || text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err(Error::Invalid);
    }
    let text = if text.trim().is_empty() {
        String::new()
    } else {
        text
    };
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        // 初回のメモにはロックするメモ行がないため、会計と所属をロックした後に最新版を取得する。
        let household = sql_query(
            "SELECT p.household_id FROM purchases p
             JOIN household_members hm ON hm.household_id = p.household_id
             WHERE p.id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
               AND ($3 IS NULL OR p.household_id = $3)
               AND p.review_status <> 'deleted'
             FOR NO KEY UPDATE OF p FOR SHARE OF hm",
        )
        .bind::<SqlUuid, _>(purchase_id)
        .bind::<SqlUuid, _>(member_id)
        .bind::<Nullable<SqlUuid>, _>(household_id)
        .get_result::<Household>(conn)
        .await
        .optional()?
        .ok_or(Error::NotFound)?;
        let current = sql_query(
            "SELECT text, revision, true AS editable FROM purchase_memo_revisions
             WHERE household_id = $1 AND purchase_id = $2 ORDER BY revision DESC LIMIT 1",
        )
        .bind::<SqlUuid, _>(household.household_id)
        .bind::<SqlUuid, _>(purchase_id)
        .get_result::<CurrentMemo>(conn)
        .await
        .optional()?;
        let revision = current.as_ref().map_or(0, |memo| memo.revision);
        if revision != expected_revision {
            return Err(Error::Conflict);
        }
        if current.as_ref().map_or("", |memo| memo.text.as_str()) == text {
            return Ok(Memo {
                text,
                revision,
                editable: true,
                max_length: MAX_LENGTH,
            });
        }
        let next_revision = revision.checked_add(1).ok_or(Error::Conflict)?;
        sql_query(
            "INSERT INTO purchase_memo_revisions
                (household_id, purchase_id, revision, text, edited_by_member_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind::<SqlUuid, _>(household.household_id)
        .bind::<SqlUuid, _>(purchase_id)
        .bind::<Integer, _>(next_revision)
        .bind::<Text, _>(&text)
        .bind::<SqlUuid, _>(member_id)
        .execute(conn)
        .await?;
        Ok(Memo {
            text,
            revision: next_revision,
            editable: true,
            max_length: MAX_LENGTH,
        })
    })
    .await
}
