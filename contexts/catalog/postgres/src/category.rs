use catalog_application::category::{
    CategoryParentQuery, CategoryParentRevision, CreateCategoryOperations,
    SetCategoryArchivedOperations, UpdateCategoryNameOperations, UpdateCategoryParentCommand,
};
use catalog_domain::category::{
    ActorId, CategoryError, CategoryEvent, CategoryId, CategoryName, CategoryView,
    CreateCategoryDecision, HouseholdId, LoadedCategory, SetCategoryArchivedDecision,
    UpdateCategoryNameDecision, validate_parent_hierarchy,
};
use diesel::{
    ExpressionMethods, OptionalExtension, PgExpressionMethods, QueryDsl,
    result::Error as DieselError,
};
use diesel_async::{
    AsyncConnection, RunQueryDsl, pooled_connection::bb8::RunError as PoolRunError,
};
use horse_authorization::{Operation, authorize};
use horse_postgres_common::insert_ui_change;
use std::{future::Future, pin::Pin};
use uuid::Uuid;

use crate::{PgPool, schema::public};

#[derive(Debug)]
struct PersistedCategory {
    id: Uuid,
    household_id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
    archived: bool,
}

impl TryFrom<PersistedCategory> for CategoryView {
    type Error = CategoryWorkflowError;

    // DB復元値を無検証で信用せず、Smart Constructorを通して制約を再確認する。
    fn try_from(category: PersistedCategory) -> Result<Self, Self::Error> {
        CategoryView::new(
            category.id.to_string(),
            category.household_id.to_string(),
            category.parent_id.map(|id| id.to_string()),
            category.name,
            category.archived,
        )
        .map_err(|_| CategoryWorkflowError::CorruptStoredData)
    }
}

#[derive(Debug)]
pub enum CategoryWorkflowError {
    // 業務エラー: GraphQLに公開できる。
    InvalidActorId,
    InvalidHouseholdId,
    InvalidCategoryId,
    InvalidParentId,
    InvalidName,
    HouseholdNotFound,
    CategoryNotFound,
    ParentNotFound,
    ArchivedParent,
    ArchivedCategory,
    ParentCycle,
    RevisionConflict,
    DuplicateSibling,
    // 非メンバーであることは存在開示回避のためGraphQLではNotFoundに写像するが、型上は分離する。
    NotAMember,
    // decide通過後のUUID再パース失敗など、ユーザー入力ではなく実装側の不変違反。
    InvariantViolation(&'static str),
    // infra: 非公開。
    Pool(PoolRunError),
    Database(DieselError),
    // 保存済みデータがドメイン制約を満たさない場合。入力不良や競合とは区別する。
    CorruptStoredData,
}

impl From<DieselError> for CategoryWorkflowError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

impl From<PoolRunError> for CategoryWorkflowError {
    fn from(error: PoolRunError) -> Self {
        Self::Pool(error)
    }
}

impl From<CategoryError> for CategoryWorkflowError {
    fn from(error: CategoryError) -> Self {
        match error {
            CategoryError::InvalidActorId => Self::InvalidActorId,
            CategoryError::InvalidHouseholdId => Self::InvalidHouseholdId,
            CategoryError::InvalidCategoryId => Self::InvalidCategoryId,
            CategoryError::InvalidParentId => Self::InvalidParentId,
            CategoryError::ParentNotFound => Self::ParentNotFound,
            CategoryError::ArchivedParent => Self::ArchivedParent,
            CategoryError::ParentCycle => Self::ParentCycle,
            CategoryError::InvalidName => Self::InvalidName,
        }
    }
}

pub async fn with_transaction<T>(
    pool: &PgPool,
    operation: impl for<'connection> FnOnce(
        &'connection mut diesel_async::AsyncPgConnection,
    ) -> Pin<
        Box<dyn Future<Output = Result<T, CategoryWorkflowError>> + Send + 'connection>,
    > + Send,
) -> Result<T, CategoryWorkflowError>
where
    T: Send,
{
    let mut pooled = pool.get().await.map_err(CategoryWorkflowError::from)?;
    (*pooled)
        .transaction::<T, CategoryWorkflowError, _>(async |conn| operation(conn).await)
        .await
}

