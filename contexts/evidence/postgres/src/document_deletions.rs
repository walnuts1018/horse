use chrono::{DateTime, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{BigInt, Bool, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use uuid::Uuid;

use crate::PgPool;

pub struct Actor<'a> {
    pub member_id: Uuid,
    pub subject: &'a str,
}

pub struct DocumentRef {
    pub household_id: Option<Uuid>,
    pub document_id: Uuid,
}

pub struct Approval<'a> {
    pub preview_digest: &'a str,
    pub summary: &'a str,
}

pub struct Preview {
    pub household_name: String,
    pub display_name: String,
    pub filename: String,
    pub source_kind: String,
    pub mime_type: String,
    pub observation_count: i64,
    pub observation_history_count: i64,
    pub has_memo: bool,
    pub memo_revision_count: i64,
    pub summary: String,
    pub expires_at: DateTime<Utc>,
}

pub struct Deleted {
    pub object_key: String,
    pub analysis_object_key: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub enum Blocked {
    Evidence,
    ConfirmationHistory,
    Attachment,
}

#[derive(Debug)]
pub enum Error {
    NotFound,
    Blocked(Blocked),
    StalePreview,
    TooManyPreviews,
    Unavailable,
    Database(DieselError),
}

impl From<DieselError> for Error {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

#[derive(QueryableByName)]
struct LockedHousehold {
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
    #[diesel(sql_type = Text)]
    name: String,
}

#[derive(QueryableByName)]
struct LockedMembership {
    #[diesel(sql_type = Timestamptz)]
    joined_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct LockedDocument {
    #[diesel(sql_type = Text)]
    display_name: String,
    #[diesel(sql_type = Text)]
    object_key: String,
    #[diesel(sql_type = Nullable<Text>)]
    analysis_object_key: Option<String>,
    #[diesel(sql_type = Text)]
    filename: String,
    #[diesel(sql_type = Text)]
    source_kind: String,
    #[diesel(sql_type = Text)]
    mime_type: String,
    #[diesel(sql_type = Text)]
    fingerprint: String,
}

struct LockedTarget {
    household: LockedHousehold,
    membership: LockedMembership,
    document: LockedDocument,
}

#[derive(QueryableByName)]
struct DeletionState {
    #[diesel(sql_type = Bool)]
    has_evidence: bool,
    #[diesel(sql_type = Bool)]
    has_confirmations: bool,
    #[diesel(sql_type = Bool)]
    has_attachments: bool,
    #[diesel(sql_type = BigInt)]
    observation_count: i64,
    #[diesel(sql_type = BigInt)]
    observation_history_count: i64,
    #[diesel(sql_type = Bool)]
    has_memo: bool,
    #[diesel(sql_type = BigInt)]
    memo_revision_count: i64,
    #[diesel(sql_type = Text)]
    fingerprint: String,
}

#[derive(QueryableByName)]
struct Expiry {
    #[diesel(sql_type = Timestamptz)]
    expires_at: DateTime<Utc>,
}

pub async fn preview(
    pool: &PgPool,
    actor: Actor<'_>,
    target: DocumentRef,
    preview_digest: &str,
) -> Result<Preview, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        let locked = lock_target(conn, &actor, &target).await?;
        let state = read_state(conn, &locked, target.document_id).await?;
        let summary = summarize(&locked, &state);
        // 資料ごとのロックでは同じ人が別々の資料のプレビューを同時に発行できるため、発行枠の確認は家計簿と利用者の組ごとに直列化する。
        sql_query(
            "SELECT pg_advisory_xact_lock(hashtextextended(
                'mcp-document-deletion:' || $1::text || ':' || $2::text, 0
             ))",
        )
        .bind::<SqlUuid, _>(locked.household.household_id)
        .bind::<SqlUuid, _>(actor.member_id)
        .execute(conn)
        .await?;
        sql_query(
            "DELETE FROM mcp_document_deletion_previews WHERE preview_digest IN (
                 SELECT preview_digest FROM mcp_document_deletion_previews
                 WHERE expires_at <= clock_timestamp() ORDER BY expires_at LIMIT 100
                 FOR UPDATE SKIP LOCKED
             )",
        )
        .execute(conn)
        .await?;
        let expires_at = sql_query(
            "INSERT INTO mcp_document_deletion_previews
                (preview_digest, household_id, member_id, membership_joined_at, document_id,
                 fingerprint, expires_at)
             SELECT $1, $2, $3, $4, $5, $6, clock_timestamp() + INTERVAL '5 minutes'
             WHERE (SELECT count(*) FROM mcp_document_deletion_previews WHERE household_id = $2
                    AND member_id = $3 AND expires_at > clock_timestamp()) < 16
             RETURNING expires_at",
        )
        .bind::<Text, _>(preview_digest)
        .bind::<SqlUuid, _>(locked.household.household_id)
        .bind::<SqlUuid, _>(actor.member_id)
        .bind::<Timestamptz, _>(locked.membership.joined_at)
        .bind::<SqlUuid, _>(target.document_id)
        .bind::<Text, _>(&state.fingerprint)
        .get_result::<Expiry>(conn)
        .await
        .optional()?
        .ok_or(Error::TooManyPreviews)?
        .expires_at;
        Ok(Preview {
            household_name: locked.household.name,
            display_name: locked.document.display_name,
            filename: locked.document.filename,
            source_kind: locked.document.source_kind,
            mime_type: locked.document.mime_type,
            observation_count: state.observation_count,
            observation_history_count: state.observation_history_count,
            has_memo: state.has_memo,
            memo_revision_count: state.memo_revision_count,
            summary,
            expires_at,
        })
    })
    .await
}

