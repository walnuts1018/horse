use async_graphql::ID;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use uuid::Uuid;

/// Relay IDに埋め込むノード種別。
/// 文字列のままだと種別ごとの分岐が網羅的であることをコンパイラが検査できないため、列挙型で表す。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NodeKind {
    Account,
    AccountIncome,
    AccountMovement,
    AccountOpeningBalance,
    AllocationRule,
    Budget,
    Category,
    FundingSchedule,
    Household,
    HouseholdInvitation,
    LedgerEntry,
    LoanBalance,
    Member,
    Pool,
    ProductAlias,
    ProductConcept,
    ProductVariant,
    Purchase,
    PurchaseCorrection,
    PurchaseItem,
    RecurringExpense,
    Settlement,
    Tag,
    UnmatchedObservation,
}

impl NodeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::AccountIncome => "AccountIncome",
            Self::AccountMovement => "AccountMovement",
            Self::AccountOpeningBalance => "AccountOpeningBalance",
            Self::AllocationRule => "AllocationRule",
            Self::Budget => "Budget",
            Self::Category => "Category",
            Self::FundingSchedule => "FundingSchedule",
            Self::Household => "Household",
            Self::HouseholdInvitation => "HouseholdInvitation",
            Self::LedgerEntry => "LedgerEntry",
            Self::LoanBalance => "LoanBalance",
            Self::Member => "Member",
            Self::Pool => "Pool",
            Self::ProductAlias => "ProductAlias",
            Self::ProductConcept => "ProductConcept",
            Self::ProductVariant => "ProductVariant",
            Self::Purchase => "Purchase",
            Self::PurchaseCorrection => "PurchaseCorrection",
            Self::PurchaseItem => "PurchaseItem",
            Self::RecurringExpense => "RecurringExpense",
            Self::Settlement => "Settlement",
            Self::Tag => "Tag",
            Self::UnmatchedObservation => "UnmatchedObservation",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "Account" => Self::Account,
            "AccountIncome" => Self::AccountIncome,
            "AccountMovement" => Self::AccountMovement,
            "AccountOpeningBalance" => Self::AccountOpeningBalance,
            "AllocationRule" => Self::AllocationRule,
            "Budget" => Self::Budget,
            "Category" => Self::Category,
            "FundingSchedule" => Self::FundingSchedule,
            "Household" => Self::Household,
            "HouseholdInvitation" => Self::HouseholdInvitation,
            "LedgerEntry" => Self::LedgerEntry,
            "LoanBalance" => Self::LoanBalance,
            "Member" => Self::Member,
            "Pool" => Self::Pool,
            "ProductAlias" => Self::ProductAlias,
            "ProductConcept" => Self::ProductConcept,
            "ProductVariant" => Self::ProductVariant,
            "Purchase" => Self::Purchase,
            "PurchaseCorrection" => Self::PurchaseCorrection,
            "PurchaseItem" => Self::PurchaseItem,
            "RecurringExpense" => Self::RecurringExpense,
            "Settlement" => Self::Settlement,
            "Tag" => Self::Tag,
            "UnmatchedObservation" => Self::UnmatchedObservation,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeIdError {
    /// Base64urlとして復号できない、または種別とpayloadの区切りがない。
    InvalidEncoding,
    /// 種別が既知のノード種別ではない。
    UnknownKind,
    /// 要求した種別と異なる。
    WrongKind,
    /// payloadが16バイトのUUIDではない。
    InvalidPayload,
    /// UUIDがnil。
    NilUuid,
}

/// Relay IDを`Kind:`付きのBase64urlとして組み立てる。
pub fn encode(kind: NodeKind, id: Uuid) -> ID {
    encode_str(kind.as_str(), id)
}

/// 任意の種別名でRelay IDを組み立てる。
/// 種別が列挙型で表せない呼び出し元(購読イベントなど)があるため、文字列版も共通実装として残す。
pub fn encode_str(kind: &str, id: Uuid) -> ID {
    let mut payload = Vec::with_capacity(kind.len() + 17);
    payload.extend_from_slice(kind.as_bytes());
    payload.push(b':');
    payload.extend_from_slice(id.as_bytes());
    ID(URL_SAFE_NO_PAD.encode(payload))
}

