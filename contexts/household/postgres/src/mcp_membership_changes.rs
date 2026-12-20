use chrono::{DateTime, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{BigInt, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use household_application::membership::{
    MembershipChange, MembershipChangeDecision, MembershipError, MembershipOperation,
    decide_membership_change,
};
use household_domain::membership::{ActorId, HouseholdId, MemberId};
use uuid::Uuid;

use crate::{
    AsyncPgConnection, PgPool,
    household_membership::{
        HouseholdMembershipError, PostgresMembershipOperations, member_login_is_linked,
    },
};

#[derive(Debug)]
pub enum Error {
    InvalidTarget,
    StalePreview,
    TooManyPreviews,
    TargetNotLinked,
    Workflow(MembershipError),
    Database(DieselError),
    Persistence(HouseholdMembershipError),
    Unavailable,
}

impl From<DieselError> for Error {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

impl From<MembershipError> for Error {
    fn from(error: MembershipError) -> Self {
        Self::Workflow(error)
    }
}

impl From<HouseholdMembershipError> for Error {
    fn from(error: HouseholdMembershipError) -> Self {
        match error {
            HouseholdMembershipError::Workflow(error) => Self::Workflow(error),
            other => Self::Persistence(other),
        }
    }
}

pub struct Request<'a> {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub actor_subject: &'a str,
    pub operation: MembershipOperation,
    pub target: Option<Uuid>,
}

pub struct Approval<'a> {
    pub preview_digest: &'a str,
    pub summary: &'a str,
    pub expected_revision: i64,
}

pub struct Preview {
    pub household_name: String,
    pub member_id: Uuid,
    pub display_name: String,
    pub household_revision: i64,
    pub summary: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct Expiry {
    #[diesel(sql_type = Timestamptz)]
    expires_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct Snapshot {
    #[diesel(sql_type = Text)]
    household_name: String,
    #[diesel(sql_type = Text)]
    actor_name: String,
    #[diesel(sql_type = Text)]
    target_name: String,
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Timestamptz)]
    actor_joined_at: DateTime<Utc>,
    #[diesel(sql_type = Timestamptz)]
    target_joined_at: DateTime<Utc>,
}

struct Planned {
    decision: MembershipChangeDecision,
    snapshot: Snapshot,
    summary: String,
}

pub async fn preview(
    pool: &PgPool,
    request: Request<'_>,
    preview_digest: &str,
) -> Result<Preview, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        let plan = plan(conn, &request).await?;
        sql_query(
            "DELETE FROM mcp_membership_change_previews WHERE preview_digest IN (
                 SELECT preview_digest FROM mcp_membership_change_previews
                 WHERE expires_at <= clock_timestamp() ORDER BY expires_at LIMIT 100
                 FOR UPDATE SKIP LOCKED
             )",
        )
        .execute(conn)
        .await?;
        let expires_at = sql_query(
            "INSERT INTO mcp_membership_change_previews
                (preview_digest, household_id, actor_id, target_id, action,
                 actor_joined_at, target_joined_at, household_revision, summary, expires_at)
             SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, clock_timestamp() + INTERVAL '5 minutes'
             WHERE (SELECT count(*) FROM mcp_membership_change_previews WHERE household_id = $2
                    AND actor_id = $3 AND expires_at > clock_timestamp()) < 16
             RETURNING expires_at",
        )
        .bind::<Text, _>(preview_digest)
        .bind::<SqlUuid, _>(request.household_id)
        .bind::<SqlUuid, _>(request.actor_id)
        .bind::<SqlUuid, _>(plan.decision.member_id.value())
        .bind::<Text, _>(operation_name(request.operation))
        .bind::<Timestamptz, _>(plan.snapshot.actor_joined_at)
        .bind::<Timestamptz, _>(plan.snapshot.target_joined_at)
        .bind::<BigInt, _>(plan.snapshot.revision)
        .bind::<Text, _>(&plan.summary)
        .get_result::<Expiry>(conn)
        .await
        .optional()?
        .ok_or(Error::TooManyPreviews)?
        .expires_at;
        Ok(Preview {
            household_name: plan.snapshot.household_name,
            member_id: plan.decision.member_id.value(),
            display_name: plan.snapshot.target_name,
            household_revision: plan.snapshot.revision,
            summary: plan.summary,
            expires_at,
        })
    })
    .await
}

