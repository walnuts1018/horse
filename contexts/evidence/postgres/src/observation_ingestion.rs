use chrono::{DateTime, NaiveDate, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{BigInt, Date, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{PgPool, document_registration::register_document_in_transaction};
use evidence_application::RegisterDocumentCommand;

pub const INLINE_OBJECT_PREFIX: &str = "inline:";

// 不正な日付文字列を直接変換すると一覧全体を取得できなくなるため、形式と実在日を確認してから変換する。
const OBSERVATION_OCCURRED_ON_SQL: &str = "CASE
    WHEN (raw_observation->'data'->>'occurred_on') ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$'
     AND pg_input_is_valid(raw_observation->'data'->>'occurred_on', 'date')
    THEN (raw_observation->'data'->>'occurred_on')::date END";

pub fn observation_occurred_on() -> diesel::expression::SqlLiteral<Nullable<Date>> {
    diesel::dsl::sql(OBSERVATION_OCCURRED_ON_SQL)
}

pub fn observation_is_ignored() -> diesel::expression::SqlLiteral<diesel::sql_types::Bool> {
    diesel::dsl::sql(
        "(SELECT action FROM source_observation_actions
          WHERE household_id = source_observations.household_id
            AND observation_id = source_observations.id
          ORDER BY created_at DESC, id DESC LIMIT 1) IS NOT DISTINCT FROM 'ignore'",
    )
}

pub struct Principal<'a> {
    pub household_id: Uuid,
    pub member_id: Uuid,
    pub subject: &'a str,
}

#[derive(Debug)]
pub enum Error {
    NotFound,
    Conflict,
    Pool,
    Database(DieselError),
    Document(crate::document_registration::RegisterDocumentError),
    Metadata(crate::document_metadata::Error),
}

impl From<DieselError> for Error {
    fn from(error: DieselError) -> Self {
        match error {
            DieselError::NotFound => Self::NotFound,
            DieselError::DatabaseError(diesel::result::DatabaseErrorKind::UniqueViolation, _) => {
                Self::Conflict
            }
            other => Self::Database(other),
        }
    }
}

#[derive(QueryableByName)]
struct IdRow {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
}

pub async fn authorize(
    conn: &mut AsyncPgConnection,
    principal: &Principal<'_>,
) -> Result<(), Error> {
    sql_query(
        "SELECT hm.member_id AS id FROM household_members hm
         JOIN members m ON m.id = hm.member_id
         WHERE hm.household_id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
           AND m.oidc_subject = $3 FOR SHARE OF hm, m",
    )
    .bind::<SqlUuid, _>(principal.household_id)
    .bind::<SqlUuid, _>(principal.member_id)
    .bind::<Text, _>(principal.subject)
    .get_result::<IdRow>(conn)
    .await?;
    Ok(())
}