pub struct PostgresCreateCategoryOperations<'a> {
    conn: &'a mut diesel_async::AsyncPgConnection,
}

impl<'a> PostgresCreateCategoryOperations<'a> {
    pub fn new(conn: &'a mut diesel_async::AsyncPgConnection) -> Self {
        Self { conn }
    }
}

impl CreateCategoryOperations for PostgresCreateCategoryOperations<'_> {
    type Error = CategoryWorkflowError;

    async fn load_household(&mut self, household_id: &HouseholdId) -> Result<(), Self::Error> {
        lock_household(
            self.conn,
            parse_uuid(household_id.as_str(), "household_id")?,
        )
        .await
    }

    async fn require_member(
        &mut self,
        household_id: &HouseholdId,
        actor_id: &ActorId,
    ) -> Result<(), Self::Error> {
        require_member(
            self.conn,
            parse_uuid(household_id.as_str(), "household_id")?,
            parse_uuid(actor_id.as_str(), "actor_id")?,
        )
        .await
    }

    async fn load_parent(
        &mut self,
        household_id: &HouseholdId,
        parent_id: &CategoryId,
    ) -> Result<(), Self::Error> {
        validate_parent(
            self.conn,
            parse_uuid(household_id.as_str(), "household_id")?,
            None,
            parse_uuid(parent_id.as_str(), "parent_id")?,
        )
        .await
    }

    async fn persist(
        &mut self,
        decision: CreateCategoryDecision,
    ) -> Result<CategoryView, Self::Error> {
        use public::categories::dsl as categories;

        let actor_id = parse_uuid(decision.actor_id.as_str(), "actor_id")?;
        let household_id = parse_uuid(decision.household_id.as_str(), "household_id")?;
        let category_id = parse_uuid(decision.category_id.as_str(), "category_id")?;
        let parent_id = decision
            .parent_id
            .as_ref()
            .map(|value| parse_uuid(value.as_str(), "parent_id"))
            .transpose()?;
        require_unique_category_name(
            self.conn,
            household_id,
            parent_id,
            decision.name.as_str(),
            category_id,
        )
        .await?;

        diesel::insert_into(categories::categories)
            .values((
                categories::id.eq(category_id),
                categories::household_id.eq(household_id),
                categories::parent_id.eq(parent_id),
                categories::name.eq(decision.name.as_str()),
            ))
            .execute(self.conn)
            .await?;

        insert_ui_change(
            self.conn,
            household_id,
            parse_uuid(decision.event.category_id().as_str(), "category_id")?,
            1_i64,
            actor_id,
            chrono::Utc::now(),
            catalog_application::ui_changes::category_event(&decision.event),
        )
        .await?;

        CategoryView::try_from(PersistedCategory {
            id: category_id,
            household_id,
            parent_id,
            name: decision.name.as_str().to_owned(),
            archived: false,
        })
    }
}

pub struct PostgresUpdateCategoryNameOperations<'a> {
    conn: &'a mut diesel_async::AsyncPgConnection,
}

impl<'a> PostgresUpdateCategoryNameOperations<'a> {
    pub fn new(conn: &'a mut diesel_async::AsyncPgConnection) -> Self {
        Self { conn }
    }
}

