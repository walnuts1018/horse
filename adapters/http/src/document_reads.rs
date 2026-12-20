use std::collections::{HashMap, HashSet};

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl, Queryable,
    dsl::sql,
    sql_types::{Bool, Integer, Text},
};
use diesel_async::{AsyncPgConnection, RunQueryDsl};
use evidence_postgres::document_metadata;
use horse_graphql_api::node_id::{NodeKind, encode};
use horse_postgres_common::PgPool;
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{DOCUMENT_SOURCE_KINDS, require_household_member};

pub(super) const PAGE_DEFAULT: i64 = 50;
pub(super) const PAGE_MAX: i64 = 100;

pub(super) enum ReadError {
    Invalid(&'static str),
    HouseholdNotFound,
    DocumentNotFound,
    Unavailable,
}

impl IntoResponse for ReadError {
    fn into_response(self) -> Response {
        match self {
            Self::Invalid(message) => (StatusCode::BAD_REQUEST, message).into_response(),
            Self::HouseholdNotFound => {
                (StatusCode::NOT_FOUND, "household not found").into_response()
            }
            Self::DocumentNotFound => StatusCode::NOT_FOUND.into_response(),
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
}

fn database_error(error: diesel::result::Error, operation: &'static str) -> ReadError {
    tracing::error!(?error, operation, "Document read failed");
    ReadError::Unavailable
}

pub(super) struct ListFilter<'a> {
    pub first: i64,
    pub after: Option<&'a str>,
    pub source_kind: Option<&'a str>,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub confirmed: Option<bool>,
    pub file_name: &'a str,
}

#[derive(Serialize)]
pub(super) struct DocumentPage {
    pub documents: Vec<DocumentMetadata>,
    pub next_cursor: Option<String>,
}

#[derive(Queryable, Serialize)]
pub(super) struct DocumentRow {
    #[serde(rename = "document_id")]
    id: Uuid,
    sha256: String,
    mime_type: String,
    source_kind: String,
    name: String,
    created_at: DateTime<Utc>,
    title: String,
    metadata_revision: i32,
    source_kind_editable: bool,
}

#[derive(Serialize)]
pub(super) struct DocumentMetadata {
    #[serde(flatten)]
    row: DocumentRow,
    household_id: Uuid,
    confirmations: Vec<DocumentConfirmation>,
    has_evidence: bool,
    attachments: Vec<DocumentAttachment>,
    attachment_parent: Option<DocumentAttachmentParent>,
}

impl DocumentMetadata {
    pub fn web_json(self) -> Value {
        let confirmations: Vec<_> = self
            .confirmations
            .into_iter()
            .map(DocumentConfirmation::web_json)
            .collect();
        let attachments: Vec<_> = self
            .attachments
            .into_iter()
            .map(DocumentAttachment::web_json)
            .collect();
        json!({
            "id": self.row.id,
            "householdId": self.household_id,
            "name": self.row.name,
            "title": self.row.title,
            "metadataRevision": self.row.metadata_revision,
            "sourceKindEditable": self.row.source_kind_editable,
            "sha256": self.row.sha256,
            "mimeType": self.row.mime_type,
            "sourceKind": self.row.source_kind,
            "createdAt": self.row.created_at,
            "confirmations": confirmations,
            "hasEvidence": self.has_evidence,
            "attachments": attachments,
            "attachmentParent": self.attachment_parent.map(DocumentAttachmentParent::web_json),
        })
    }
}

#[derive(Serialize)]
struct DocumentConfirmation {
    source_reference: String,
    #[serde(serialize_with = "serialize_purchase_id")]
    purchase_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    correction_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_movement_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_income_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transfer_id: Option<Uuid>,
}

fn serialize_purchase_id<S: Serializer>(
    value: &Option<Uuid>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    value
        .map(|id| encode(NodeKind::Purchase, id))
        .serialize(serializer)
}

impl DocumentConfirmation {
    fn web_json(self) -> Value {
        let mut confirmation = json!({
            "sourceReference": self.source_reference,
            "purchaseId": self.purchase_id.map(|id| id.to_string()).unwrap_or_default(),
        });
        for (key, value) in [
            ("correctionId", self.correction_id),
            ("accountMovementId", self.account_movement_id),
            ("accountIncomeId", self.account_income_id),
            ("transferId", self.transfer_id),
        ] {
            if let Some(id) = value {
                confirmation[key] = json!(id);
            }
        }
        confirmation
    }
}

#[derive(Serialize)]
struct DocumentAttachment {
    #[serde(rename = "document_id")]
    id: Uuid,
    name: String,
    filename: String,
    mime_type: String,
}

impl DocumentAttachment {
    fn web_json(self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "filename": self.filename,
            "mimeType": self.mime_type,
        })
    }
}