pub async fn delete_web(
    pool: &PgPool,
    actor: Actor<'_>,
    document_id: Uuid,
) -> Result<Deleted, Error> {
    delete(
        pool,
        actor,
        DocumentRef {
            household_id: None,
            document_id,
        },
        None,
    )
    .await
}

pub async fn delete_approved(
    pool: &PgPool,
    actor: Actor<'_>,
    household_id: Uuid,
    document_id: Uuid,
    approval: Approval<'_>,
) -> Result<Deleted, Error> {
    delete(
        pool,
        actor,
        DocumentRef {
            household_id: Some(household_id),
            document_id,
        },
        Some(approval),
    )
    .await
}

async fn delete(
    pool: &PgPool,
    actor: Actor<'_>,
    target: DocumentRef,
    approval: Option<Approval<'_>>,
) -> Result<Deleted, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        let locked = lock_target(conn, &actor, &target).await?;
        let state = read_state(conn, &locked, target.document_id).await?;
        if let Some(approval) = approval {
            if approval.summary != summarize(&locked, &state) {
                return Err(Error::StalePreview);
            }
            let consumed = sql_query(
                "DELETE FROM mcp_document_deletion_previews
                 WHERE preview_digest = $1 AND household_id = $2 AND member_id = $3
                   AND membership_joined_at = $4 AND document_id = $5 AND fingerprint = $6
                   AND expires_at > clock_timestamp()",
            )
            .bind::<Text, _>(approval.preview_digest)
            .bind::<SqlUuid, _>(locked.household.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .bind::<Timestamptz, _>(locked.membership.joined_at)
            .bind::<SqlUuid, _>(target.document_id)
            .bind::<Text, _>(&state.fingerprint)
            .execute(conn)
            .await?;
            if consumed != 1 {
                return Err(Error::StalePreview);
            }
        }
        let deleted = sql_query("DELETE FROM source_documents WHERE household_id = $1 AND id = $2")
            .bind::<SqlUuid, _>(locked.household.household_id)
            .bind::<SqlUuid, _>(target.document_id)
            .execute(conn)
            .await?;
        if deleted != 1 {
            return Err(Error::NotFound);
        }
        Ok(Deleted {
            object_key: locked.document.object_key,
            analysis_object_key: locked.document.analysis_object_key,
        })
    })
    .await
}