async fn require_document(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    document_id: Uuid,
) -> Result<(), Error> {
    sql_query(
        "SELECT id FROM source_documents
         WHERE household_id = $1 AND id = $2 FOR KEY SHARE",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(document_id)
    .get_result::<IdRow>(conn)
    .await?;
    Ok(())
}

pub enum RegisterEvidence {
    Uploaded {
        document_id: Uuid,
        title: Option<String>,
        source_kind: Option<String>,
    },
    Inline {
        source_kind: String,
        title: String,
        hash: String,
        content: Value,
    },
}

#[derive(QueryableByName)]
pub struct RegisteredEvidence {
    #[diesel(sql_type = SqlUuid)]
    pub document_id: Uuid,
    #[diesel(sql_type = Text)]
    pub title: String,
    #[diesel(sql_type = Text)]
    pub source_kind: String,
    #[diesel(sql_type = diesel::sql_types::Integer)]
    pub metadata_revision: i32,
}

pub async fn register_evidence(
    pool: &PgPool,
    principal: Principal<'_>,
    input: RegisterEvidence,
) -> Result<(RegisteredEvidence, bool), Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Pool)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        authorize(conn, &principal).await?;
        let (document_id, created) = match input {
            RegisterEvidence::Uploaded {
                document_id,
                title,
                source_kind,
            } => {
                if title.is_some() || source_kind.is_some() {
                    let stored = crate::document_metadata::update_in_transaction(
                        conn,
                        Some(principal.household_id),
                        crate::document_memos::Actor {
                            member_id: principal.member_id,
                            subject: principal.subject,
                        },
                        document_id,
                        None,
                        title,
                        source_kind,
                    )
                    .await
                    .map_err(Error::Metadata)?;
                    return Ok((
                        RegisteredEvidence {
                            document_id,
                            title: stored.title,
                            source_kind: stored.source_kind,
                            metadata_revision: stored.metadata_revision,
                        },
                        false,
                    ));
                }
                (document_id, false)
            }
            RegisterEvidence::Inline {
                source_kind,
                title,
                hash,
                content,
            } => {
                let stored = register_document_in_transaction(
                    conn,
                    RegisterDocumentCommand {
                        household_id: principal.household_id,
                        created_by: principal.member_id,
                        object_key: format!(
                            "{INLINE_OBJECT_PREFIX}{}:{hash}",
                            principal.household_id
                        ),
                        sha256: hash,
                        mime_type: "text/plain".to_owned(),
                        source_kind,
                        original_filename: title,
                        metadata: content,
                    },
                )
                .await
                .map_err(Error::Document)?;
                (stored.document_id, !stored.duplicate)
            }
        };
        let stored = sql_query(format!(
            "SELECT id AS document_id, {title} AS title, source_kind, {revision} AS metadata_revision
             FROM source_documents WHERE household_id = $1 AND id = $2 FOR KEY SHARE",
            title = crate::document_metadata::TITLE,
            revision = crate::document_metadata::REVISION,
        ))
        .bind::<SqlUuid, _>(principal.household_id)
        .bind::<SqlUuid, _>(document_id)
        .get_result::<RegisteredEvidence>(conn)
        .await?;
        Ok((stored, created))
    })
    .await
}

#[derive(Clone, Copy)]
pub enum EvidenceLinkOrigin {
    Web,
    Mcp,
}

impl EvidenceLinkOrigin {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Mcp => "mcp",
        }
    }
}

pub async fn attach_purchase_evidence(
    pool: &PgPool,
    principal: Principal<'_>,
    purchase_id: Uuid,
    document_id: Uuid,
    rationale: Option<String>,
    origin: EvidenceLinkOrigin,
) -> Result<(Uuid, bool), Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Pool)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        authorize(conn, &principal).await?;
        let revision =
            lock_purchase_for_evidence_link(conn, principal.household_id, purchase_id).await?;
        require_document(conn, principal.household_id, document_id).await?;

        let existing = sql_query(
            "SELECT id FROM evidence_links
             WHERE household_id = $1 AND purchase_id = $2 AND source_document_id = $3
               AND item_id IS NULL
             ORDER BY created_at, id LIMIT 1",
        )
        .bind::<SqlUuid, _>(principal.household_id)
        .bind::<SqlUuid, _>(purchase_id)
        .bind::<SqlUuid, _>(document_id)
        .get_result::<IdRow>(conn)
        .await
        .optional()?;
        if let Some(existing) = existing {
            return Ok((existing.id, false));
        }

        let mut observation = json!({"origin": origin.as_str()});
        if let Some(rationale) = rationale {
            observation["rationale"] = json!(rationale);
        }
        let link_id = Uuid::now_v7();
        sql_query(
            "INSERT INTO evidence_links
                (id, household_id, source_document_id, source_reference, entity_kind,
                 entity_id, observation, created_by)
             VALUES ($1, $2, $3, '', 'purchase', $4, $5, $6)",
        )
        .bind::<SqlUuid, _>(link_id)
        .bind::<SqlUuid, _>(principal.household_id)
        .bind::<SqlUuid, _>(document_id)
        .bind::<SqlUuid, _>(purchase_id)
        .bind::<Jsonb, _>(observation)
        .bind::<SqlUuid, _>(principal.member_id)
        .execute(conn)
        .await?;
        evidence_event(
            conn,
            &principal,
            purchase_id,
            revision,
            "evidence.group_linked",
        )
        .await?;
        Ok((link_id, true))
    })
    .await
}