#[derive(Serialize)]
struct DocumentAttachmentParent {
    #[serde(rename = "document_id")]
    id: Uuid,
    name: String,
    filename: String,
    index: i32,
}

impl DocumentAttachmentParent {
    fn web_json(self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "filename": self.filename,
            "index": self.index,
        })
    }
}

struct DocumentListBatch {
    evidence_doc_ids: HashSet<Uuid>,
    confirmations_by_doc: HashMap<Uuid, Vec<DocumentConfirmation>>,
    attachments_by_doc: HashMap<Uuid, Vec<DocumentAttachment>>,
    parent_by_doc: HashMap<Uuid, DocumentAttachmentParent>,
}

impl DocumentListBatch {
    fn remove(&mut self, household_id: Uuid, row: DocumentRow) -> DocumentMetadata {
        let id = row.id;
        DocumentMetadata {
            household_id,
            row,
            confirmations: self.confirmations_by_doc.remove(&id).unwrap_or_default(),
            has_evidence: self.evidence_doc_ids.remove(&id),
            attachments: self.attachments_by_doc.remove(&id).unwrap_or_default(),
            attachment_parent: self.parent_by_doc.remove(&id),
        }
    }
}

pub(super) async fn list(
    pool: &PgPool,
    member_id: Uuid,
    household_id: Uuid,
    filters: ListFilter<'_>,
) -> Result<DocumentPage, ReadError> {
    use horse_postgres_common::schema::public::source_documents;

    let first = filters.first;
    if !(1..=PAGE_MAX).contains(&first) {
        return Err(ReadError::Invalid("first must be between 1 and 100"));
    }
    let source_kind = filters.source_kind.filter(|value| !value.is_empty());
    if source_kind.is_some_and(|value| !DOCUMENT_SOURCE_KINDS.contains(&value)) {
        return Err(ReadError::Invalid("invalid source kind"));
    }
    let from = parse_document_date(filters.from, false)
        .map_err(|_| ReadError::Invalid("invalid from date"))?;
    let to =
        parse_document_date(filters.to, true).map_err(|_| ReadError::Invalid("invalid to date"))?;
    if from.zip(to).is_some_and(|(from, to)| from >= to) {
        return Err(ReadError::Invalid("invalid date range"));
    }
    let confirmed = filters.confirmed;
    let store_filter = filters.file_name.trim();
    let filter_identity = document_filter_identity(
        household_id,
        store_filter,
        source_kind.unwrap_or_default(),
        from,
        to,
        confirmed,
    );
    let cursor = filters
        .after
        .filter(|value| !value.is_empty())
        .map(|value| {
            decode_document_cursor(value, &filter_identity)
                .ok_or(ReadError::Invalid("invalid cursor"))
        })
        .transpose()?;
    let mut pooled = pool.get().await.map_err(|_| ReadError::Unavailable)?;
    require_household_member(&mut pooled, household_id, member_id)
        .await
        .map_err(|response| {
            if response.status() == StatusCode::NOT_FOUND {
                ReadError::HouseholdNotFound
            } else {
                ReadError::Unavailable
            }
        })?;
    let mut documents_query = source_documents::table
        .filter(source_documents::household_id.eq(household_id))
        .into_boxed();
    if let Some(source_kind) = source_kind {
        documents_query = documents_query.filter(source_documents::source_kind.eq(source_kind));
    }
    if let Some(from) = from {
        documents_query = documents_query.filter(source_documents::created_at.ge(from));
    }
    if let Some(to) = to {
        documents_query = documents_query.filter(source_documents::created_at.lt(to));
    }
    if !store_filter.is_empty() {
        use diesel::PgTextExpressionMethods;
        let escaped = store_filter
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        documents_query = documents_query
            .filter(source_documents::original_filename.ilike(format!("%{escaped}%")));
    }
    if let Some((cursor_created_at, cursor_id)) = cursor {
        documents_query = documents_query.filter(
            source_documents::created_at
                .lt(cursor_created_at)
                .or(source_documents::created_at
                    .eq(cursor_created_at)
                    .and(source_documents::id.lt(cursor_id))),
        );
    }
    if let Some(confirmed) = confirmed {
        use horse_postgres_common::schema::public::source_confirmations;
        let later_confirmation = diesel::alias!(source_confirmations as later_confirmation);
        let has_confirmation = diesel::dsl::exists(
            source_confirmations::table
                .filter(source_confirmations::household_id.eq(household_id))
                .filter(source_confirmations::source_document_id.eq(source_documents::id))
                .filter(source_confirmations::status.eq("confirmed"))
                .filter(diesel::dsl::not(diesel::dsl::exists(
                    later_confirmation
                        .filter(
                            later_confirmation
                                .field(source_confirmations::household_id)
                                .eq(source_confirmations::household_id),
                        )
                        .filter(
                            later_confirmation
                                .field(source_confirmations::source_document_id)
                                .eq(source_confirmations::source_document_id),
                        )
                        .filter(
                            later_confirmation
                                .field(source_confirmations::source_reference)
                                .eq(source_confirmations::source_reference),
                        )
                        .filter(
                            later_confirmation
                                .field(source_confirmations::changed_at)
                                .gt(source_confirmations::changed_at)
                                .or(later_confirmation
                                    .field(source_confirmations::changed_at)
                                    .eq(source_confirmations::changed_at)
                                    .and(
                                        later_confirmation
                                            .field(source_confirmations::id)
                                            .gt(source_confirmations::id),
                                    )),
                        )
                        .select(later_confirmation.field(source_confirmations::id)),
                ))),
        );
        documents_query = if confirmed {
            documents_query.filter(has_confirmation)
        } else {
            documents_query.filter(diesel::dsl::not(has_confirmation))
        };
    }
    let mut documents = documents_query
        .order_by(source_documents::created_at.desc())
        .then_order_by(source_documents::id.desc())
        .limit(first + 1)
        .select((
            source_documents::id,
            source_documents::sha256,
            source_documents::mime_type,
            source_documents::source_kind,
            source_documents::original_filename,
            source_documents::created_at,
            sql::<Text>(document_metadata::TITLE),
            sql::<Integer>(document_metadata::REVISION),
            sql::<Bool>(document_metadata::KIND_EDITABLE),
        ))
        .load::<DocumentRow>(&mut *pooled)
        .await
        .map_err(|error| database_error(error, "document list"))?;
    let has_more = documents.len() > first as usize;
    documents.truncate(first as usize);
    let next_cursor = if has_more {
        documents
            .last()
            .map(|row| encode_document_cursor(row.id, row.created_at, &filter_identity))
    } else {
        None
    };
    let ids: Vec<_> = documents.iter().map(|row| row.id).collect();
    let mut batch = load_document_list_batch(&mut pooled, household_id, &ids)
        .await
        .map_err(|error| database_error(error, "document relationships"))?;
    let documents = documents
        .into_iter()
        .map(|row| batch.remove(household_id, row))
        .collect();
    Ok(DocumentPage {
        documents,
        next_cursor,
    })
}