pub async fn apply(
    pool: &PgPool,
    request: Request<'_>,
    approval: Approval<'_>,
) -> Result<Uuid, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        let plan = plan(conn, &request).await?;
        if plan.snapshot.revision != approval.expected_revision || plan.summary != approval.summary
        {
            return Err(Error::StalePreview);
        }
        let consumed = sql_query(
            "DELETE FROM mcp_membership_change_previews
             WHERE preview_digest = $1 AND household_id = $2 AND actor_id = $3 AND target_id = $4
               AND action = $5 AND actor_joined_at = $6 AND target_joined_at = $7
               AND household_revision = $8 AND summary = $9 AND expires_at > clock_timestamp()",
        )
        .bind::<Text, _>(approval.preview_digest)
        .bind::<SqlUuid, _>(request.household_id)
        .bind::<SqlUuid, _>(request.actor_id)
        .bind::<SqlUuid, _>(plan.decision.member_id.value())
        .bind::<Text, _>(operation_name(request.operation))
        .bind::<Timestamptz, _>(plan.snapshot.actor_joined_at)
        .bind::<Timestamptz, _>(plan.snapshot.target_joined_at)
        .bind::<BigInt, _>(plan.snapshot.revision)
        .bind::<Text, _>(approval.summary)
        .execute(conn)
        .await?;
        if consumed != 1 {
            return Err(Error::StalePreview);
        }
        PostgresMembershipOperations::new(conn)
            .persist(plan.decision)
            .await?;
        Ok(request.household_id)
    })
    .await
}

async fn plan(conn: &mut AsyncPgConnection, request: &Request<'_>) -> Result<Planned, Error> {
    let target_id = match (request.operation, request.target) {
        (MembershipOperation::Leave, None) => request.actor_id,
        (MembershipOperation::Remove | MembershipOperation::TransferOwner, Some(target)) => {
            if target == request.actor_id || target.is_nil() {
                return Err(Error::InvalidTarget);
            }
            target
        }
        _ => return Err(Error::InvalidTarget),
    };
    let facts = PostgresMembershipOperations::new(conn)
        .load_facts(
            &request.household_id.to_string(),
            &request.actor_id.to_string(),
            &target_id.to_string(),
        )
        .await?;
    let decision = decide_membership_change(
        request.operation,
        ActorId::from(request.actor_id),
        HouseholdId::from(request.household_id),
        MemberId::from(target_id),
        &facts,
    )?;
    let snapshot = sql_query(
        "SELECT h.name AS household_name, h.revision, actor.joined_at AS actor_joined_at,
                target.joined_at AS target_joined_at,
                COALESCE(actor.display_name_override, a.display_name) AS actor_name,
                COALESCE(target.display_name_override, t.display_name) AS target_name
         FROM households h
         JOIN household_members actor ON actor.household_id = h.id AND actor.member_id = $2
         JOIN household_members target ON target.household_id = h.id AND target.member_id = $3
         JOIN members a ON a.id = actor.member_id
         JOIN members t ON t.id = target.member_id
         WHERE h.id = $1 AND actor.left_at IS NULL AND target.left_at IS NULL
           AND a.oidc_subject = $4
         FOR SHARE OF a, t",
    )
    .bind::<SqlUuid, _>(request.household_id)
    .bind::<SqlUuid, _>(request.actor_id)
    .bind::<SqlUuid, _>(target_id)
    .bind::<Text, _>(request.actor_subject)
    .get_result::<Snapshot>(conn)
    .await
    .optional()?
    .ok_or(MembershipError::Forbidden)?;
    if matches!(request.operation, MembershipOperation::TransferOwner)
        && !member_login_is_linked(conn, target_id).await?
    {
        return Err(Error::TargetNotLinked);
    }
    let summary = summarize(decision.change, &snapshot);
    Ok(Planned {
        decision,
        snapshot,
        summary,
    })
}

fn operation_name(operation: MembershipOperation) -> &'static str {
    match operation {
        MembershipOperation::Leave => "leave",
        MembershipOperation::Remove => "remove_member",
        MembershipOperation::TransferOwner => "transfer_ownership",
    }
}

fn summarize(change: MembershipChange, snapshot: &Snapshot) -> String {
    let household = snapshot.household_name.escape_debug();
    let actor = snapshot.actor_name.escape_debug();
    let target = snapshot.target_name.escape_debug();
    match change {
        MembershipChange::Leave => format!(
            "Leave household \"{household}\" as \"{actor}\" and give up access. Existing household history is retained."
        ),
        MembershipChange::Remove => format!(
            "Remove \"{target}\" from household \"{household}\". They will lose access; existing household history is retained."
        ),
        MembershipChange::TransferOwner {
            new_owner_was_owner: false,
        } => format!(
            "Make \"{target}\" an owner of household \"{household}\". \"{actor}\" (you) will become a regular member."
        ),
        MembershipChange::TransferOwner {
            new_owner_was_owner: true,
        } => format!(
            "Give up your owner role in household \"{household}\". \"{target}\" will remain an owner and \"{actor}\" (you) will become a regular member."
        ),
    }
}