pub struct ExternalObservation {
    pub external_line_id: String,
    pub transaction_kind: String,
    pub merchant: String,
    pub occurred_at: Option<DateTime<Utc>>,
    pub amount_yen: Option<i64>,
    pub external_order_id: String,
    pub external_transaction_id: String,
    pub card_last4: String,
    pub hash: String,
    pub source_data: Value,
}

pub enum ObservationDocument {
    Existing(Uuid),
    ExternalReference { digest: String },
}

pub struct ObservationBatch {
    pub document: ObservationDocument,
    pub source_kind: String,
    pub external_source: String,
    pub agent_name: Option<String>,
    pub rows: Vec<ExternalObservation>,
}

#[derive(QueryableByName)]
struct ExistingRow {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = Text)]
    source_hash: String,
}

pub async fn register_observations(
    pool: &PgPool,
    principal: Principal<'_>,
    batch: ObservationBatch,
) -> Result<Vec<Value>, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Pool)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        authorize(conn, &principal).await?;
        let document_id = match batch.document {
            ObservationDocument::Existing(id) => {
                require_document(conn, principal.household_id, id).await?;
                id
            }
            ObservationDocument::ExternalReference { digest } => {
                register_document_in_transaction(
                    conn,
                    RegisterDocumentCommand {
                        household_id: principal.household_id,
                        created_by: principal.member_id,
                        object_key: format!(
                            "{INLINE_OBJECT_PREFIX}{}:{digest}",
                            principal.household_id
                        ),
                        sha256: digest,
                        mime_type: "text/plain".to_owned(),
                        source_kind: batch.source_kind.clone(),
                        original_filename: format!("原本なし: {}", batch.external_source),
                        metadata: json!({
                            "inlineText": batch.external_source,
                            "source": {
                                "kind": "external_reference",
                                "source": batch.external_source,
                                "hasOriginal": false,
                            },
                        }),
                    },
                )
                .await
                .map_err(Error::Document)?
                .document_id
            }
        };
        let mut rows = batch.rows.into_iter().enumerate().collect::<Vec<_>>();
        // 複数の一括登録に同じ明細が含まれると一意制約の待機順によってデッドロックするため、明細ID順で登録する。
        rows.sort_unstable_by(|a, b| a.1.external_line_id.cmp(&b.1.external_line_id));
        let mut result = Vec::with_capacity(rows.len());
        for (index, row) in rows {
            let candidate = Uuid::now_v7();
            let source_reference = format!("mcp:{candidate}");
            let raw_observation = json!({
                "data": row.source_data,
                "agentName": batch.agent_name,
            });
            let inserted = sql_query(
                "INSERT INTO source_observations
                   (id, household_id, source_document_id, source_reference, source_hash, source_kind,
                    transaction_kind, external_order_id, external_transaction_id, merchant,
                    occurred_at, amount_yen, card_last4, raw_observation,
                    external_source, external_line_id, registered_by)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
                 ON CONFLICT (household_id, source_kind, external_source, external_line_id) DO NOTHING
                 RETURNING id",
            )
            .bind::<SqlUuid, _>(candidate)
            .bind::<SqlUuid, _>(principal.household_id)
            .bind::<SqlUuid, _>(document_id)
            .bind::<Text, _>(source_reference)
            .bind::<Text, _>(&row.hash)
            .bind::<Text, _>(&batch.source_kind)
            .bind::<Text, _>(row.transaction_kind)
            .bind::<Text, _>(row.external_order_id)
            .bind::<Text, _>(row.external_transaction_id)
            .bind::<Text, _>(row.merchant)
            .bind::<Nullable<Timestamptz>, _>(row.occurred_at)
            .bind::<Nullable<BigInt>, _>(row.amount_yen)
            .bind::<Text, _>(row.card_last4)
            .bind::<Jsonb, _>(raw_observation)
            .bind::<Text, _>(&batch.external_source)
            .bind::<Text, _>(&row.external_line_id)
            .bind::<SqlUuid, _>(principal.member_id)
            .get_result::<IdRow>(conn)
            .await
            .optional()?;
            let (id, created) = if let Some(inserted) = inserted {
                (inserted.id, true)
            } else {
                let existing = sql_query(
                    "SELECT id, source_hash FROM source_observations
                     WHERE household_id = $1 AND source_kind = $2 AND external_source = $3
                       AND external_line_id = $4",
                )
                .bind::<SqlUuid, _>(principal.household_id)
                .bind::<Text, _>(&batch.source_kind)
                .bind::<Text, _>(&batch.external_source)
                .bind::<Text, _>(&row.external_line_id)
                .get_result::<ExistingRow>(conn)
                .await?;
                if existing.source_hash != row.hash {
                    return Err(Error::Conflict);
                }
                (existing.id, false)
            };
            let mut view = observation(conn, principal.household_id, id).await?.value();
            view["created"] = json!(created);
            result.push((index, view));
        }
        result.sort_unstable_by_key(|(index, _)| *index);
        Ok(result.into_iter().map(|(_, view)| view).collect())
    })
    .await
}