pub(super) async fn one(
    pool: &PgPool,
    member_id: Uuid,
    document_id: Uuid,
    expected_household: Option<Uuid>,
) -> Result<DocumentMetadata, ReadError> {
    let mut pooled = pool.get().await.map_err(|_| ReadError::Unavailable)?;
    let (household_id, row) = load_document_header(&mut pooled, member_id, document_id)
        .await
        .map_err(|error| database_error(error, "document header"))?
        .filter(|(household_id, _)| expected_household.is_none_or(|id| id == *household_id))
        .ok_or(ReadError::DocumentNotFound)?;
    let mut batch = load_document_list_batch(&mut pooled, household_id, &[document_id])
        .await
        .map_err(|error| database_error(error, "document relationships"))?;
    Ok(batch.remove(household_id, row))
}

pub(super) async fn load_document_header(
    conn: &mut AsyncPgConnection,
    member_id: Uuid,
    document_id: Uuid,
) -> Result<Option<(Uuid, DocumentRow)>, diesel::result::Error> {
    use horse_postgres_common::schema::public::{household_members, source_documents};
    source_documents::table
        .inner_join(
            household_members::table
                .on(household_members::household_id.eq(source_documents::household_id)),
        )
        .filter(source_documents::id.eq(document_id))
        .filter(household_members::member_id.eq(member_id))
        .filter(household_members::left_at.is_null())
        .select((
            source_documents::household_id,
            (
                source_documents::id,
                source_documents::sha256,
                source_documents::mime_type,
                source_documents::source_kind,
                source_documents::original_filename,
                source_documents::created_at,
                sql::<Text>(document_metadata::TITLE),
                sql::<Integer>(document_metadata::REVISION),
                sql::<Bool>(document_metadata::KIND_EDITABLE),
            ),
        ))
        .first::<(Uuid, DocumentRow)>(conn)
        .await
        .optional()
}