async fn lock_target(
    conn: &mut AsyncPgConnection,
    actor: &Actor<'_>,
    target: &DocumentRef,
) -> Result<LockedTarget, Error> {
    // 明細の登録・変更は家計簿の所属をロックしてから資料をロックするため、削除でも順序を揃える。
    let household = sql_query(
        "SELECT h.id AS household_id, h.name
         FROM households h
         WHERE ($1 IS NULL OR h.id = $1)
           AND EXISTS (SELECT 1 FROM source_documents d WHERE d.household_id = h.id AND d.id = $2)
           AND EXISTS (
               SELECT 1 FROM household_members hm JOIN members m ON m.id = hm.member_id
               WHERE hm.household_id = h.id AND hm.member_id = $3
                 AND hm.left_at IS NULL AND m.oidc_subject = $4
           )
         FOR SHARE OF h",
    )
    .bind::<Nullable<SqlUuid>, _>(target.household_id)
    .bind::<SqlUuid, _>(target.document_id)
    .bind::<SqlUuid, _>(actor.member_id)
    .bind::<Text, _>(actor.subject)
    .get_result::<LockedHousehold>(conn)
    .await
    .optional()?
    .ok_or(Error::NotFound)?;
    let membership = sql_query(
        "SELECT hm.joined_at
         FROM household_members hm JOIN members m ON hm.member_id = m.id
         WHERE hm.household_id = $1 AND hm.member_id = $2
           AND hm.left_at IS NULL AND m.oidc_subject = $3
         FOR SHARE OF hm, m",
    )
    .bind::<SqlUuid, _>(household.household_id)
    .bind::<SqlUuid, _>(actor.member_id)
    .bind::<Text, _>(actor.subject)
    .get_result::<LockedMembership>(conn)
    .await
    .optional()?
    .ok_or(Error::NotFound)?;
    let document = sql_query(
        "SELECT COALESCE(NULLIF(d.metadata->>'evidenceTitle', ''), d.original_filename) AS display_name,
                d.object_key, d.analysis_object_key, d.original_filename AS filename,
                d.source_kind, d.mime_type,
                encode(sha256(convert_to(to_jsonb(d)::text, 'UTF8')), 'hex') AS fingerprint
         FROM source_documents d WHERE d.household_id = $1 AND d.id = $2
         FOR UPDATE OF d",
    )
    .bind::<SqlUuid, _>(household.household_id)
    .bind::<SqlUuid, _>(target.document_id)
    .get_result::<LockedDocument>(conn)
    .await
    .optional()?
    .ok_or(Error::NotFound)?;
    Ok(LockedTarget {
        household,
        membership,
        document,
    })
}

async fn read_state(
    conn: &mut AsyncPgConnection,
    locked: &LockedTarget,
    id: Uuid,
) -> Result<DeletionState, Error> {
    let state = sql_query(
        "WITH observations AS (
             SELECT count(*) AS count,
                    jsonb_agg(jsonb_build_array(id, source_hash) ORDER BY id) AS identities
             FROM source_observations WHERE household_id = $1 AND source_document_id = $2
         ), actions AS (
             SELECT count(*) AS count,
                    string_agg(encode(sha256(convert_to(to_jsonb(a)::text, 'UTF8')), 'hex'),
                               '' ORDER BY a.id) AS history
             FROM source_observation_actions a WHERE household_id = $1 AND document_id = $2
         ), memo AS (
             SELECT count(*) AS count,
                    string_agg(encode(sha256(convert_to(to_jsonb(m)::text, 'UTF8')), 'hex'),
                               '' ORDER BY m.revision) AS history
             FROM source_document_memo_revisions m WHERE household_id = $1 AND document_id = $2
         )
         SELECT EXISTS (SELECT 1 FROM evidence_links
                        WHERE household_id = $1 AND source_document_id = $2) AS has_evidence,
                EXISTS (SELECT 1 FROM source_confirmations
                        WHERE household_id = $1 AND source_document_id = $2) AS has_confirmations,
                EXISTS (SELECT 1 FROM source_document_attachments
                        WHERE household_id = $1 AND
                          (parent_document_id = $2 OR child_document_id = $2)) AS has_attachments,
                observations.count AS observation_count,
                actions.count AS observation_history_count,
                EXISTS (SELECT 1 FROM source_document_memos
                        WHERE household_id = $1 AND document_id = $2) AS has_memo,
                memo.count AS memo_revision_count,
                encode(sha256(convert_to(jsonb_build_array($3::text, memo.history,
                      observations.identities, actions.history)::text, 'UTF8')), 'hex') AS fingerprint
         FROM observations CROSS JOIN actions CROSS JOIN memo",
    )
    .bind::<SqlUuid, _>(locked.household.household_id)
    .bind::<SqlUuid, _>(id)
    .bind::<Text, _>(&locked.document.fingerprint)
    .get_result::<DeletionState>(conn)
    .await?;
    let blocked = if state.has_evidence {
        Some(Blocked::Evidence)
    } else if state.has_confirmations {
        Some(Blocked::ConfirmationHistory)
    } else if state.has_attachments {
        Some(Blocked::Attachment)
    } else {
        None
    };
    if let Some(reason) = blocked {
        return Err(Error::Blocked(reason));
    }
    Ok(state)
}

fn summarize(locked: &LockedTarget, state: &DeletionState) -> String {
    let memo = if state.has_memo { "included" } else { "none" };
    format!(
        "Remove saved unlinked evidence \"{}\" (file \"{}\") from household \"{}\". This also removes its unlinked statement lines ({}), statement history entries ({}), and memo revisions ({}). Current memo: {memo}.",
        locked.document.display_name.escape_debug(),
        locked.document.filename.escape_debug(),
        locked.household.name.escape_debug(),
        state.observation_count,
        state.observation_history_count,
        state.memo_revision_count,
    )
}
