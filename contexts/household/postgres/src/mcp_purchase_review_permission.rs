use diesel::{OptionalExtension, QueryableByName, sql_query, sql_types::Uuid as SqlUuid};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{AsyncPgConnection, PgPool, TransactionError, with_transaction};
use household_application::membership::{MembershipHandlerError, SetMcpPurchaseReviewPermission};
use uuid::Uuid;

type PermissionError = TransactionError<MembershipHandlerError>;

#[derive(QueryableByName)]
struct PermissionId {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
}

fn not_found() -> PermissionError {
    TransactionError::Workflow(MembershipHandlerError::NotFound)
}

fn handler_error(error: PermissionError) -> MembershipHandlerError {
    match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error) => {
            MembershipHandlerError::Infrastructure(error.to_string())
        }
        TransactionError::Pool(error) => MembershipHandlerError::Infrastructure(error.to_string()),
    }
}

async fn authorize_owner(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<(), PermissionError> {
    if !crate::household_access::lock_household_for_share(conn, household_id).await? {
        return Err(not_found());
    }
    let role = crate::household_access::active_member_role(conn, household_id, actor_id).await?;
    authorize(role.as_deref(), Operation::ManageMembers).map_err(|_| not_found())?;
    Ok(())
}

pub(super) async fn list(
    pool: &PgPool,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<Uuid>, MembershipHandlerError> {
    with_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_owner(conn, household_id, actor_id).await?;
            let rows = sql_query(
                "SELECT p.member_id AS id
             FROM mcp_purchase_review_permissions p
             JOIN household_members hm USING (household_id, member_id)
             WHERE p.household_id = $1 AND hm.left_at IS NULL
               AND p.membership_joined_at = hm.joined_at
             ORDER BY p.member_id",
            )
            .bind::<SqlUuid, _>(household_id)
            .load::<PermissionId>(conn)
            .await?;
            Ok(rows.into_iter().map(|row| row.id).collect())
        })
    })
    .await
    .map_err(handler_error)
}

pub(super) async fn set(
    pool: &PgPool,
    command: SetMcpPurchaseReviewPermission,
) -> Result<(), MembershipHandlerError> {
    with_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_owner(conn, command.household_id, command.actor_id).await?;
            if crate::household_access::active_member_role(
                conn,
                command.household_id,
                command.member_id,
            )
            .await?
            .is_none()
            {
                return Err(not_found());
            }
            if command.enabled {
                // 脱退後に戻ったメンバーへ再付与する場合は、以前の権限と見積りを引き継がない。
                sql_query(
                    "DELETE FROM mcp_purchase_review_permissions p
                 USING household_members hm
                 WHERE p.household_id = hm.household_id AND p.member_id = hm.member_id
                   AND p.household_id = $1 AND p.member_id = $2
                   AND p.membership_joined_at <> hm.joined_at",
                )
                .bind::<SqlUuid, _>(command.household_id)
                .bind::<SqlUuid, _>(command.member_id)
                .execute(conn)
                .await?;
                sql_query(
                    "INSERT INTO mcp_purchase_review_permissions
                   (household_id, member_id, membership_joined_at, grant_id)
                 SELECT household_id, member_id, joined_at, $3
                 FROM household_members
                 WHERE household_id = $1 AND member_id = $2 AND left_at IS NULL
                 ON CONFLICT (household_id, member_id) DO NOTHING",
                )
                .bind::<SqlUuid, _>(command.household_id)
                .bind::<SqlUuid, _>(command.member_id)
                .bind::<SqlUuid, _>(Uuid::new_v4())
                .execute(conn)
                .await?;
            } else {
                sql_query(
                    "DELETE FROM mcp_purchase_review_permissions
                 WHERE household_id = $1 AND member_id = $2",
                )
                .bind::<SqlUuid, _>(command.household_id)
                .bind::<SqlUuid, _>(command.member_id)
                .execute(conn)
                .await?;
            }
            Ok(())
        })
    })
    .await
    .map_err(handler_error)
}

pub async fn lock_grant(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<Option<Uuid>, diesel::result::Error> {
    // メンバーの脱退と同時承認を直列化するため、家計簿、所属、レビュー権限の順でロックする。
    if !crate::household_access::lock_household_for_share(conn, household_id).await? {
        return Ok(None);
    }
    let role = crate::household_access::active_member_role(conn, household_id, actor_id).await?;
    if authorize(role.as_deref(), Operation::FinancialData).is_err() {
        return Ok(None);
    }
    sql_query(
        "SELECT p.grant_id AS id
         FROM mcp_purchase_review_permissions p
         JOIN household_members hm USING (household_id, member_id)
         WHERE p.household_id = $1 AND p.member_id = $2 AND hm.left_at IS NULL
           AND p.membership_joined_at = hm.joined_at
         FOR SHARE OF p",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(actor_id)
    .get_result::<PermissionId>(conn)
    .await
    .optional()
    .map(|row| row.map(|row| row.id))
}