struct SourceConfirmationRow {
    document_id: Uuid,
    source_reference: String,
    purchase_id: Option<Uuid>,
    correction_id: Option<Uuid>,
    account_movement_id: Option<Uuid>,
    account_income_id: Option<Uuid>,
    transfer_id: Option<Uuid>,
}

type SourceConfirmationTuple = (
    Uuid,
    String,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    String,
    DateTime<Utc>,
    Uuid,
);

/// 文書・参照ごとに最新の確認行だけを残し、確定済みのものだけを返す。
/// 同じ参照は取り消しなどで後から上書きされるため、古い確定行をそのまま返すと無効な紐付けが残る。
async fn load_latest_confirmed_sources(
    connection: &mut AsyncPgConnection,
    household_id: Uuid,
    doc_ids: &[Uuid],
) -> Result<Vec<SourceConfirmationRow>, diesel::result::Error> {
    use horse_postgres_common::schema::public::source_confirmations;
    if doc_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = source_confirmations::table
        .filter(source_confirmations::household_id.eq(household_id))
        .filter(source_confirmations::source_document_id.eq_any(doc_ids))
        .select((
            source_confirmations::source_document_id,
            source_confirmations::source_reference,
            source_confirmations::purchase_id,
            source_confirmations::correction_id,
            source_confirmations::account_movement_id,
            source_confirmations::account_income_id,
            source_confirmations::transfer_id,
            source_confirmations::status,
            source_confirmations::changed_at,
            source_confirmations::id,
        ))
        .load::<SourceConfirmationTuple>(connection)
        .await?;
    let mut latest = HashMap::<(Uuid, String), SourceConfirmationTuple>::new();
    for row in rows {
        let key = (row.0, row.1.clone());
        let replaces = latest
            .get(&key)
            .is_none_or(|current| (row.8, row.9) > (current.8, current.9));
        if replaces {
            latest.insert(key, row);
        }
    }
    let mut rows = latest
        .into_values()
        .filter(|row| row.7 == "confirmed")
        .map(
            |(
                document_id,
                source_reference,
                purchase_id,
                correction_id,
                account_movement_id,
                account_income_id,
                transfer_id,
                _,
                _,
                _,
            )| SourceConfirmationRow {
                document_id,
                source_reference,
                purchase_id,
                correction_id,
                account_movement_id,
                account_income_id,
                transfer_id,
            },
        )
        .collect::<Vec<_>>();
    rows.sort_by(|left, right| {
        (left.document_id, &left.source_reference)
            .cmp(&(right.document_id, &right.source_reference))
    });
    Ok(rows)
}

