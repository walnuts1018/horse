use uuid::Uuid;

pub struct DeleteCategoryCommand {
    pub actor_id: Uuid,
    pub category_id: Uuid,
    pub category_node_id: String,
}

#[derive(Debug)]
pub enum DeleteCategoryError {
    NotFound,
    InUse,
    Infrastructure(String),
}