#[derive(QueryableByName)]
struct Observation {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    document_id: Uuid,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    evidence_reference_only: bool,
    #[diesel(sql_type = Text)]
    source_reference: String,
    #[diesel(sql_type = Text)]
    source_kind: String,
    #[diesel(sql_type = Nullable<Text>)]
    external_source: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    external_line_id: Option<String>,
    #[diesel(sql_type = Text)]
    merchant: String,
    #[diesel(sql_type = Text)]
    transaction_kind: String,
    #[diesel(sql_type = Text)]
    external_transaction_id: String,
    #[diesel(sql_type = Text)]
    external_order_id: String,
    #[diesel(sql_type = Text)]
    card_last4: String,
    #[diesel(sql_type = Nullable<Timestamptz>)]
    occurred_at: Option<DateTime<Utc>>,
    #[diesel(sql_type = Nullable<Date>)]
    occurred_on: Option<NaiveDate>,
    #[diesel(sql_type = Nullable<Jsonb>)]
    source_period: Option<Value>,
    #[diesel(sql_type = Nullable<BigInt>)]
    amount_yen: Option<i64>,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    confirmation_id: Option<Uuid>,
    #[diesel(sql_type = Nullable<Text>)]
    linked_entity_kind: Option<String>,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    linked_entity_id: Option<Uuid>,
    #[diesel(sql_type = Nullable<Text>)]
    linked_purchase_merchant: Option<String>,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    last_action_id: Option<Uuid>,
    #[diesel(sql_type = Nullable<Text>)]
    ignore_reason: Option<String>,
}

impl Observation {
    fn version(&self) -> String {
        let confirmation = self.confirmation_id.unwrap_or_default();
        let action = self.last_action_id.unwrap_or_default();
        format!("{confirmation}:{action}")
    }

    fn is_ignored(&self) -> bool {
        self.confirmation_id.is_none() && self.ignore_reason.is_some()
    }

