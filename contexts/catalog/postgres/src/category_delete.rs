use catalog_application::category_delete::{DeleteCategoryCommand, DeleteCategoryError};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, QueryableByName, delete,
    result::{DatabaseErrorKind, Error as DieselError},
    sql_query,
    sql_types::{Bool, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_household_change::UiChangeDescriptor;
use horse_postgres_common::insert_ui_change;
use uuid::Uuid;

use crate::{
    AsyncPgConnection, PgPool,
    category::{
        CategoryWorkflowError, lock_household, next_event_revision, require_member,
        with_transaction,
    },
    schema::public::categories,
};

pub(crate) async fn run(
    pool: &PgPool,
    command: DeleteCategoryCommand,
) -> Result<(), DeleteCategoryError> {
    let result = with_transaction(pool, move |conn| Box::pin(delete_category(conn, command))).await;
    match result {
        Ok(true) => Ok(()),
        Ok(false)
        | Err(CategoryWorkflowError::Database(DieselError::DatabaseError(
            DatabaseErrorKind::ForeignKeyViolation,
            _,
        ))) => Err(DeleteCategoryError::InUse),
        Err(
            CategoryWorkflowError::HouseholdNotFound
            | CategoryWorkflowError::CategoryNotFound
            | CategoryWorkflowError::NotAMember,
        ) => Err(DeleteCategoryError::NotFound),
        Err(error) => Err(DeleteCategoryError::Infrastructure(format!("{error:?}"))),
    }
}

async fn delete_category(
    conn: &mut AsyncPgConnection,
    command: DeleteCategoryCommand,
) -> Result<bool, CategoryWorkflowError> {
    let category = || categories::table.find(command.category_id);
    let household_id = category()
        .select(categories::household_id)
        .first::<Uuid>(conn)
        .await
        .optional()?
        .ok_or(CategoryWorkflowError::CategoryNotFound)?;

    lock_household(conn, household_id).await?;
    require_member(conn, household_id, command.actor_id).await?;

    // 下書きの保存は参照するカテゴリをFOR KEY SHAREでロックするため、削除前にカテゴリ行をロックしてJSON内の参照を確認する。
    category()
        .filter(categories::household_id.eq(household_id))
        .for_update()
        .select(categories::id)
        .first::<Uuid>(conn)
        .await
        .optional()?
        .ok_or(CategoryWorkflowError::CategoryNotFound)?;
    let used = sql_query(include_str!("category_has_json_references.sql"))
        .bind::<SqlUuid, _>(household_id)
        .bind::<Text, _>(command.category_id.simple().to_string())
        .bind::<Text, _>(command.category_node_id)
        .get_result::<CategoryUse>(conn)
        .await?
        .in_use;
    if used {
        return Ok(false);
    }

    delete(category()).execute(conn).await?;
    let revision = next_event_revision(conn, command.category_id).await?;
    insert_ui_change(
        conn,
        household_id,
        command.category_id,
        revision,
        command.actor_id,
        chrono::Utc::now(),
        UiChangeDescriptor::new("category.deleted", "category", ["deleted"]),
    )
    .await?;
    Ok(true)
}

#[derive(QueryableByName)]
struct CategoryUse {
    #[diesel(sql_type = Bool)]
    in_use: bool,
}
