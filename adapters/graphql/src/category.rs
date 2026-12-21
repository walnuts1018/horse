use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use catalog_application::category::{
    ActorId, CategoryId, CategoryMutation, CategoryMutationError, CreateCategoryCommand,
    HouseholdId, SetCategoryArchivedCommand, UpdateCategoryNameCommand,
};
use catalog_domain::category::CategoryView as DomainCategory;
use uuid::Uuid;

use crate::MutationErrorCode;

#[derive(Clone, Debug, InputObject)]
pub struct CreateCategoryInput {
    household_id: ID,
    name: String,
    #[graphql(deprecation = "Categories are flat. Omit this field.")]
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

#[derive(Clone, Debug, SimpleObject)]
#[graphql(complex)]
pub struct Category {
    pub(crate) id: ID,
    pub(crate) name: String,
    pub(crate) archived: bool,
}

#[async_graphql::ComplexObject]
impl Category {
    #[graphql(deprecation = "Categories are flat. This field always returns null.")]
    async fn parent_id(&self) -> Option<ID> {
        None
    }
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

pub async fn create_category(
    ctx: &Context<'_>,
    input: CreateCategoryInput,
) -> Result<CreateCategoryResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(create_error(MutationErrorCode::BadInput).into()),
    };
    if input.parent_id.is_some() {
        return Ok(CreateCategoryUserError {
            code: MutationErrorCode::BadInput,
            message: "カテゴリには階層がありません。上位カテゴリを指定せずに追加してください。"
                .into(),
        }
        .into());
    }
    let command = CreateCategoryCommand {
        actor_id: ActorId::from(actor.0),
        household_id: HouseholdId::from(household_id),
        category_id: CategoryId::from(Uuid::now_v7()),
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
        CategoryMutationError::BadInput => Some(MutationErrorCode::BadInput),
        CategoryMutationError::DuplicateName => Some(MutationErrorCode::Conflict),
        CategoryMutationError::NotFound => Some(MutationErrorCode::NotFound),
        CategoryMutationError::InvariantViolation(_) | CategoryMutationError::Infrastructure(_) => {
            None
        }
    }
}

fn category_error_message(error: &CategoryMutationError, code: MutationErrorCode) -> String {
    match error {
        CategoryMutationError::DuplicateName => "その名前のカテゴリは登録済みです。".into(),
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
