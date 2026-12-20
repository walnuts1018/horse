use chrono::{DateTime, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{Bool, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use serde_json::Value;
use uuid::Uuid;

use crate::PgPool;

#[derive(Debug)]
pub enum Error {
    Denied,
    TooMany,
    Unavailable,
    Database(DieselError),
}

impl From<DieselError> for Error {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

#[derive(Clone, Copy)]
pub enum ExportFormat {
    Csv,
    Json,
}

impl ExportFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

pub enum Target {
    Document(Uuid),
    HouseholdExport(ExportFormat),
}

pub struct DocumentContent {
    pub object_key: String,
    pub mime_type: String,
    pub metadata: Value,
}

pub enum Download {
    Document(DocumentContent),
    HouseholdExport {
        format: ExportFormat,
        household_id: Uuid,
        actor_id: Uuid,
    },
}

#[derive(Clone, Copy)]
pub enum Endpoint {
    Documents,
    Exports,
}

#[derive(QueryableByName)]
struct Membership {
    #[diesel(sql_type = Timestamptz)]
    joined_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct Grant {
    #[diesel(sql_type = Timestamptz)]
    expires_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct Claim {
    #[diesel(sql_type = SqlUuid)]
    household_id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = Nullable<Text>)]
    object_key: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    mime_type: Option<String>,
    #[diesel(sql_type = Nullable<Jsonb>)]
    metadata: Option<Value>,
    #[diesel(sql_type = Nullable<Text>)]
    export_format: Option<String>,
}

pub async fn issue(
    pool: &PgPool,
    household_id: Uuid,
    member_id: Uuid,
    subject: &str,
    target: Target,
    token_digest: &str,
) -> Result<DateTime<Utc>, Error> {
    let (document_id, export_format) = match target {
        Target::Document(id) => (Some(id), None),
        Target::HouseholdExport(format) => (None, Some(format.as_str())),
    };
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        let membership = sql_query(
            "SELECT hm.joined_at
             FROM household_members hm
             JOIN members m ON m.id = hm.member_id
             LEFT JOIN source_documents d ON d.household_id = hm.household_id AND d.id = $4
             WHERE hm.household_id = $1 AND hm.member_id = $2
               AND m.oidc_subject = $3 AND hm.left_at IS NULL
               AND (d.id IS NOT NULL OR ($5::text IS NOT NULL AND hm.role = 'OWNER'))
             FOR UPDATE OF hm",
        )
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(member_id)
        .bind::<Text, _>(subject)
        .bind::<Nullable<SqlUuid>, _>(document_id)
        .bind::<Nullable<Text>, _>(export_format)
        .get_result::<Membership>(conn)
        .await
        .optional()?
        .ok_or(Error::Denied)?;
        sql_query(
            "DELETE FROM mcp_document_downloads WHERE token_digest IN (
                 SELECT token_digest FROM mcp_document_downloads
                 WHERE expires_at <= clock_timestamp() ORDER BY expires_at LIMIT 100
                 FOR UPDATE SKIP LOCKED
             )",
        )
        .execute(conn)
        .await?;
        sql_query(
            "INSERT INTO mcp_document_downloads
                (token_digest, household_id, member_id, membership_joined_at, document_id,
                 subject, export_format, expires_at)
             SELECT $1, $2, $3, $4, $5, $6, $7, clock_timestamp() + INTERVAL '5 minutes'
             WHERE (SELECT count(*) FROM mcp_document_downloads WHERE household_id = $2
                    AND member_id = $3 AND expires_at > clock_timestamp()) < 16
             RETURNING expires_at",
        )
        .bind::<Text, _>(token_digest)
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(member_id)
        .bind::<Timestamptz, _>(membership.joined_at)
        .bind::<Nullable<SqlUuid>, _>(document_id)
        .bind::<Text, _>(subject)
        .bind::<Nullable<Text>, _>(export_format)
        .get_result::<Grant>(conn)
        .await
        .optional()?
        .map(|row| row.expires_at)
        .ok_or(Error::TooMany)
    })
    .await
}

pub async fn claim(
    pool: &PgPool,
    token_digest: &str,
    endpoint: Endpoint,
) -> Result<Download, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    let claim = sql_query(
        "WITH allowed AS MATERIALIZED (
             SELECT g.token_digest, g.household_id, g.member_id, g.export_format,
                    d.object_key, d.mime_type, d.metadata
             FROM mcp_document_downloads g
             JOIN household_members hm ON hm.household_id = g.household_id
                                      AND hm.member_id = g.member_id
             JOIN members m ON m.id = hm.member_id AND m.oidc_subject = g.subject
             LEFT JOIN source_documents d ON d.household_id = g.household_id AND d.id = g.document_id
             WHERE g.token_digest = $1 AND g.expires_at > clock_timestamp()
               AND hm.joined_at = g.membership_joined_at AND hm.left_at IS NULL
               AND CASE WHEN $2 THEN g.export_format IS NOT NULL AND hm.role = 'OWNER'
                        ELSE d.id IS NOT NULL END
             FOR SHARE OF hm, m
         ), consumed AS (
             DELETE FROM mcp_document_downloads g USING allowed a
             WHERE g.token_digest = a.token_digest AND g.expires_at > clock_timestamp()
             RETURNING g.token_digest
         )
         SELECT a.household_id, a.member_id, a.export_format, a.object_key, a.mime_type, a.metadata
         FROM allowed a JOIN consumed c USING (token_digest)",
    )
    .bind::<Text, _>(token_digest)
    .bind::<Bool, _>(matches!(endpoint, Endpoint::Exports))
    .get_result::<Claim>(&mut *conn)
    .await
    .optional()?
    .ok_or(Error::Denied)?;
    match (
        claim.object_key,
        claim.mime_type,
        claim.metadata,
        claim.export_format,
    ) {
        (Some(object_key), Some(mime_type), Some(metadata), None) => {
            Ok(Download::Document(DocumentContent {
                object_key,
                mime_type,
                metadata,
            }))
        }
        (None, None, None, Some(format)) => Ok(Download::HouseholdExport {
            format: ExportFormat::parse(&format).ok_or(Error::Unavailable)?,
            household_id: claim.household_id,
            actor_id: claim.member_id,
        }),
        _ => Err(Error::Unavailable),
    }
}
