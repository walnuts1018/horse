use async_trait::async_trait;
use bookkeeping_domain::purchase_payer::PaymentIdentifierOwner;
use uuid::Uuid;

pub struct PaymentIdentifier {
    pub id: Uuid,
    pub label: String,
    pub owner: PaymentIdentifierOwner,
}

#[derive(Clone, Copy)]
pub struct ManagePaymentIdentifiers {
    pub household_id: Uuid,
    pub actor_id: Uuid,
}

#[derive(Debug)]
pub enum PaymentIdentifiersError {
    NotFound,
    InvalidLabel,
    InvalidMember,
    DuplicateLabel,
    Infrastructure(String),
}

#[async_trait]
pub trait PaymentIdentifiers: Send + Sync {
    async fn list(
        &self,
        scope: ManagePaymentIdentifiers,
    ) -> Result<Vec<PaymentIdentifier>, PaymentIdentifiersError>;

    async fn save(
        &self,
        scope: ManagePaymentIdentifiers,
        id: Option<Uuid>,
        label: String,
        owner: PaymentIdentifierOwner,
    ) -> Result<PaymentIdentifier, PaymentIdentifiersError>;

    async fn delete(
        &self,
        scope: ManagePaymentIdentifiers,
        id: Uuid,
    ) -> Result<(), PaymentIdentifiersError>;
}