    fn require_not_ignored(&self) -> Result<(), Error> {
        if self.is_ignored() {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    fn value(&self) -> Value {
        let state = if self.confirmation_id.is_some() {
            "linked"
        } else if self.is_ignored() {
            "ignored"
        } else {
            "unmatched"
        };
        json!({
            "observation_id": self.id,
            "document_id": self.document_id,
            "evidence_reference_only": self.evidence_reference_only,
            "source_reference": self.source_reference,
            "source_kind": self.source_kind,
            "external_source": self.external_source,
            "external_line_id": self.external_line_id,
            "merchant": self.merchant,
            "transaction_kind": self.transaction_kind,
            "external_transaction_id": self.external_transaction_id,
            "external_order_id": self.external_order_id,
            "card_last4": self.card_last4,
            "occurred_at": self.occurred_at,
            "occurred_on": self.occurred_on,
            "source_period": self.source_period,
            "amount_yen": self.amount_yen,
            "state": state,
            "linked_entity_kind": self.linked_entity_kind,
            "linked_entity_id": self.linked_entity_id,
            "linked_purchase_merchant": self.linked_purchase_merchant,
            "ignore_reason": self.ignore_reason.as_ref().filter(|_| state == "ignored"),
            "version": self.version(),
        })
    }
}

fn observation_query(filter: &str) -> String {
    format!("
 SELECT o.id, o.source_document_id AS document_id,
        COALESCE(d.metadata->'source'->>'hasOriginal' = 'false', false) AS evidence_reference_only,
        o.source_reference, o.source_kind,
        o.external_source, o.external_line_id, o.merchant, o.transaction_kind,
        o.external_transaction_id, o.external_order_id, o.card_last4, o.occurred_at, o.amount_yen,
        {OBSERVATION_OCCURRED_ON_SQL} AS occurred_on,
        o.raw_observation->'data'->'source_period' AS source_period,
        c.id AS confirmation_id, c.entity_kind AS linked_entity_kind, c.entity_id AS linked_entity_id,
        p.merchant AS linked_purchase_merchant,
        a.id AS last_action_id, CASE WHEN a.action = 'ignore' THEN a.reason END AS ignore_reason
 FROM source_observations o
 JOIN source_documents d ON d.household_id = o.household_id AND d.id = o.source_document_id
 LEFT JOIN source_confirmations c
   ON c.household_id = o.household_id AND c.source_document_id = o.source_document_id
   AND c.source_reference = o.source_reference AND c.status = 'confirmed'
 LEFT JOIN purchases p ON p.household_id = o.household_id AND p.id = c.purchase_id
 LEFT JOIN LATERAL (
      SELECT id, action, reason FROM source_observation_actions
      WHERE household_id = o.household_id AND observation_id = o.id
      ORDER BY created_at DESC, id DESC LIMIT 1
 ) a ON true
 WHERE o.household_id = $1 {filter}")
}

async fn observation(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    id: Uuid,
) -> Result<Observation, Error> {
    sql_query(observation_query("AND o.id = $2"))
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(id)
        .get_result::<Observation>(conn)
        .await
        .map_err(Into::into)
}

async fn lock_observation(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    id: Uuid,
) -> Result<Observation, Error> {
    sql_query("SELECT id FROM source_observations WHERE household_id = $1 AND id = $2 FOR UPDATE")
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(id)
        .get_result::<IdRow>(conn)
        .await?;
    // ロック待ちの間に別の操作が明細の状態を変えることがあるため、ロック取得後のクエリで最新状態を読む。
    observation(conn, household_id, id).await
}

pub async fn lock_observation_for_confirmation(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    id: Uuid,
) -> Result<(), Error> {
    lock_observation(conn, household_id, id)
        .await?
        .require_not_ignored()
}

pub struct UnmatchedSource {
    pub document_id: Uuid,
    pub source_reference: String,
}

fn require_unmatched_version(
    row: Observation,
    expected_version: &str,
) -> Result<UnmatchedSource, Error> {
    row.require_not_ignored()?;
    if row.version() != expected_version || row.confirmation_id.is_some() {
        return Err(Error::Conflict);
    }
    Ok(UnmatchedSource {
        document_id: row.document_id,
        source_reference: row.source_reference,
    })
}

pub async fn read_reconciliation_source(
    pool: &PgPool,
    principal: Principal<'_>,
    id: Uuid,
    expected_version: &str,
) -> Result<UnmatchedSource, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Pool)?;
    conn.transaction::<_, Error, _>(async |conn| {
        authorize(conn, &principal).await?;
        require_unmatched_version(
            observation(conn, principal.household_id, id).await?,
            expected_version,
        )
    })
    .await
}

pub async fn lock_reconciliation_source(
    conn: &mut AsyncPgConnection,
    principal: &Principal<'_>,
    id: Uuid,
    expected_version: &str,
) -> Result<UnmatchedSource, Error> {
    authorize(conn, principal).await?;
    let household = principal.household_id;
    // 既存の返金・送金照合は資料を更新ロックするため、後から資料ロックを昇格せず明細より先に取得する。
    sql_query(
        "SELECT d.id FROM source_observations o JOIN source_documents d
                ON d.household_id = o.household_id AND d.id = o.source_document_id
               WHERE o.household_id = $1 AND o.id = $2 FOR UPDATE OF d",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(id)
    .get_result::<IdRow>(conn)
    .await?;
    require_unmatched_version(
        lock_observation(conn, household, id).await?,
        expected_version,
    )
}

pub async fn preview_ignore(
    pool: &PgPool,
    principal: Principal<'_>,
    document_id: Uuid,
    source_reference: &str,
) -> Result<Value, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Pool)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        authorize(conn, &principal).await?;
        let row = sql_query(observation_query(
            "AND o.source_document_id = $2 AND o.source_reference = $3",
        ))
        .bind::<SqlUuid, _>(principal.household_id)
        .bind::<SqlUuid, _>(document_id)
        .bind::<Text, _>(source_reference)
        .get_result::<Observation>(conn)
        .await?;
        if row.confirmation_id.is_some() || row.is_ignored() {
            return Err(Error::Conflict);
        }
        Ok(json!({
            "observation_id": row.id,
            "version": row.version(),
            "merchant": row.merchant,
            "amount_yen": row.amount_yen,
            "occurred_at": row.occurred_at,
            "occurred_on": row.occurred_on,
        }))
    })
    .await
}

