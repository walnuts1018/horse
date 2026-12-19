use std::collections::BTreeMap;

use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{Array, Integer, Text, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::PgPool;

#[derive(Debug)]
pub enum Error {
    Invalid,
    NotFound,
    Conflict,
    Database(diesel::result::Error),
    Unavailable,
}

impl From<diesel::result::Error> for Error {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(QueryableByName)]
pub struct Rationale {
    #[diesel(sql_type = Text)]
    text: String,
    #[diesel(sql_type = Integer)]
    revision: i32,
}

impl Rationale {
    pub fn json(&self) -> Value {
        json!({ "text": self.text, "revision": self.revision })
    }
}

#[derive(QueryableByName)]
struct LinkRationale {
    #[diesel(sql_type = SqlUuid)]
    link_id: Uuid,
    #[diesel(embed)]
    rationale: Rationale,
}

pub async fn read(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    member_id: Uuid,
    link_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, Rationale>, Error> {
    if link_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = sql_query(
        "SELECT e.id AS link_id,
                COALESCE(latest.text, e.observation->>'rationale') AS text,
                COALESCE(latest.revision, 0) AS revision
         FROM evidence_links e
         JOIN household_members hm ON hm.household_id = e.household_id
         LEFT JOIN LATERAL (
             SELECT r.text, r.revision FROM evidence_link_rationale_revisions r
             WHERE r.household_id = e.household_id AND r.link_id = e.id
             ORDER BY r.revision DESC LIMIT 1
         ) latest ON true
         WHERE e.household_id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
           AND e.entity_kind = 'purchase' AND e.id = ANY($3)
           AND jsonb_typeof(e.observation->'rationale') = 'string'",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(member_id)
    .bind::<Array<SqlUuid>, _>(link_ids)
    .load::<LinkRationale>(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.link_id, row.rationale))
        .collect())
}

#[derive(QueryableByName)]
struct LockedLink {
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
    #[diesel(sql_type = Text)]
    original: String,
}

pub async fn update(
    pool: &PgPool,
    purchase_id: Uuid,
    link_id: Uuid,
    member_id: Uuid,
    expected_revision: i32,
    text: String,
) -> Result<Rationale, Error> {
    if expected_revision < 0
        || text.chars().count() > 2000
        || text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err(Error::Invalid);
    }

    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        // 同じリンクへの訂正を直列化し、最新の版を読むまで所属の解除を待たせる。
        let link = sql_query(
            "SELECT e.household_id, e.observation->>'rationale' AS original
             FROM evidence_links e
             JOIN household_members hm ON hm.household_id = e.household_id
             WHERE e.id = $1 AND e.purchase_id = $2
               AND hm.member_id = $3 AND hm.left_at IS NULL
               AND jsonb_typeof(e.observation->'rationale') = 'string'
             FOR NO KEY UPDATE OF e FOR SHARE OF hm",
        )
        .bind::<SqlUuid, _>(link_id)
        .bind::<SqlUuid, _>(purchase_id)
        .bind::<SqlUuid, _>(member_id)
        .get_result::<LockedLink>(conn)
        .await
        .optional()?
        .ok_or(Error::NotFound)?;
        let latest = sql_query(
            "SELECT text, revision FROM evidence_link_rationale_revisions
             WHERE household_id = $1 AND link_id = $2
             ORDER BY revision DESC LIMIT 1",
        )
        .bind::<SqlUuid, _>(link.household_id)
        .bind::<SqlUuid, _>(link_id)
        .get_result::<Rationale>(conn)
        .await
        .optional()?
        .unwrap_or(Rationale {
            text: link.original,
            revision: 0,
        });
        if latest.revision != expected_revision {
            return Err(Error::Conflict);
        }
        if latest.text == text {
            return Ok(latest);
        }
        let revision = latest.revision.checked_add(1).ok_or(Error::Conflict)?;
        sql_query(
            "INSERT INTO evidence_link_rationale_revisions
                (household_id, link_id, revision, text, edited_by_member_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind::<SqlUuid, _>(link.household_id)
        .bind::<SqlUuid, _>(link_id)
        .bind::<Integer, _>(revision)
        .bind::<Text, _>(&text)
        .bind::<SqlUuid, _>(member_id)
        .execute(conn)
        .await?;
        Ok(Rationale { text, revision })
    })
    .await
}
