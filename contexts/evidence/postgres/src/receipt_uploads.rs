use chrono::{DateTime, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{Integer, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use evidence_application::{RegisterDocumentCommand, RegisteredDocument};
use uuid::Uuid;

use crate::PgPool;
use crate::document_registration::{RegisterDocumentError, register_document_in_transaction};

#[derive(Debug)]
pub enum Error {
    Unavailable,
    Denied,
    TooMany,
    Database(DieselError),
    Registration(RegisterDocumentError),
}

impl From<DieselError> for Error {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

#[derive(QueryableByName)]
struct Membership {
    #[diesel(sql_type = Timestamptz)]
    joined_at: DateTime<Utc>,
}

pub struct ReceiptSpecification<'a> {
    pub file_name: &'a str,
    pub media_type: &'a str,
    pub source_kind: &'a str,
    pub byte_length: i32,
}

#[derive(QueryableByName)]
struct Expiry {
    #[diesel(sql_type = Timestamptz)]
    expires_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
pub struct ReceiptUpload {
    #[diesel(sql_type = SqlUuid)]
    pub household_id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    pub member_id: Uuid,
    #[diesel(sql_type = Timestamptz)]
    membership_joined_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    pub file_name: String,
    #[diesel(sql_type = Text)]
    pub media_type: String,
    #[diesel(sql_type = Text)]
    pub source_kind: String,
    #[diesel(sql_type = Integer)]
    pub byte_length: i32,
}

pub async fn issue(
    pool: &PgPool,
    household_id: Uuid,
    member_id: Uuid,
    subject: &str,
    token_digest: &str,
    receipt: ReceiptSpecification<'_>,
) -> Result<DateTime<Utc>, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        let membership = sql_query(
            "SELECT hm.joined_at
             FROM household_members hm JOIN members m ON m.id = hm.member_id
             WHERE hm.household_id = $1 AND hm.member_id = $2
               AND hm.left_at IS NULL AND m.oidc_subject = $3
             FOR UPDATE OF hm",
        )
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(member_id)
        .bind::<Text, _>(subject)
        .get_result::<Membership>(conn)
        .await
        .optional()?
        .ok_or(Error::Denied)?;
        sql_query(
            "DELETE FROM mcp_receipt_uploads WHERE token_digest IN (
                 SELECT token_digest FROM mcp_receipt_uploads
                 WHERE expires_at <= clock_timestamp() ORDER BY expires_at LIMIT 100
                 FOR UPDATE SKIP LOCKED
             )",
        )
        .execute(conn)
        .await?;
        sql_query(
            "INSERT INTO mcp_receipt_uploads
                (token_digest, household_id, member_id, membership_joined_at, file_name,
                 media_type, source_kind, byte_length, expires_at)
             SELECT $1, $2, $3, $4, $5, $6, $7, $8, clock_timestamp() + INTERVAL '5 minutes'
             WHERE (SELECT count(*) FROM mcp_receipt_uploads WHERE household_id = $2
                  AND member_id = $3 AND expires_at > clock_timestamp()) < 16
             RETURNING expires_at",
        )
        .bind::<Text, _>(token_digest)
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(member_id)
        .bind::<Timestamptz, _>(membership.joined_at)
        .bind::<Text, _>(receipt.file_name)
        .bind::<Text, _>(receipt.media_type)
        .bind::<Text, _>(receipt.source_kind)
        .bind::<Integer, _>(receipt.byte_length)
        .get_result::<Expiry>(conn)
        .await
        .optional()?
        .map(|row| row.expires_at)
        .ok_or(Error::TooMany)
    })
    .await
}

pub async fn lookup(pool: &PgPool, token_digest: &str) -> Result<ReceiptUpload, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    sql_query(
        "SELECT u.household_id, u.member_id, u.membership_joined_at, u.file_name, u.media_type,
                u.source_kind, u.byte_length
         FROM mcp_receipt_uploads u
         JOIN household_members hm ON hm.household_id = u.household_id AND hm.member_id = u.member_id
         WHERE u.token_digest = $1 AND u.expires_at > clock_timestamp() AND hm.left_at IS NULL
           AND hm.joined_at = u.membership_joined_at",
    )
    .bind::<Text, _>(token_digest)
    .get_result::<ReceiptUpload>(&mut *conn)
    .await
    .optional()?
    .ok_or(Error::Denied)
}

pub async fn claim(pool: &PgPool, token_digest: &str) -> Result<ReceiptUpload, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    sql_query(
        "DELETE FROM mcp_receipt_uploads u USING household_members hm
         WHERE u.token_digest = $1 AND u.expires_at > clock_timestamp()
           AND hm.household_id = u.household_id AND hm.member_id = u.member_id
           AND hm.left_at IS NULL AND hm.joined_at = u.membership_joined_at
         RETURNING u.household_id, u.member_id, u.membership_joined_at, u.file_name, u.media_type,
                   u.source_kind, u.byte_length",
    )
    .bind::<Text, _>(token_digest)
    .get_result::<ReceiptUpload>(&mut *conn)
    .await
    .optional()?
    .ok_or(Error::Denied)
}

pub async fn register(
    pool: &PgPool,
    upload: ReceiptUpload,
    object_key: String,
    sha256: String,
) -> Result<RegisteredDocument, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async move |conn| {
        active_membership(conn, &upload).await?;
        register_document_in_transaction(
            conn,
            RegisterDocumentCommand {
                household_id: upload.household_id,
                created_by: upload.member_id,
                source_kind: upload.source_kind,
                original_filename: upload.file_name,
                mime_type: upload.media_type,
                sha256,
                object_key,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .map_err(Error::Registration)
    })
    .await
}

async fn active_membership(
    conn: &mut AsyncPgConnection,
    upload: &ReceiptUpload,
) -> Result<(), Error> {
    sql_query(
        "SELECT joined_at FROM household_members
         WHERE household_id = $1 AND member_id = $2 AND joined_at = $3 AND left_at IS NULL
         FOR SHARE",
    )
    .bind::<SqlUuid, _>(upload.household_id)
    .bind::<SqlUuid, _>(upload.member_id)
    .bind::<Timestamptz, _>(upload.membership_joined_at)
    .get_result::<Membership>(conn)
    .await
    .optional()?
    .map(|_| ())
    .ok_or(Error::Denied)
}