#[derive(Clone, Copy)]
pub enum ObservationListState {
    Unmatched,
    Linked,
    Ignored,
}

pub async fn list_by_state(
    pool: &PgPool,
    principal: Principal<'_>,
    state: ObservationListState,
    after: Option<Uuid>,
    limit: i64,
) -> Result<Value, Error> {
    let predicate = match state {
        ObservationListState::Unmatched => "c.id IS NULL AND a.action IS DISTINCT FROM 'ignore'",
        ObservationListState::Linked => "c.id IS NOT NULL",
        ObservationListState::Ignored => "c.id IS NULL AND a.action = 'ignore'",
    };
    let mut conn = pool.get().await.map_err(|_| Error::Pool)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        authorize(conn, &principal).await?;
        let mut rows = sql_query(observation_query(&format!(
            "AND {predicate}
             AND ($2 IS NULL OR o.id < $2)
             ORDER BY o.id DESC LIMIT $3"
        )))
        .bind::<SqlUuid, _>(principal.household_id)
        .bind::<Nullable<SqlUuid>, _>(after)
        .bind::<BigInt, _>(limit + 1)
        .load::<Observation>(conn)
        .await?;
        let has_more = i64::try_from(rows.len()).expect("bounded page") > limit;
        if has_more {
            rows.pop();
        }
        Ok(json!({
            "observations": rows.iter().map(Observation::value).collect::<Vec<_>>(),
            "next_cursor": rows.last().filter(|_| has_more).map(|row| row.id),
        }))
    })
    .await
}

pub enum Action {
    Link(Uuid),
    Unlink(Uuid),
    UnlinkTransfer(Uuid),
    Ignore(String),
    Restore,
}

pub struct ObservationChange {
    pub observation_id: Uuid,
    pub expected_version: String,
    pub agent_name: Option<String>,
    pub action: Action,
}

#[derive(QueryableByName)]
struct RemovedLinks {
    #[diesel(sql_type = Jsonb)]
    links: Value,
}