impl UpdateCategoryNameOperations for PostgresUpdateCategoryNameOperations<'_> {
    type Error = CategoryWorkflowError;

    async fn load_category(
        &mut self,
        category_id: &CategoryId,
    ) -> Result<LoadedCategory, Self::Error> {
        load_locked_category(self.conn, parse_uuid(category_id.as_str(), "category_id")?).await
    }

    async fn require_member(
        &mut self,
        household_id: &HouseholdId,
        actor_id: &ActorId,
    ) -> Result<(), Self::Error> {
        require_member(
            self.conn,
            parse_uuid(household_id.as_str(), "household_id")?,
            parse_uuid(actor_id.as_str(), "actor_id")?,
        )
        .await
    }

    async fn persist(
        &mut self,
        category: LoadedCategory,
        decision: UpdateCategoryNameDecision,
    ) -> Result<CategoryView, Self::Error> {
        use public::categories::dsl as categories;

        let category_id = parse_uuid(category.id.as_str(), "category_id")?;
        let household_id = parse_uuid(category.household_id.as_str(), "household_id")?;
        let actor_id = parse_uuid(decision.actor_id.as_str(), "actor_id")?;
        if category.name != decision.name {
            let parent = category
                .parent_id
                .as_ref()
                .map(|value| parse_uuid(value.as_str(), "parent_id"))
                .transpose()?;
            require_unique_category_name(
                self.conn,
                household_id,
                parent,
                decision.name.as_str(),
                category_id,
            )
            .await?;
        }
        diesel::update(
            categories::categories
                .filter(categories::id.eq(category_id))
                .filter(categories::household_id.eq(household_id)),
        )
        .set(categories::name.eq(decision.name.as_str()))
        .execute(self.conn)
        .await?;
        let event_revision = next_event_revision(self.conn, category_id).await?;
        insert_ui_change(
            self.conn,
            household_id,
            parse_uuid(decision.event.category_id().as_str(), "category_id")?,
            event_revision,
            actor_id,
            chrono::Utc::now(),
            catalog_application::ui_changes::category_event(&decision.event),
        )
        .await?;

        CategoryView::new(
            category.id.as_str(),
            category.household_id.as_str(),
            category.parent_id.map(|id| id.as_str().to_owned()),
            decision.name.as_str(),
            category.status.is_archived(),
        )
        .map_err(|_| CategoryWorkflowError::InvariantViolation("category"))
    }
}

pub struct PostgresSetCategoryArchivedOperations<'a> {
    conn: &'a mut diesel_async::AsyncPgConnection,
}

impl<'a> PostgresSetCategoryArchivedOperations<'a> {
    pub fn new(conn: &'a mut diesel_async::AsyncPgConnection) -> Self {
        Self { conn }
    }
}

impl SetCategoryArchivedOperations for PostgresSetCategoryArchivedOperations<'_> {
    type Error = CategoryWorkflowError;

    async fn load_category(
        &mut self,
        category_id: &CategoryId,
    ) -> Result<LoadedCategory, Self::Error> {
        load_locked_category(self.conn, parse_uuid(category_id.as_str(), "category_id")?).await
    }

    async fn require_member(
        &mut self,
        household_id: &HouseholdId,
        actor_id: &ActorId,
    ) -> Result<(), Self::Error> {
        require_member(
            self.conn,
            parse_uuid(household_id.as_str(), "household_id")?,
            parse_uuid(actor_id.as_str(), "actor_id")?,
        )
        .await
    }

    async fn persist(
        &mut self,
        category: LoadedCategory,
        decision: SetCategoryArchivedDecision,
    ) -> Result<CategoryView, Self::Error> {
        use public::categories::dsl as categories;

        let category_id = parse_uuid(category.id.as_str(), "category_id")?;
        let household_id = parse_uuid(category.household_id.as_str(), "household_id")?;
        let actor_id = parse_uuid(decision.actor_id.as_str(), "actor_id")?;
        diesel::update(
            categories::categories
                .filter(categories::id.eq(category_id))
                .filter(categories::household_id.eq(household_id)),
        )
        .set(categories::archived.eq(decision.archived))
        .execute(self.conn)
        .await?;
        let event_revision = next_event_revision(self.conn, category_id).await?;
        insert_ui_change(
            self.conn,
            household_id,
            parse_uuid(decision.event.category_id().as_str(), "category_id")?,
            event_revision,
            actor_id,
            chrono::Utc::now(),
            catalog_application::ui_changes::category_event(&decision.event),
        )
        .await?;

        CategoryView::new(
            category.id.as_str(),
            category.household_id.as_str(),
            category.parent_id.map(|id| id.as_str().to_owned()),
            category.name.as_str(),
            decision.archived,
        )
        .map_err(|_| CategoryWorkflowError::InvariantViolation("category"))
    }
}

async fn lock_household(
    conn: &mut diesel_async::AsyncPgConnection,
    household: Uuid,
) -> Result<(), CategoryWorkflowError> {
    use public::households::dsl as households;

    households::households
        .find(household)
        .for_update()
        .select(households::id)
        .first::<Uuid>(conn)
        .await
        .optional()?
        .ok_or(CategoryWorkflowError::HouseholdNotFound)?;
    Ok(())
}

