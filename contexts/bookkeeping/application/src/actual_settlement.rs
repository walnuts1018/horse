use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payer {
    Member(String),
    Shared,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseExpense {
    pub payments_yen: Vec<(Payer, i64)>,
    pub amount_yen: i64,
    pub burdens_yen: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contribution {
    pub member_id: String,
    pub amount_yen: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalSettlement {
    pub from_member_id: String,
    pub to_member_id: String,
    pub amount_yen: i64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MemberActuals {
    pub personal_payments_yen: i64,
    pub shared_deposits_yen: i64,
    pub cost_share_yen: i64,
    pub settled_yen: i64,
    pub net_yen: i64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ActualSettlement {
    pub members: BTreeMap<String, MemberActuals>,
    pub shared_deposits_yen: i64,
    pub shared_expenses_yen: i64,
    pub shared_carry_yen: i64,
    pub unknown_payer_yen: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActualSettlementError {
    AmountOverflow,
    InvalidExpense,
    InvalidTransfer,
}

pub fn calculate_actual_settlement(
    purchases: impl IntoIterator<Item = PurchaseExpense>,
    deposits: impl IntoIterator<Item = Contribution>,
    repayments: impl IntoIterator<Item = PersonalSettlement>,
) -> Result<ActualSettlement, ActualSettlementError> {
    let mut result = ActualSettlement::default();
    for purchase in purchases {
        let mut paid_yen = 0_i64;
        for (_, amount_yen) in &purchase.payments_yen {
            if amount_yen.signum() != purchase.amount_yen.signum() {
                return Err(ActualSettlementError::InvalidExpense);
            }
            accumulate(&mut paid_yen, *amount_yen)?;
        }
        if paid_yen != purchase.amount_yen {
            return Err(ActualSettlementError::InvalidExpense);
        }
        if purchase
            .payments_yen
            .iter()
            .any(|(payer, _)| payer == &Payer::Unknown)
        {
            accumulate(
                &mut result.unknown_payer_yen,
                purchase
                    .amount_yen
                    .checked_abs()
                    .ok_or(ActualSettlementError::AmountOverflow)?,
            )?;
            continue;
        }
        for (payer, amount_yen) in purchase.payments_yen {
            match payer {
                Payer::Unknown => return Err(ActualSettlementError::InvalidExpense),
                Payer::Shared => accumulate(&mut result.shared_expenses_yen, amount_yen)?,
                Payer::Member(member_id) => accumulate(
                    &mut result
                        .members
                        .entry(member_id)
                        .or_default()
                        .personal_payments_yen,
                    amount_yen,
                )?,
            }
        }
        let mut burdens_yen = 0_i64;
        for (member_id, amount_yen) in purchase.burdens_yen {
            accumulate(&mut burdens_yen, amount_yen)?;
            accumulate(
                &mut result.members.entry(member_id).or_default().cost_share_yen,
                amount_yen,
            )?;
        }
        if burdens_yen != purchase.amount_yen {
            return Err(ActualSettlementError::InvalidExpense);
        }
    }
    for deposit in deposits {
        if deposit.amount_yen <= 0 {
            return Err(ActualSettlementError::InvalidTransfer);
        }
        accumulate(&mut result.shared_deposits_yen, deposit.amount_yen)?;
        accumulate(
            &mut result
                .members
                .entry(deposit.member_id)
                .or_default()
                .shared_deposits_yen,
            deposit.amount_yen,
        )?;
    }
    for repayment in repayments {
        if repayment.amount_yen <= 0 || repayment.from_member_id == repayment.to_member_id {
            return Err(ActualSettlementError::InvalidTransfer);
        }
        accumulate(
            &mut result
                .members
                .entry(repayment.from_member_id)
                .or_default()
                .settled_yen,
            repayment.amount_yen,
        )?;
        accumulate(
            &mut result
                .members
                .entry(repayment.to_member_id)
                .or_default()
                .settled_yen,
            -repayment.amount_yen,
        )?;
    }
    for member in result.members.values_mut() {
        for amount in [
            member.personal_payments_yen,
            member.shared_deposits_yen,
            member.settled_yen,
            member
                .cost_share_yen
                .checked_neg()
                .ok_or(ActualSettlementError::AmountOverflow)?,
        ] {
            accumulate(&mut member.net_yen, amount)?;
        }
    }
    result.shared_carry_yen = result
        .shared_deposits_yen
        .checked_sub(result.shared_expenses_yen)
        .ok_or(ActualSettlementError::AmountOverflow)?;
    Ok(result)
}

fn accumulate(sum: &mut i64, amount: i64) -> Result<(), ActualSettlementError> {
    *sum = sum
        .checked_add(amount)
        .ok_or(ActualSettlementError::AmountOverflow)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expense(payer: Payer, a: i64, b: i64) -> PurchaseExpense {
        PurchaseExpense {
            payments_yen: vec![(payer, a + b)],
            amount_yen: a + b,
            burdens_yen: vec![("a".into(), a), ("b".into(), b)],
        }
    }

    fn deposit(member_id: &str, amount_yen: i64) -> Contribution {
        Contribution {
            member_id: member_id.into(),
            amount_yen,
        }
    }

    #[test]
    fn settles_recorded_member_outlays_deposits_and_item_shares_exactly_once() {
        let purchases = [
            expense(Payer::Member("a".into()), 600, 900),
            expense(Payer::Member("b".into()), 300, 600),
            expense(Payer::Shared, 400, 600),
        ];
        let deposits = [deposit("a", 300), deposit("b", 700)];
        let before = calculate_actual_settlement(purchases.clone(), deposits.clone(), []).unwrap();
        assert_eq!(before.members["a"].net_yen, 500);
        assert_eq!(before.members["b"].net_yen, -500);
        assert_eq!(before.shared_carry_yen, 0);
        let after = calculate_actual_settlement(
            purchases,
            deposits,
            [PersonalSettlement {
                from_member_id: "b".into(),
                to_member_id: "a".into(),
                amount_yen: 500,
            }],
        )
        .unwrap();
        assert_eq!(after.members["a"].net_yen, 0);
        assert_eq!(after.members["b"].net_yen, 0);
    }

    #[test]
    fn a_refund_reduces_shared_spending_and_both_recorded_cost_shares() {
        let result = calculate_actual_settlement(
            [
                expense(Payer::Shared, 40, 60),
                expense(Payer::Shared, -10, -15),
            ],
            [deposit("a", 30), deposit("b", 45)],
            [],
        )
        .unwrap();
        assert_eq!(result.members["a"].net_yen, 0);
        assert_eq!(result.members["b"].net_yen, 0);
        assert_eq!(result.shared_expenses_yen, 75);
        assert_eq!(result.shared_carry_yen, 0);
    }

    #[test]
    fn mixed_item_shares_keep_their_own_signs_when_the_purchase_total_is_positive() {
        let result =
            calculate_actual_settlement([expense(Payer::Member("a".into()), 100, -20)], [], [])
                .unwrap();
        assert_eq!(result.members["a"].personal_payments_yen, 80);
        assert_eq!(result.members["a"].cost_share_yen, 100);
        assert_eq!(result.members["a"].net_yen, -20);
        assert_eq!(result.members["b"].cost_share_yen, -20);
        assert_eq!(result.members["b"].net_yen, 20);
    }

    #[test]
    fn zero_net_purchase_retains_offsetting_member_shares() {
        let result =
            calculate_actual_settlement([expense(Payer::Shared, 100, -100)], [], []).unwrap();
        assert_eq!(result.shared_expenses_yen, 0);
        assert_eq!(result.members["a"].net_yen, -100);
        assert_eq!(result.members["b"].net_yen, 100);
    }

    #[test]
    fn a_reassignment_reverses_the_original_payer_and_split_before_applying_the_new_one() {
        let result = calculate_actual_settlement(
            [
                expense(Payer::Member("a".into()), 400, 600),
                expense(Payer::Member("a".into()), -400, -600),
                expense(Payer::Shared, 200, 800),
            ],
            [deposit("a", 200), deposit("b", 800)],
            [],
        )
        .unwrap();
        assert_eq!(result.members["a"].personal_payments_yen, 0);
        assert_eq!(result.members["a"].net_yen, 0);
        assert_eq!(result.members["b"].net_yen, 0);
        assert_eq!(result.shared_expenses_yen, 1000);
        assert_eq!(result.shared_carry_yen, 0);
    }

    #[test]
    fn keeps_unused_pool_cash_separate_and_does_not_infer_an_unknown_payer() {
        let result = calculate_actual_settlement(
            [
                expense(Payer::Shared, 40, 60),
                expense(Payer::Unknown, 50, 150),
            ],
            [deposit("a", 100), deposit("b", 200)],
            [],
        )
        .unwrap();
        assert_eq!(result.members["a"].cost_share_yen, 40);
        assert_eq!(result.members["b"].cost_share_yen, 60);
        assert_eq!(result.unknown_payer_yen, 200);
        assert_eq!(result.shared_carry_yen, 200);
    }
}