pub async fn change_observation(
    pool: &PgPool,
    principal: Principal<'_>,
    change: ObservationChange,
) -> Result<Value, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Pool)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        let household = principal.household_id;
        if matches!(&change.action, Action::UnlinkTransfer(_))
            && !household_postgres::household_access::lock_household_for_update(conn, household)
                .await?
        {
            return Err(Error::NotFound);
        }
        authorize(conn, &principal).await?;
        let id = change.observation_id;
        let purchase_revision = match &change.action {
            Action::Link(purchase) => {
                Some(lock_purchase_for_evidence_link(conn, household, *purchase).await?)
            }
            Action::Unlink(purchase) => {
                Some(lock_purchase(conn, household, *purchase).await?.revision)
            }
            Action::UnlinkTransfer(_) | Action::Ignore(_) | Action::Restore => None,
        };
        // Webの紐付けとファイル削除が先に取るロックと順番を揃え、証憑削除や再紐付けの途中で明細を変更しない。
        let parent = sql_query(
            "SELECT source_document_id AS id FROM source_observations
             WHERE household_id = $1 AND id = $2",
        )
        .bind::<SqlUuid, _>(household)
        .bind::<SqlUuid, _>(id)
        .get_result::<IdRow>(conn)
        .await?;
        require_document(conn, household, parent.id).await?;
        let current = lock_observation(conn, household, id).await?;
        if current.version() != change.expected_version {
            return Err(Error::Conflict);
        }
        let mut previous_links = json!([]);
        let action_id = Uuid::now_v7();
        let (action, purchase, transfer, reason) = match change.action {
            Action::Link(purchase) => {
                current.require_not_ignored()?;
                if current.confirmation_id.is_some() {
                    if current.linked_entity_kind.as_deref() == Some("purchase")
                        && current.linked_entity_id == Some(purchase)
                    {
                        return Ok(current.value());
                    }
                    return Err(Error::Conflict);
                }
                let purchase_revision = purchase_revision.ok_or(Error::Conflict)?;
                sql_query(
                    "INSERT INTO source_confirmations
                       (id, household_id, source_document_id, observation_id, source_reference,
                        entity_kind, entity_id, status, idempotency_key, changed_by)
                     VALUES ($1, $2, $3, $4, $5, 'purchase', $6, 'confirmed', $7, $8)",
                )
                .bind::<SqlUuid, _>(action_id)
                .bind::<SqlUuid, _>(household)
                .bind::<SqlUuid, _>(current.document_id)
                .bind::<SqlUuid, _>(id)
                .bind::<Text, _>(&current.source_reference)
                .bind::<SqlUuid, _>(purchase)
                .bind::<Text, _>(format!("mcp-observation:{action_id}"))
                .bind::<SqlUuid, _>(principal.member_id)
                .execute(conn)
                .await?;
                sql_query(
                    "INSERT INTO evidence_links
                       (id, household_id, source_document_id, observation_id, source_reference,
                        entity_kind, entity_id, observation, created_by)
                     VALUES ($1, $2, $3, $4, $5, 'purchase', $6, $7, $8)
                     ON CONFLICT DO NOTHING",
                )
                .bind::<SqlUuid, _>(Uuid::now_v7())
                .bind::<SqlUuid, _>(household)
                .bind::<SqlUuid, _>(current.document_id)
                .bind::<SqlUuid, _>(id)
                .bind::<Text, _>(&current.source_reference)
                .bind::<SqlUuid, _>(purchase)
                .bind::<Jsonb, _>(json!({"origin": "mcp", "agentName": change.agent_name}))
                .bind::<SqlUuid, _>(principal.member_id)
                .execute(conn)
                .await?;
                evidence_event(
                    conn,
                    &principal,
                    purchase,
                    purchase_revision,
                    "evidence.group_linked",
                )
                .await?;
                ("link", Some(purchase), None, None)
            }
            Action::Unlink(purchase) => {
                let confirmation = current_confirmation(&current, "purchase", purchase)?;
                let purchase_revision = purchase_revision.ok_or(Error::Conflict)?;
                revoke_confirmation(conn, household, confirmation).await?;
                previous_links = sql_query(
                    "WITH removed AS (
                         DELETE FROM evidence_links e
                         WHERE e.household_id = $1 AND e.source_document_id = $2
                           AND e.source_reference = $3 AND e.purchase_id = $4
                         RETURNING to_jsonb(e) AS link
                     )
                     SELECT COALESCE(jsonb_agg(link), '[]'::jsonb) AS links FROM removed",
                )
                .bind::<SqlUuid, _>(household)
                .bind::<SqlUuid, _>(current.document_id)
                .bind::<Text, _>(&current.source_reference)
                .bind::<SqlUuid, _>(purchase)
                .get_result::<RemovedLinks>(conn)
                .await?
                .links;
                evidence_event(
                    conn,
                    &principal,
                    purchase,
                    purchase_revision,
                    "evidence.group_unlinked",
                )
                .await?;
                ("unlink", Some(purchase), None, None)
            }
            Action::UnlinkTransfer(transfer) => {
                let confirmation = current_confirmation(&current, "transfer", transfer)?;
                sql_query(
                    "SELECT id FROM transfers
                     WHERE household_id = $1 AND id = $2 AND kind IN ('LOAN', 'REPAYMENT')
                     FOR UPDATE",
                )
                .bind::<SqlUuid, _>(household)
                .bind::<SqlUuid, _>(transfer)
                .get_result::<IdRow>(conn)
                .await?;
                revoke_confirmation(conn, household, confirmation).await?;
                previous_links = json!([{"confirmation_id":confirmation}]);
                ("unlink", None, Some(transfer), None)
            }
            Action::Ignore(reason) => {
                if current.confirmation_id.is_some() || current.is_ignored() {
                    return Err(Error::Conflict);
                }
                ("ignore", None, None, Some(reason))
            }
            Action::Restore => {
                if !current.is_ignored() {
                    return Err(Error::Conflict);
                }
                ("restore", None, None, None)
            }
        };
        sql_query(
            "INSERT INTO source_observation_actions
               (id, household_id, document_id, observation_id, actor_id, action, purchase_id,
                transfer_id, reason, agent_name, previous_links)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind::<SqlUuid, _>(action_id)
        .bind::<SqlUuid, _>(household)
        .bind::<SqlUuid, _>(current.document_id)
        .bind::<SqlUuid, _>(id)
        .bind::<SqlUuid, _>(principal.member_id)
        .bind::<Text, _>(action)
        .bind::<Nullable<SqlUuid>, _>(purchase)
        .bind::<Nullable<SqlUuid>, _>(transfer)
        .bind::<Nullable<Text>, _>(reason)
        .bind::<Nullable<Text>, _>(change.agent_name)
        .bind::<Jsonb, _>(previous_links)
        .execute(conn)
        .await?;
        Ok(observation(conn, household, id).await?.value())
    })
    .await
}

