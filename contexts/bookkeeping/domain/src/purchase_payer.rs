use uuid::Uuid;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PurchasePayer {
    Member(Uuid),
    Shared,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaymentIdentifierOwner {
    pub payer: PurchasePayer,
    pub used_by_member_id: Option<Uuid>,
}

impl PurchasePayer {
    pub fn resolve(explicit: Option<Self>, identifier: Option<PaymentIdentifierOwner>) -> Self {
        explicit
            .or_else(|| identifier.map(|entry| entry.payer))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::{PaymentIdentifierOwner, PurchasePayer};
    use uuid::Uuid;

    #[test]
    fn a_card_user_is_not_its_payer_and_explicit_choices_take_precedence() {
        let user = Uuid::from_u128(1);
        let family_card = PaymentIdentifierOwner {
            payer: PurchasePayer::Shared,
            used_by_member_id: Some(user),
        };
        assert_eq!(
            PurchasePayer::resolve(None, Some(family_card)),
            PurchasePayer::Shared
        );
        assert_eq!(
            PurchasePayer::resolve(Some(PurchasePayer::Member(user)), Some(family_card)),
            PurchasePayer::Member(user)
        );
        assert_eq!(
            PurchasePayer::resolve(Some(PurchasePayer::Unknown), Some(family_card)),
            PurchasePayer::Unknown
        );
        assert_eq!(PurchasePayer::resolve(None, None), PurchasePayer::Unknown);
    }
}
