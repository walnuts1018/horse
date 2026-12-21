use diesel::{
    QueryableByName, sql_query,
    sql_types::{Nullable, SmallInt, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use crate::{
    PgPool,
    category::{CategoryWorkflowError, require_member, with_transaction},
};

pub const MAX_CHART_COLOR: i16 = 17;

#[derive(Clone, Copy, QueryableByName)]
pub struct CategoryColor {
    #[diesel(sql_type = SqlUuid)]
    pub id: Uuid,
    #[diesel(sql_type = Nullable<SmallInt>)]
    pub chart_color: Option<i16>,
}

pub async fn list(
    pool: &PgPool,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<CategoryColor>, CategoryWorkflowError> {
    with_transaction(pool, move |conn| {
        Box::pin(async move {
            require_member(conn, household_id, actor_id).await?;
            Ok(sql_query(
                "SELECT id, chart_color FROM categories
                 WHERE household_id = $1 AND chart_color IS NOT NULL",
            )
            .bind::<SqlUuid, _>(household_id)
            .load::<CategoryColor>(conn)
            .await?)
        })
    })
    .await
}

pub async fn set(
    pool: &PgPool,
    household_id: Uuid,
    actor_id: Uuid,
    id: Uuid,
    chart_color: Option<i16>,
) -> Result<CategoryColor, CategoryWorkflowError> {
    with_transaction(pool, move |conn| {
        Box::pin(async move {
            require_member(conn, household_id, actor_id).await?;
            let count = sql_query(
                "UPDATE categories SET chart_color = $3 WHERE household_id = $1 AND id = $2",
            )
            .bind::<SqlUuid, _>(household_id)
            .bind::<SqlUuid, _>(id)
            .bind::<Nullable<SmallInt>, _>(chart_color)
            .execute(conn)
            .await?;
            if count == 0 {
                return Err(CategoryWorkflowError::CategoryNotFound);
            }
            Ok(CategoryColor { id, chart_color })
        })
    })
    .await
}
