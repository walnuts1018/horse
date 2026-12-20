use diesel::{
    QueryableByName, sql_query,
    sql_types::{Bool, Integer, Nullable, Text, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AsyncPgConnection, PgPool,
    document_memos::{self, Actor, lock_documents},
};

pub const TITLE_MAX_CHARS: usize = 240;
pub const TITLE: &str =
    "COALESCE(source_documents.metadata->>'evidenceTitle', source_documents.original_filename)";
pub const REVISION: &str = "COALESCE((source_documents.metadata->>'evidenceRevision')::integer, 1)";
pub const KIND_EDITABLE: &str = "
    NOT starts_with(source_documents.object_key, 'inline:')
    AND NOT EXISTS (
        SELECT 1 FROM source_observations o WHERE o.household_id = source_documents.household_id
          AND o.source_document_id = source_documents.id
    )
    AND NOT EXISTS (
        SELECT 1 FROM source_confirmations c WHERE c.household_id = source_documents.household_id
          AND c.source_document_id = source_documents.id
    )
    AND NOT EXISTS (
        SELECT 1 FROM evidence_links e WHERE e.household_id = source_documents.household_id
          AND e.source_document_id = source_documents.id
    )
    AND NOT EXISTS (
        SELECT 1 FROM source_document_attachments a
        WHERE a.household_id = source_documents.household_id
          AND source_documents.id IN (a.parent_document_id, a.child_document_id)
    )";

#[derive(Debug)]
pub enum Error {
    Access(document_memos::Error),
    Invalid,
    Conflict,
    VersionRequired,
    SourceInUse,
    Unavailable,
    Database(diesel::result::Error),
}

impl From<diesel::result::Error> for Error {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

pub struct Update {
    pub document_id: Uuid,
    pub expected_revision: i32,
    pub title: Option<String>,
    pub source_kind: Option<String>,
}

#[derive(QueryableByName)]
pub struct Metadata {
    #[diesel(sql_type = Text)]
    pub title: String,
    #[diesel(sql_type = Text)]
    pub source_kind: String,
    #[diesel(sql_type = Integer)]
    pub metadata_revision: i32,
    #[diesel(sql_type = Bool)]
    pub source_kind_editable: bool,
    #[diesel(sql_type = Text)]
    original_filename: String,
    #[diesel(sql_type = Bool)]
    has_metadata_history: bool,
}

impl Metadata {
    pub fn json(&self) -> Value {
        json!({
            "title": self.title,
            "source_kind": self.source_kind,
            "metadata_revision": self.metadata_revision,
            "source_kind_editable": self.source_kind_editable,
        })
    }
}

pub async fn update(
    pool: &PgPool,
    household: Option<Uuid>,
    actor: Actor<'_>,
    change: Update,
) -> Result<Metadata, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        update_in_transaction(
            conn,
            household,
            actor,
            change.document_id,
            Some(change.expected_revision),
            change.title,
            change.source_kind,
        )
        .await
    })
    .await
}

pub(crate) async fn update_in_transaction(
    conn: &mut AsyncPgConnection,
    household: Option<Uuid>,
    actor: Actor<'_>,
    document_id: Uuid,
    expected_revision: Option<i32>,
    title: Option<String>,
    source_kind: Option<String>,
) -> Result<Metadata, Error> {
    let title = title.as_deref().map(str::trim);
    if document_id.is_nil()
        || expected_revision.is_some_and(|revision| revision < 1)
        || title.is_none() && source_kind.is_none()
        || title.is_some_and(|value| {
            value.len() > TITLE_MAX_CHARS * 4
                || value.chars().count() > TITLE_MAX_CHARS
                || value.chars().any(char::is_control)
        })
        || source_kind
            .as_deref()
            .is_some_and(|kind| !matches!(kind, "receipt" | "order" | "email" | "card" | "bank"))
    {
        return Err(Error::Invalid);
    }
    let household = lock_documents(conn, household, actor, &[document_id])
        .await
        .map_err(Error::Access)?;
    let fields = format!(
        "{TITLE} AS title, source_kind, {REVISION} AS metadata_revision,
         ({KIND_EDITABLE}) AS source_kind_editable, original_filename,
         (metadata ?| ARRAY['evidenceTitle', 'uploadedSourceKind', 'evidenceRevision']) AS has_metadata_history"
    );
    let current = sql_query(format!(
        "SELECT {fields} FROM source_documents WHERE household_id = $1 AND id = $2"
    ))
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(document_id)
    .get_result::<Metadata>(conn)
    .await?;
    if expected_revision.is_some_and(|expected| expected != current.metadata_revision) {
        return Err(Error::Conflict);
    }
    let kind = source_kind
        .as_deref()
        .filter(|kind| *kind != current.source_kind);
    if kind.is_some() && !current.source_kind_editable {
        return Err(Error::SourceInUse);
    }
    let title = title.filter(|value| {
        let displayed = if value.is_empty() {
            current.original_filename.as_str()
        } else {
            *value
        };
        displayed != current.title
    });
    if title.is_none() && kind.is_none() {
        return Ok(current);
    }
    // 版なしの再登録は古い要求と区別できないため、未使用で表示名・種別をまだ設定していない原本だけ更新できる。
    if expected_revision.is_none()
        && (current.has_metadata_history || !current.source_kind_editable)
    {
        return Err(Error::VersionRequired);
    }
    let next = current
        .metadata_revision
        .checked_add(1)
        .ok_or(Error::Conflict)?;
    let updated = sql_query(format!(
        "UPDATE source_documents
         SET source_kind = COALESCE($4, source_kind),
             metadata = CASE WHEN $3::text IS NULL THEN metadata
                             WHEN $3 = '' THEN metadata - 'evidenceTitle'
                             ELSE metadata || jsonb_build_object('evidenceTitle', $3) END
                 || jsonb_build_object('evidenceRevision', $5::integer)
                 || CASE WHEN $4::text IS NOT NULL AND NOT (metadata ? 'uploadedSourceKind')
                         THEN jsonb_build_object('uploadedSourceKind', source_kind)
                         ELSE '{{}}'::jsonb END
         WHERE household_id = $1 AND id = $2
         RETURNING {fields}"
    ))
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(document_id)
    .bind::<Nullable<Text>, _>(title)
    .bind::<Nullable<Text>, _>(kind)
    .bind::<Integer, _>(next)
    .get_result::<Metadata>(conn)
    .await?;
    Ok(updated)
}