async fn require_unique_category_name(
    conn: &mut diesel_async::AsyncPgConnection,
    household: Uuid,
    parent: Option<Uuid>,
    name: &str,
    category: Uuid,
) -> Result<(), CategoryWorkflowError> {
    use public::categories::dsl as categories;

    // 最上位の行はparent_idがNULLなので、通常のUNIQUE制約では同名を検出できない。
    // 世帯行をロックした状態で、NULL同士も同じ親として比較する。
    let sibling = categories::categories
        .filter(categories::household_id.eq(household))
        .filter(categories::parent_id.is_not_distinct_from(parent))
        .filter(categories::name.eq(name))
        .filter(categories::id.ne(category))
        .select(categories::id)
        .first::<Uuid>(conn)
        .await
        .optional()?;
    if sibling.is_some() {
        return Err(CategoryWorkflowError::DuplicateSibling);
    }
    Ok(())
}

async fn validate_parent(
    conn: &mut diesel_async::AsyncPgConnection,
    household: Uuid,
    moving: Option<Uuid>,
    parent: Uuid,
) -> Result<(), CategoryWorkflowError> {
    use public::categories::dsl as categories;

    let hierarchy = categories::categories
        .filter(categories::household_id.eq(household))
        .select((categories::id, categories::parent_id, categories::archived))
        .load::<(Uuid, Option<Uuid>, bool)>(conn)
        .await?;
    validate_parent_hierarchy(moving, parent, hierarchy)?;
    Ok(())
}

async fn load_locked_category(
    conn: &mut diesel_async::AsyncPgConnection,
    category: Uuid,
) -> Result<LoadedCategory, CategoryWorkflowError> {
    use public::categories::dsl as categories;

    let household = categories::categories
        .find(category)
        .select(categories::household_id)
        .first::<Uuid>(conn)
        .await
        .optional()?
        .ok_or(CategoryWorkflowError::CategoryNotFound)?;
    lock_household(conn, household).await?;
    let row = categories::categories
        .find(category)
        .filter(categories::household_id.eq(household))
        .for_update()
        .select((
            categories::id,
            categories::household_id,
            categories::parent_id,
            categories::name,
            categories::archived,
        ))
        .first::<(Uuid, Uuid, Option<Uuid>, String, bool)>(conn)
        .await
        .optional()?
        .ok_or(CategoryWorkflowError::CategoryNotFound)?;
    loaded_category(row)
}

pub(crate) async fn read_parent(
    conn: &mut diesel_async::AsyncPgConnection,
    query: CategoryParentQuery,
) -> Result<CategoryParentRevision, CategoryWorkflowError> {
    use public::categories::dsl as categories;

    let household = parse_uuid(query.household_id.as_str(), "household_id")?;
    let category = parse_uuid(query.category_id.as_str(), "category_id")?;
    let actor = parse_uuid(query.actor_id.as_str(), "actor_id")?;
    require_member(conn, household, actor).await?;
    let parent = categories::categories
        .find(category)
        .filter(categories::household_id.eq(household))
        .for_share()
        .select(categories::parent_id)
        .first::<Option<Uuid>>(conn)
        .await
        .optional()?
        .ok_or(CategoryWorkflowError::CategoryNotFound)?;
    Ok(CategoryParentRevision {
        category_id: query.category_id,
        parent_id: parent.map(CategoryId::from),
        revision: next_event_revision(conn, category).await? - 1,
    })
}

