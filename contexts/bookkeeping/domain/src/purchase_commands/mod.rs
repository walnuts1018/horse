mod bulk_delete_items;
mod bulk_update_items;
mod bulk_update_purchases;
mod create_purchase;
mod save_purchase_item_edits;
mod shared_draft;
mod update_purchase;
mod update_purchase_item;

pub use bulk_delete_items::{
    BulkDeleteItemCommand, BulkDeleteItemState, BulkDeleteItemTarget, BulkDeleteItemsError,
    BulkDeletePurchaseDecision, BulkDeletePurchaseState, decide_bulk_delete_items,
};
pub use bulk_update_items::{
    BulkUpdateItemDecision, BulkUpdateItemPatch, BulkUpdateItemState, BulkUpdateItemTarget,
    BulkUpdateItemsCommand, BulkUpdateItemsDecision, BulkUpdateItemsError,
    BulkUpdatePurchaseDecision, BulkUpdatePurchaseState, ItemAllocation, ItemAllocationWeight,
    decide_bulk_update_items,
};
pub use bulk_update_purchases::{
    BulkUpdatePurchaseTarget, BulkUpdatePurchasesDecision, BulkUpdatePurchasesError,
    decide_bulk_update_purchases,
};
pub use create_purchase::{
    AllocatedPurchase, AllocatedPurchaseItem, AllocationRuleCandidate, AllocationRuleId,
    AllocationRuleVersion, CategoryId, CreatePurchaseAllocation, CreatePurchaseCommand,
    CreatePurchaseDecision, CreatePurchaseError, CreatePurchaseItem, CreatePurchasePayment,
    DatePrecision, DecidedPurchaseAllocation, DecidedPurchaseItem, Measure, MeasureError,
    PrintedUnitPrice, ProductVariantId, PurchaseAllocationWeight, PurchaseOccurredAt,
    PurchaseOrigin, QuantityUnit, ReceiptCandidateId, RequestedPurchaseAllocation,
    SourceDocumentId, decide_create_purchase, select_allocation_rule,
};
pub use save_purchase_item_edits::{
    SavePurchaseItemEditsCommand, SavePurchaseItemEditsDecision, SavePurchaseItemEditsError,
    decide_save_purchase_item_edits,
};
pub use shared_draft::{
    CreateSharedPurchaseDraftCommand, CreateSharedPurchaseDraftDecision, DraftReference,
    DraftReferenceKind, GetSharedPurchaseDraftCommand, MAX_SHARED_PURCHASE_DRAFT_INPUT_BYTES,
    SharedPurchaseDraftError, UpdateSharedPurchaseDraftCommand, UpdateSharedPurchaseDraftDecision,
    decide_create_shared_purchase_draft, decide_get_shared_purchase_draft,
    decide_update_shared_purchase_draft, validate_shared_purchase_draft_payload,
};
pub use update_purchase::{
    UpdatePurchaseCommand, UpdatePurchaseDecision, UpdatePurchaseDraft, UpdatePurchaseError,
    UpdatePurchasePayment, decide_update_purchase,
};
pub use update_purchase_item::{
    AllocationBasis, ItemAllocation as UpdatedItemAllocation,
    ItemAllocationWeight as UpdatedItemAllocationWeight, OptionalValueChange,
    PrintedUnitPrice as UpdatedPrintedUnitPrice, ProductLearning, PurchaseItemState,
    UpdatePurchaseItemCommand, UpdatePurchaseItemDecision, UpdatePurchaseItemError, ValueChange,
    decide_update_purchase_item,
};

// 新規登録と異なり、訂正では指定を省略しても保存済みの負担を残す。
pub enum PurchaseAllocationEdit {
    Preserve,
    Explicit(Vec<(uuid::Uuid, i32)>),
    HouseholdDefault,
}

impl PurchaseAllocationEdit {
    pub fn from_request(weights: Option<Vec<(uuid::Uuid, i32)>>) -> Self {
        match weights {
            None => Self::Preserve,
            Some(weights) if weights.is_empty() => Self::HouseholdDefault,
            Some(weights) => Self::Explicit(weights),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ExistingItemAllocationEdit {
    Preserve,
    Replace,
}
