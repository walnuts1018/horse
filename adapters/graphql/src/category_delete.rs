use std::sync::Arc;

use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use catalog_application::{
    category::CategoryMutation,
    category_delete::{DeleteCategoryCommand, DeleteCategoryError},
};

use crate::{
    MutationErrorCode, actor, internal_error,
    node_id::{NodeKind, decode, encode},
};

#[derive(Clone, Debug, InputObject)]
pub struct DeleteCategoryInput {
    category_id: ID,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct DeleteCategorySuccess {
    deleted_category_id: ID,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct DeleteCategoryUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum DeleteCategoryResult {
    Success(DeleteCategorySuccess),
    UserError(DeleteCategoryUserError),
}

pub async fn delete_category(
    ctx: &Context<'_>,
    input: DeleteCategoryInput,
) -> Result<DeleteCategoryResult> {
    let actor = actor(ctx)?;
    let Ok(category_id) = decode(input.category_id.as_str(), NodeKind::Category) else {
        return Ok(reject(
            MutationErrorCode::BadInput,
            "カテゴリの指定が正しくありません。",
        ));
    };
    let deleted_category_id = encode(NodeKind::Category, category_id);
    let result = ctx
        .data::<Arc<dyn CategoryMutation>>()?
        .delete(DeleteCategoryCommand {
            actor_id: actor.0,
            category_id,
            category_node_id: deleted_category_id.to_string(),
        })
        .await;
    match result {
        Ok(()) => Ok(DeleteCategorySuccess {
            deleted_category_id,
        }
        .into()),
        Err(DeleteCategoryError::InUse) => Ok(reject(
            MutationErrorCode::Conflict,
            "使用中のカテゴリは削除できません。今後使わない場合は非表示にしてください。",
        )),
        Err(DeleteCategoryError::NotFound) => Ok(reject(
            MutationErrorCode::NotFound,
            "カテゴリが見つかりません。",
        )),
        Err(error) => Err(internal_error(error)),
    }
}

fn reject(code: MutationErrorCode, message: &str) -> DeleteCategoryResult {
    DeleteCategoryUserError {
        code,
        message: message.into(),
    }
    .into()
}