async fn load_document_list_batch(
    connection: &mut AsyncPgConnection,
    household_id: Uuid,
    doc_ids: &[Uuid],
) -> Result<DocumentListBatch, diesel::result::Error> {
    use horse_postgres_common::schema::public::{
        evidence_links, purchase_corrections, source_document_attachments, source_documents,
    };

    if doc_ids.is_empty() {
        return Ok(DocumentListBatch {
            evidence_doc_ids: HashSet::new(),
            confirmations_by_doc: HashMap::new(),
            attachments_by_doc: HashMap::new(),
            parent_by_doc: HashMap::new(),
        });
    }

    let evidence_doc_ids: HashSet<Uuid> = evidence_links::table
        .filter(evidence_links::household_id.eq(household_id))
        .filter(evidence_links::source_document_id.eq_any(doc_ids))
        .select(evidence_links::source_document_id)
        .distinct()
        .load::<Uuid>(connection)
        .await?
        .into_iter()
        .collect();

    let confirmation_rows =
        load_latest_confirmed_sources(connection, household_id, doc_ids).await?;

    let correction_ids: Vec<Uuid> = confirmation_rows
        .iter()
        .filter_map(|row| row.correction_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let corrections_by_id: HashMap<Uuid, Uuid> = if correction_ids.is_empty() {
        HashMap::new()
    } else {
        purchase_corrections::table
            .filter(purchase_corrections::household_id.eq(household_id))
            .filter(purchase_corrections::id.eq_any(&correction_ids))
            .select((purchase_corrections::id, purchase_corrections::purchase_id))
            .load::<(Uuid, Uuid)>(connection)
            .await?
            .into_iter()
            .collect()
    };

    let mut confirmations_by_doc: HashMap<Uuid, Vec<DocumentConfirmation>> = HashMap::new();
    for source in confirmation_rows {
        let resolved_purchase = source.purchase_id.or_else(|| {
            source
                .correction_id
                .and_then(|id| corrections_by_id.get(&id).copied())
        });
        let confirmation = DocumentConfirmation {
            source_reference: source.source_reference,
            purchase_id: resolved_purchase,
            correction_id: source.correction_id,
            account_movement_id: source.account_movement_id,
            account_income_id: source.account_income_id,
            transfer_id: source.transfer_id,
        };
        confirmations_by_doc
            .entry(source.document_id)
            .or_default()
            .push(confirmation);
    }

    let attachment_rows = source_document_attachments::table
        .filter(source_document_attachments::household_id.eq(household_id))
        .filter(
            source_document_attachments::parent_document_id
                .eq_any(doc_ids)
                .or(source_document_attachments::child_document_id.eq_any(doc_ids)),
        )
        .order_by((
            source_document_attachments::parent_document_id.asc(),
            source_document_attachments::attachment_index.asc(),
        ))
        .select((
            source_document_attachments::parent_document_id,
            source_document_attachments::child_document_id,
            source_document_attachments::filename,
            source_document_attachments::mime_type,
            source_document_attachments::attachment_index,
        ))
        .load::<(Uuid, Uuid, String, String, i32)>(connection)
        .await?;

    let mut related_doc_ids = HashSet::new();
    for (parent_id, child_id, _, _, _) in &attachment_rows {
        related_doc_ids.insert(*parent_id);
        related_doc_ids.insert(*child_id);
    }
    let related_doc_ids: Vec<Uuid> = related_doc_ids.into_iter().collect();
    let doc_names: HashMap<Uuid, String> = if related_doc_ids.is_empty() {
        HashMap::new()
    } else {
        source_documents::table
            .filter(source_documents::household_id.eq(household_id))
            .filter(source_documents::id.eq_any(&related_doc_ids))
            .select((source_documents::id, source_documents::original_filename))
            .load::<(Uuid, String)>(connection)
            .await?
            .into_iter()
            .collect()
    };

    let doc_id_set: HashSet<Uuid> = doc_ids.iter().copied().collect();
    let mut attachments_by_doc: HashMap<Uuid, Vec<DocumentAttachment>> = HashMap::new();
    let mut parent_by_doc: HashMap<Uuid, DocumentAttachmentParent> = HashMap::new();
    for (parent_id, child_id, filename, mime_type, index) in attachment_rows {
        if doc_id_set.contains(&parent_id)
            && let Some(child_name) = doc_names.get(&child_id)
        {
            attachments_by_doc
                .entry(parent_id)
                .or_default()
                .push(DocumentAttachment {
                    id: child_id,
                    name: child_name.clone(),
                    filename: filename.clone(),
                    mime_type,
                });
        }
        if doc_id_set.contains(&child_id)
            && !parent_by_doc.contains_key(&child_id)
            && let Some(parent_name) = doc_names.get(&parent_id)
        {
            parent_by_doc.insert(
                child_id,
                DocumentAttachmentParent {
                    id: parent_id,
                    name: parent_name.clone(),
                    filename,
                    index,
                },
            );
        }
    }

    Ok(DocumentListBatch {
        evidence_doc_ids,
        confirmations_by_doc,
        attachments_by_doc,
        parent_by_doc,
    })
}

fn parse_document_date(
    value: Option<&str>,
    exclusive_end: bool,
) -> Result<Option<DateTime<Utc>>, ()> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| ())?;
    let date = if exclusive_end {
        date.succ_opt().ok_or(())?
    } else {
        date
    };
    Ok(Some(
        date.and_hms_opt(0, 0, 0).ok_or(())?.and_utc() - chrono::Duration::hours(9),
    ))
}

