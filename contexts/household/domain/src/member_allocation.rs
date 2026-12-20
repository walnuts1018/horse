use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct MemberAllocationWeight {
    pub member_id: Uuid,
    pub weight: i32,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct PurchaseItemAllocationRequest {
    pub item_id: Uuid,
    pub amount_yen: i64,
    pub allocations: Vec<MemberAllocationWeight>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum MemberAllocationIssue {
    Empty,
    DuplicateMember,
    InvalidMember,
    FormerMemberFallback,
    InvalidWeight,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct MemberAllocation(BTreeMap<Uuid, i32>);

impl MemberAllocation {
    pub fn new(
        weights: &[MemberAllocationWeight],
        members: &BTreeSet<Uuid>,
    ) -> Result<Self, MemberAllocationIssue> {
        if weights.is_empty() {
            return Err(MemberAllocationIssue::Empty);
        }
        let mut allocation = BTreeMap::new();
        for &MemberAllocationWeight { member_id, weight } in weights {
            if weight <= 0 {
                return Err(MemberAllocationIssue::InvalidWeight);
            }
            if !members.contains(&member_id) {
                return Err(MemberAllocationIssue::InvalidMember);
            }
            if allocation.insert(member_id, weight).is_some() {
                return Err(MemberAllocationIssue::DuplicateMember);
            }
        }
        Ok(Self(allocation))
    }

    pub fn weights(&self) -> impl Iterator<Item = MemberAllocationWeight> + '_ {
        self.0
            .iter()
            .map(|(&member_id, &weight)| MemberAllocationWeight { member_id, weight })
    }

    pub fn split_yen(
        &self,
        amount_yen: i64,
    ) -> impl Iterator<Item = (MemberAllocationWeight, i64)> + '_ {
        let amount = i128::from(amount_yen).abs();
        let divisor: i128 = self.0.values().copied().map(i128::from).sum();
        let mut parts: Vec<_> = self
            .weights()
            .map(|weight| {
                let numerator = amount * i128::from(weight.weight);
                (weight, numerator / divisor, numerator % divisor)
            })
            .collect();
        let mut remaining = amount - parts.iter().map(|(_, yen, _)| yen).sum::<i128>();
        parts.sort_unstable_by_key(|(weight, _, remainder)| {
            (std::cmp::Reverse(*remainder), weight.member_id)
        });
        for (_, yen, _) in &mut parts {
            if remaining == 0 {
                break;
            }
            *yen += 1;
            remaining -= 1;
        }
        parts.into_iter().map(move |(weight, yen, _)| {
            let signed = if amount_yen.is_negative() { -yen } else { yen };
            (weight, i64::try_from(signed).expect("share fits in total"))
        })
    }
}

pub fn allocation_date(occurred_at: DateTime<Utc>) -> NaiveDate {
    let tokyo = FixedOffset::east_opt(9 * 60 * 60).expect("valid Tokyo offset");
    occurred_at.with_timezone(&tokyo).date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_integer_yen_and_returns_inverse_for_refunds() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let weights = [
            MemberAllocationWeight {
                member_id: b,
                weight: 1,
            },
            MemberAllocationWeight {
                member_id: a,
                weight: 1,
            },
        ];
        let allocation = MemberAllocation::new(&weights, &BTreeSet::from([a, b])).unwrap();
        let split = |amount| {
            allocation
                .split_yen(amount)
                .map(|(weight, yen)| (weight.member_id, yen))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(split(3), BTreeMap::from([(a, 2), (b, 1)]));
        assert_eq!(split(-3), BTreeMap::from([(a, -2), (b, -1)]));
        assert_eq!(split(i64::MIN).values().sum::<i64>(), i64::MIN);
    }

    #[test]
    fn uses_tokyo_date_for_utc_instants_crossing_midnight() {
        let date = |value: &str| allocation_date(value.parse().unwrap());
        assert_eq!(
            date("2026-12-19T14:59:59Z"),
            NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
        );
        assert_eq!(
            date("2026-12-19T15:00:00Z"),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
        );
    }
}