fn current_confirmation(current: &Observation, kind: &str, id: Uuid) -> Result<Uuid, Error> {
    current
        .confirmation_id
        .filter(|_| {
            current.linked_entity_kind.as_deref() == Some(kind)
                && current.linked_entity_id == Some(id)
        })
        .ok_or(Error::Conflict)
}

async fn revoke_confirmation(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    confirmation: Uuid,
) -> Result<(), Error> {
    let changed = sql_query(
        "UPDATE source_confirmations SET status = 'revoked'
         WHERE household_id = $1 AND id = $2 AND status = 'confirmed'",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(confirmation)
    .execute(conn)
    .await?;
    if changed != 1 {
        return Err(Error::Conflict);
    }
    Ok(())
}

#[derive(QueryableByName)]
struct LockedPurchase {
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Text)]
    review_status: String,
}

async fn lock_purchase(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
) -> Result<LockedPurchase, Error> {
    sql_query(
        "SELECT revision, review_status FROM purchases WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(purchase)
    .get_result::<LockedPurchase>(conn)
    .await
    .map_err(Into::into)
}

pub async fn lock_purchase_for_evidence_link(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
) -> Result<i64, Error> {
    let row = lock_purchase(conn, household, purchase).await?;
    if !matches!(row.review_status.as_str(), "pending" | "confirmed") {
        return Err(Error::Conflict);
    }
    Ok(row.revision)
}

async fn evidence_event(
    conn: &mut AsyncPgConnection,
    principal: &Principal<'_>,
    purchase: Uuid,
    revision: i64,
    event_kind: &'static str,
) -> Result<(), Error> {
    horse_postgres_common::insert_ui_change(
        conn,
        principal.household_id,
        purchase,
        revision,
        principal.member_id,
        Utc::now(),
        horse_household_change::UiChangeDescriptor::new(event_kind, "purchase", ["evidence"]),
    )
    .await?;
    Ok(())
}