/// Relay IDを種別とpayloadに分解する。
/// 種別ごとにpayloadの形式が異なる(Settlementは期間、UnmatchedObservationは参照を含む)ため、UUID前提の検証はここでは行わない。
pub fn split(value: &str) -> Result<(NodeKind, Vec<u8>), NodeIdError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| NodeIdError::InvalidEncoding)?;
    let separator = bytes
        .iter()
        .position(|byte| *byte == b':')
        .ok_or(NodeIdError::InvalidEncoding)?;
    let (kind, payload_with_separator) = bytes.split_at(separator);
    let kind = std::str::from_utf8(kind).map_err(|_| NodeIdError::InvalidEncoding)?;
    let kind = NodeKind::parse(kind).ok_or(NodeIdError::UnknownKind)?;
    Ok((kind, payload_with_separator[1..].to_vec()))
}

/// 16バイトのUUID payloadを検証して取り出す。
pub fn uuid_from_payload(payload: &[u8]) -> Result<Uuid, NodeIdError> {
    if payload.len() != 16 {
        return Err(NodeIdError::InvalidPayload);
    }
    let id = Uuid::from_slice(payload).map_err(|_| NodeIdError::InvalidPayload)?;
    if id.is_nil() {
        return Err(NodeIdError::NilUuid);
    }
    Ok(id)
}

pub fn decode(value: &str, expected: NodeKind) -> Result<Uuid, NodeIdError> {
    let (kind, payload) = split(value)?;
    if kind != expected {
        return Err(NodeIdError::WrongKind);
    }
    uuid_from_payload(&payload)
}

/// 任意の種別名を期待する文字列版。
pub fn decode_str(value: &str, expected_kind: &str) -> Result<Uuid, NodeIdError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| NodeIdError::InvalidEncoding)?;
    let separator = bytes
        .iter()
        .position(|byte| *byte == b':')
        .ok_or(NodeIdError::InvalidEncoding)?;
    let (kind, payload_with_separator) = bytes.split_at(separator);
    if kind != expected_kind.as_bytes() {
        return Err(NodeIdError::WrongKind);
    }
    uuid_from_payload(&payload_with_separator[1..])
}

/// Relay IDを種別とUUIDに分解する。nil UUIDは拒否する。
pub fn decode_any(value: &str) -> Result<(NodeKind, Uuid), NodeIdError> {
    let (kind, payload) = split(value)?;
    Ok((kind, uuid_from_payload(&payload)?))
}

pub(crate) fn encode_uuid(kind: &str, id: Uuid) -> ID {
    encode_str(kind, id)
}

pub(crate) fn try_encode_str(kind: &str, raw_id: &str) -> Result<ID, ()> {
    let id = Uuid::parse_str(raw_id).map_err(|_| ())?;
    if id.is_nil() {
        return Err(());
    }
    Ok(encode_str(kind, id))
}

pub fn decode_member_id(value: &str) -> Option<Uuid> {
    decode_uuid(value, "Member").ok()
}

pub fn decode_category_id(value: &str) -> Option<Uuid> {
    decode_uuid(value, "Category").ok()
}

pub(crate) fn decode_uuid(value: &str, expected_kind: &str) -> Result<Uuid, ()> {
    decode_str(value, expected_kind).map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{NodeIdError, NodeKind, decode, decode_any, encode};
    use uuid::Uuid;

    #[test]
    fn relay_ids_round_trip_through_the_shared_codec() {
        let id = Uuid::now_v7();

        let encoded = encode(NodeKind::Purchase, id);

        assert_eq!(decode(encoded.as_str(), NodeKind::Purchase), Ok(id));
        assert_eq!(decode_any(encoded.as_str()), Ok((NodeKind::Purchase, id)));
        assert_eq!(
            decode(encoded.as_str(), NodeKind::PurchaseItem),
            Err(NodeIdError::WrongKind)
        );
    }

    #[test]
    fn nil_uuids_are_rejected_when_decoding() {
        let encoded = encode(NodeKind::Household, Uuid::nil());

        assert_eq!(
            decode(encoded.as_str(), NodeKind::Household),
            Err(NodeIdError::NilUuid)
        );
        assert_eq!(decode_any(encoded.as_str()), Err(NodeIdError::NilUuid));
    }

    #[test]
    fn unknown_kinds_are_rejected() {
        let encoded = super::encode_str("Unknown", Uuid::now_v7());

        assert_eq!(decode_any(encoded.as_str()), Err(NodeIdError::UnknownKind));
    }
}
