use chrono::Utc;
use diesel::{ExpressionMethods, OptionalExtension, QueryDsl, result::Error as DieselError};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use uuid::Uuid;

use crate::PgPool;
use evidence_application::{RegisterDocumentCommand, RegisteredDocument};

#[derive(Debug)]
pub enum RegisterDocumentError {
    Pool(String),
    Database(DieselError),
    InvalidInput(&'static str),
}

impl From<DieselError> for RegisterDocumentError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

pub async fn register_document(
    pool: &PgPool,
    command: RegisterDocumentCommand,
) -> Result<RegisteredDocument, RegisterDocumentError> {
    validate(&command)?;
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| RegisterDocumentError::Pool(error.to_string()))?;
    (*pooled)
        .transaction::<RegisteredDocument, RegisterDocumentError, _>(async move |conn| {
            register_document_in_transaction(conn, command).await
        })
        .await
}

pub async fn register_document_in_transaction(
    conn: &mut AsyncPgConnection,
    command: RegisterDocumentCommand,
) -> Result<RegisteredDocument, RegisterDocumentError> {
    validate(&command)?;
    use horse_postgres_common::schema::public::source_documents;
    let now = Utc::now();
    let candidate_id = Uuid::now_v7();
    let inserted_id = diesel::insert_into(source_documents::table)
        .values((
            source_documents::id.eq(candidate_id),
            source_documents::household_id.eq(command.household_id),
            source_documents::sha256.eq(&command.sha256),
            source_documents::object_key.eq(&command.object_key),
            source_documents::mime_type.eq(&command.mime_type),
            source_documents::source_kind.eq(&command.source_kind),
            source_documents::original_filename.eq(&command.original_filename),
            source_documents::metadata.eq(&command.metadata),
            source_documents::created_by.eq(command.created_by),
            source_documents::created_at.eq(now),
        ))
        .on_conflict((source_documents::household_id, source_documents::sha256))
        .do_nothing()
        .returning((source_documents::id, source_documents::created_at))
        .get_result::<(Uuid, chrono::DateTime<Utc>)>(conn)
        .await
        .optional()?;
    let duplicate = inserted_id.is_none();
    let (document_id, created_at) = if let Some(row) = inserted_id {
        row
    } else {
        source_documents::table
            .filter(source_documents::household_id.eq(command.household_id))
            .filter(source_documents::sha256.eq(&command.sha256))
            .select((source_documents::id, source_documents::created_at))
            .first::<(Uuid, chrono::DateTime<Utc>)>(conn)
            .await?
    };

    if !duplicate {
        horse_postgres_common::insert_ui_change(
            conn,
            command.household_id,
            document_id,
            1_i64,
            command.created_by,
            now,
            evidence_application::document_registered(),
        )
        .await?;
    }
    Ok(RegisteredDocument {
        document_id,
        created_at,
        duplicate,
    })
}

fn validate(command: &RegisterDocumentCommand) -> Result<(), RegisterDocumentError> {
    if command.sha256.len() != 64 || !command.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(RegisterDocumentError::InvalidInput("sha256"));
    }
    if !matches!(
        command.source_kind.as_str(),
        "receipt" | "order" | "email" | "card" | "bank"
    ) {
        return Err(RegisterDocumentError::InvalidInput("source_kind"));
    }
    Ok(())
}
