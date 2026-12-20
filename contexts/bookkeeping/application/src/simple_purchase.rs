use std::collections::BTreeMap;

use bookkeeping_domain::{
    RecordedYen,
    purchase_commands::{
        CreatePurchaseCommand, ExistingItemAllocationEdit, PurchaseAllocationEdit,
    },
    purchase_payer::PurchasePayer,
};
use uuid::Uuid;

pub struct SimplePurchaseDetails {
    pub payer: Option<PurchasePayer>,
    pub payment_identifier: Option<String>,
    pub allocations: Vec<(Uuid, i32)>,
    pub item_allocations: Vec<RecordedItemAllocation>,
}

pub struct RecordedItemAllocation {
    pub amount: RecordedYen,
    pub weights: Vec<(Uuid, i32)>,
}

pub struct RecordSimplePurchase {
    pub actor_id: Uuid,
    pub household_id: Uuid,
    pub idempotency_key: String,
    pub request_fingerprint: [u8; 32],
    pub purchase: CreatePurchaseCommand,
    pub details: SimplePurchaseDetails,
}

#[derive(Clone, Copy)]
pub enum SimplePurchaseMode {
    ConfirmedByUser,
    AwaitingReview,
}

pub struct EditPendingPurchase {
    pub submitted: RecordSimplePurchase,
    pub expected_revision: i64,
    pub allocation_edit: PurchaseAllocationEdit,
    pub existing_items: BTreeMap<Uuid, ExistingItemAllocationEdit>,
}

pub struct CorrectRecordedPurchase {
    pub actor_id: Uuid,
    pub household_id: Uuid,
    pub purchase_id: Uuid,
    pub expected_revision: i64,
    pub idempotency_key: String,
    pub request_fingerprint: [u8; 32],
    pub replacement_total_yen: i64,
    pub payer: Option<PurchasePayer>,
    pub member_weights: Vec<(Uuid, i32)>,
    pub reason: String,
}
