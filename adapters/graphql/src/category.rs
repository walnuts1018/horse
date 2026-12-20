use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use catalog_application::category::{
    ActorId, CategoryId, CategoryMutation, CategoryMutationError, CategoryParentQuery,
    CategoryParentRevision, CreateCategoryCommand, HouseholdId, SetCategoryArchivedCommand,
    UpdateCategoryNameCommand, UpdateCategoryParentCommand,
};
use catalog_domain::category::CategoryView as DomainCategory;
use uuid::Uuid;

use crate::{Actor, Long, MutationErrorCode};

#[derive(Clone, Debug, InputObject)]
pub struct CreateCategoryInput {
    household_id: ID,
    name: String,
    parent_id: Option<ID>,
}

#[derive(Clone, Debug, InputObject)]
pub struct UpdateCategoryNameInput {
    category_id: ID,
    name: String,
}

#[derive(Clone, Debug, InputObject)]
pub struct SetCategoryArchivedInput {
    category_id: ID,
    archived: bool,
}

#[derive(Clone, Debug, InputObject)]
pub struct UpdateCategoryParentInput {
    household_id: ID,
    category_id: ID,
    parent_id: Option<ID>,
    expected_revision: Long,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct CategoryParentEdit {
    category_id: ID,
    parent_id: Option<ID>,
    revision: Long,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateCategoryParentSuccess {
    result: CategoryParentEdit,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateCategoryParentUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum UpdateCategoryParentResult {
    Success(UpdateCategoryParentSuccess),
    UserError(UpdateCategoryParentUserError),
}

#[derive(Clone, Debug, SimpleObject)]
pub struct Category {
    pub(crate) id: ID,
    pub(crate) name: String,
    pub(crate) parent_id: Option<ID>,
    pub(crate) archived: bool,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct CreateCategorySuccess {
    result: Category,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateCategoryNameSuccess {
    result: Category,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SetCategoryArchivedSuccess {
    result: Category,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct CreateCategoryUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateCategoryNameUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SetCategoryArchivedUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum CreateCategoryResult {
    Success(CreateCategorySuccess),
    UserError(CreateCategoryUserError),
}

#[derive(Union)]
pub enum UpdateCategoryNameResult {
    Success(UpdateCategoryNameSuccess),
    UserError(UpdateCategoryNameUserError),
}

#[derive(Union)]
pub enum SetCategoryArchivedResult {
    Success(SetCategoryArchivedSuccess),
    UserError(SetCategoryArchivedUserError),
}

fn parent_query(actor: Actor, household_id: &ID, category_id: &ID) -> Option<CategoryParentQuery> {
    Some(CategoryParentQuery {
        actor_id: ActorId::from(actor.0),
        household_id: HouseholdId::from(crate::decode_household_id(household_id).ok()?),
        category_id: CategoryId::from(decode_node_id(category_id, "Category").ok()?),
    })
}

pub async fn category_parent_edit(
    ctx: &Context<'_>,
    household_id: ID,
    category_id: ID,
) -> Result<Option<CategoryParentEdit>> {
    let actor = crate::actor(ctx)?;
    let Some(query) = parent_query(actor, &household_id, &category_id) else {
        return Ok(None);
    };
    let result = ctx
        .data::<std::sync::Arc<dyn CategoryMutation>>()?
        .parent(query)
        .await;
    match result {
        Ok(parent) => Ok(Some(parent.into())),
        Err(CategoryMutationError::NotFound) => Ok(None),
        Err(error) => Err(crate::internal_error(error)),
    }
}

pub async fn update_category_parent(
    ctx: &Context<'_>,
    input: UpdateCategoryParentInput,
) -> Result<UpdateCategoryParentResult> {
    let actor = crate::actor(ctx)?;
    let Some(category) = parent_query(actor, &input.household_id, &input.category_id) else {
        return Ok(parent_error(
            MutationErrorCode::BadInput,
            error_message(MutationErrorCode::BadInput),
        ));
    };
    let parent_id = match input.parent_id {
        Some(id) => match decode_node_id(&id, "Category") {
            Ok(id) => Some(CategoryId::from(id)),
            Err(()) => {
                return Ok(parent_error(
                    MutationErrorCode::BadInput,
                    error_message(MutationErrorCode::BadInput),
                ));
            }
        },
        None => None,
    };
    let result = ctx
        .data::<std::sync::Arc<dyn CategoryMutation>>()?
        .update_parent(UpdateCategoryParentCommand {
            category,
            parent_id,
            expected_revision: input.expected_revision.0,
        })
        .await;
    match result {
        Ok(parent) => Ok(UpdateCategoryParentSuccess {
            result: parent.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(parent_error(code, category_error_message(&error, code))),
            None => Err(crate::internal_error(error)),
        },
    }
}

fn parent_error(code: MutationErrorCode, message: String) -> UpdateCategoryParentResult {
    UpdateCategoryParentUserError { code, message }.into()
}

impl From<CategoryParentRevision> for CategoryParentEdit {
    fn from(value: CategoryParentRevision) -> Self {
        Self {
            category_id: encode_node_id("Category", value.category_id.as_str())
                .expect("persisted category id must be a UUID")
                .into(),
            parent_id: value.parent_id.as_ref().map(|id| {
                encode_node_id("Category", id.as_str())
                    .expect("persisted category id must be a UUID")
                    .into()
            }),
            revision: Long(value.revision),
        }
    }
}

pub async fn create_category(
    ctx: &Context<'_>,
    input: CreateCategoryInput,
) -> Result<CreateCategoryResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(create_error(MutationErrorCode::BadInput).into()),
    };
    let parent_id = match input.parent_id.as_ref() {
        Some(id) => match decode_node_id(id, "Category") {
            Ok(id) => Some(id.into()),
            Err(()) => return Ok(create_error(MutationErrorCode::BadInput).into()),
        },
        None => None,
    };
    let command = CreateCategoryCommand {
        actor_id: ActorId::from(actor.0),
        household_id: HouseholdId::from(household_id),
        category_id: CategoryId::from(Uuid::now_v7()),
        parent_id,
        name: input.name,
    };
    let result = ctx
        .data::<std::sync::Arc<dyn CategoryMutation>>()?
        .create(command)
        .await;
    match result {
        Ok(category) => Ok(CreateCategorySuccess {
            result: category.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(CreateCategoryUserError {
                code,
                message: category_error_message(&error, code),
            }
            .into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

pub async fn update_category_name(
    ctx: &Context<'_>,
    input: UpdateCategoryNameInput,
) -> Result<UpdateCategoryNameResult> {
    let actor = crate::actor(ctx)?;
    let category_id = match decode_node_id(&input.category_id, "Category") {
        Ok(id) => id,
        Err(()) => return Ok(update_error(MutationErrorCode::BadInput).into()),
    };
    let command = UpdateCategoryNameCommand {
        actor_id: ActorId::from(actor.0),
        category_id: CategoryId::from(category_id),
        name: input.name,
    };
    let result = ctx
        .data::<std::sync::Arc<dyn CategoryMutation>>()?
        .update_name(command)
        .await;
    match result {
        Ok(category) => Ok(UpdateCategoryNameSuccess {
            result: category.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(UpdateCategoryNameUserError {
                code,
                message: category_error_message(&error, code),
            }
            .into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

pub async fn set_category_archived(
    ctx: &Context<'_>,
    input: SetCategoryArchivedInput,
) -> Result<SetCategoryArchivedResult> {
    let actor = crate::actor(ctx)?;
    let category_id = match decode_node_id(&input.category_id, "Category") {
        Ok(id) => id,
        Err(()) => return Ok(archive_error(MutationErrorCode::BadInput).into()),
    };
    let command = SetCategoryArchivedCommand {
        actor_id: ActorId::from(actor.0),
        category_id: CategoryId::from(category_id),
        archived: input.archived,
    };
    let result = ctx
        .data::<std::sync::Arc<dyn CategoryMutation>>()?
        .set_archived(command)
        .await;
    match result {
        Ok(category) => Ok(SetCategoryArchivedSuccess {
            result: category.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(archive_error(code).into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

impl From<DomainCategory> for Category {
    fn from(value: DomainCategory) -> Self {
        Self {
            id: encode_node_id("Category", value.id.as_str())
                .expect("persisted category id must be a UUID")
                .into(),
            name: value.name.as_str().to_owned(),
            parent_id: value
                .parent_id
                .as_ref()
                .map(|id| id.as_str())
                .and_then(|id| encode_node_id("Category", id).ok())
                .map(Into::into),
            archived: value.status.is_archived(),
        }
    }
}

fn decode_node_id(value: &ID, expected_kind: &str) -> std::result::Result<Uuid, ()> {
    crate::node_id::decode_uuid(value.as_str(), expected_kind)
}

fn encode_node_id(kind: &str, raw_id: &str) -> std::result::Result<String, ()> {
    crate::node_id::try_encode_str(kind, raw_id).map(|id| id.0)
}

fn user_error_code(error: &CategoryMutationError) -> Option<MutationErrorCode> {
    match error {
        CategoryMutationError::BadInput
        | CategoryMutationError::ArchivedParent
        | CategoryMutationError::ArchivedCategory
        | CategoryMutationError::ParentCycle => Some(MutationErrorCode::BadInput),
        CategoryMutationError::RevisionConflict | CategoryMutationError::DuplicateSibling => {
            Some(MutationErrorCode::Conflict)
        }
        CategoryMutationError::NotFound => Some(MutationErrorCode::NotFound),
        CategoryMutationError::InvariantViolation(_) | CategoryMutationError::Infrastructure(_) => {
            None
        }
    }
}

fn category_error_message(error: &CategoryMutationError, code: MutationErrorCode) -> String {
    match error {
        CategoryMutationError::ArchivedParent => {
            "非表示のカテゴリやその配下には追加できません。".into()
        }
        CategoryMutationError::ArchivedCategory => {
            "カテゴリを再表示してから変更してください。".into()
        }
        CategoryMutationError::ParentCycle => "自分自身や配下のカテゴリは選べません。".into(),
        CategoryMutationError::RevisionConflict => {
            "カテゴリが更新されました。現在の設定を読み込み直してください。".into()
        }
        CategoryMutationError::DuplicateSibling => {
            "同じ階層にその名前のカテゴリがあります。".into()
        }
        _ => error_message(code),
    }
}

fn create_error(code: MutationErrorCode) -> CreateCategoryUserError {
    CreateCategoryUserError {
        code,
        message: error_message(code),
    }
}

fn update_error(code: MutationErrorCode) -> UpdateCategoryNameUserError {
    UpdateCategoryNameUserError {
        code,
        message: error_message(code),
    }
}

fn archive_error(code: MutationErrorCode) -> SetCategoryArchivedUserError {
    SetCategoryArchivedUserError {
        code,
        message: error_message(code),
    }
}

fn error_message(code: MutationErrorCode) -> String {
    match code {
        MutationErrorCode::BadInput => "入力を確認してください。".to_owned(),
        MutationErrorCode::NotFound => "対象が見つかりません。".to_owned(),
        _ => "操作を完了できませんでした。".to_owned(),
    }
}