pub(crate) async fn update_parent(
    conn: &mut diesel_async::AsyncPgConnection,
    command: UpdateCategoryParentCommand,
) -> Result<CategoryParentRevision, CategoryWorkflowError> {
    use public::categories::dsl as categories;

    if command.expected_revision < 1 {
        return Err(CategoryWorkflowError::RevisionConflict);
    }
    let household = parse_uuid(command.category.household_id.as_str(), "household_id")?;
    let category = parse_uuid(command.category.category_id.as_str(), "category_id")?;
    let actor = parse_uuid(command.category.actor_id.as_str(), "actor_id")?;
    lock_household(conn, household).await?;
    require_member(conn, household, actor).await?;
    let (current_parent, archived, name) = categories::categories
        .find(category)
        .filter(categories::household_id.eq(household))
        .for_update()
        .select((
            categories::parent_id,
            categories::archived,
            categories::name,
        ))
        .first::<(Option<Uuid>, bool, String)>(conn)
        .await
        .optional()?
        .ok_or(CategoryWorkflowError::CategoryNotFound)?;

    let revision = next_event_revision(conn, category).await?;
    if revision - 1 != command.expected_revision {
        return Err(CategoryWorkflowError::RevisionConflict);
    }
    if archived {
        return Err(CategoryWorkflowError::ArchivedCategory);
    }
    let parent = command
        .parent_id
        .as_ref()
        .map(|parent| parse_uuid(parent.as_str(), "parent_id"))
        .transpose()?;
    if parent == current_parent {
        return Ok(CategoryParentRevision {
            category_id: command.category.category_id,
            parent_id: command.parent_id,
            revision: revision - 1,
        });
    }
    if let Some(parent) = parent {
        validate_parent(conn, household, Some(category), parent).await?;
    }
    require_unique_category_name(conn, household, parent, &name, category).await?;
    diesel::update(
        categories::categories
            .find(category)
            .filter(categories::household_id.eq(household)),
    )
    .set(categories::parent_id.eq(parent))
    .execute(conn)
    .await
    .map_err(|error| match error {
        DieselError::DatabaseError(diesel::result::DatabaseErrorKind::UniqueViolation, _) => {
            CategoryWorkflowError::DuplicateSibling
        }
        other => other.into(),
    })?;
    insert_ui_change(
        conn,
        household,
        category,
        revision,
        actor,
        chrono::Utc::now(),
        catalog_application::ui_changes::category_event(&CategoryEvent::ParentUpdated {
            category_id: command.category.category_id.clone(),
        }),
    )
    .await?;
    Ok(CategoryParentRevision {
        category_id: command.category.category_id,
        parent_id: command.parent_id,
        revision,
    })
}

fn loaded_category(
    row: (Uuid, Uuid, Option<Uuid>, String, bool),
) -> Result<LoadedCategory, CategoryWorkflowError> {
    Ok(LoadedCategory {
        id: CategoryId::new(row.0.to_string())
            .map_err(|_| CategoryWorkflowError::CorruptStoredData)?,
        household_id: HouseholdId::new(row.1.to_string())
            .map_err(|_| CategoryWorkflowError::CorruptStoredData)?,
        parent_id: row
            .2
            .map(|id| CategoryId::new(id.to_string()))
            .transpose()
            .map_err(|_| CategoryWorkflowError::CorruptStoredData)?,
        name: CategoryName::new(row.3).map_err(|_| CategoryWorkflowError::CorruptStoredData)?,
        status: if row.4 {
            catalog_domain::category::CategoryStatus::Archived
        } else {
            catalog_domain::category::CategoryStatus::Active
        },
    })
}

// categoriesテーブルにrevision列がないため、同一エンティティのイベントシーケンスとして採番する。更新対象行をFOR UPDATEでロック済みの同一トランザクション内で取得するため、同時更新との競合は直列化される。
async fn next_event_revision(
    conn: &mut diesel_async::AsyncPgConnection,
    entity_id: Uuid,
) -> Result<i64, CategoryWorkflowError> {
    use public::household_events::dsl as events;

    let max_revision = events::household_events
        .filter(events::entity_kind.eq("category"))
        .filter(events::entity_id.eq(entity_id))
        .select(diesel::dsl::max(events::revision))
        .first::<Option<i64>>(conn)
        .await?;
    max_revision
        .unwrap_or(1)
        .checked_add(1)
        .ok_or(CategoryWorkflowError::InvariantViolation(
            "category revision",
        ))
}

pub(crate) async fn require_member(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<(), CategoryWorkflowError> {
    use public::household_members::dsl as members;

    let role = members::household_members
        .filter(members::household_id.eq(household_id))
        .filter(members::member_id.eq(actor_id))
        .filter(members::left_at.is_null())
        .select(members::role)
        .first::<String>(conn)
        .await
        .optional()?;
    if authorize(role.as_deref(), Operation::FinancialData).is_err() {
        return Err(CategoryWorkflowError::NotAMember);
    }
    Ok(())
}

horse_postgres_common::define_parse_uuid!(CategoryWorkflowError, |field, _| {
    CategoryWorkflowError::InvariantViolation(field)
});