fn document_filter_identity(
    household_id: Uuid,
    store: &str,
    source_kind: &str,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    confirmed: Option<bool>,
) -> String {
    use sha2::{Digest, Sha256};
    let parts = [
        household_id.to_string(),
        store.to_owned(),
        source_kind.to_owned(),
        from.map(|date| date.to_rfc3339()).unwrap_or_default(),
        to.map(|date| date.to_rfc3339()).unwrap_or_default(),
        confirmed.map(|value| value.to_string()).unwrap_or_default(),
    ];
    let hash = Sha256::digest(parts.join("\0").as_bytes());
    hex::encode(hash)
}

fn encode_document_cursor(id: Uuid, created_at: DateTime<Utc>, filter_hash: &str) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(format!("{id}|{}|{filter_hash}", created_at.to_rfc3339()))
}

fn decode_document_cursor(
    value: &str,
    expected_filter_hash: &str,
) -> Option<(DateTime<Utc>, Uuid)> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let decoded = URL_SAFE_NO_PAD.decode(value).ok()?;
    let text = std::str::from_utf8(&decoded).ok()?;
    let mut parts = text.split('|');
    let id = Uuid::parse_str(parts.next()?).ok()?;
    let created_at = chrono::DateTime::parse_from_rfc3339(parts.next()?)
        .ok()?
        .with_timezone(&chrono::Utc);
    if parts.next()? != expected_filter_hash || parts.next().is_some() {
        return None;
    }
    Some((created_at, id))
}
