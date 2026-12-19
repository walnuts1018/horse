use chrono::{DateTime, Utc};

use crate::{MemberId, PurchaseLifecycle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewOrigin {
    Human,
    Agent,
    Import,
}

impl ReviewOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
            Self::Import => "import",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewStatus {
    Pending,
    Confirmed,
    Rejected,
    Deleted,
}

impl ReviewStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
            Self::Rejected => "rejected",
            Self::Deleted => "deleted",
        }
    }

    pub const fn is_confirmed(self) -> bool {
        matches!(self, Self::Confirmed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewConfirmation {
    pub reviewer: MemberId,
    pub at: DateTime<Utc>,
}

/// 確認者と時刻は認証済みの人間の操作から取得する。エージェントや取込処理の入力には確認情報を持たせない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InitialReview {
    Human {
        confirmation: Option<ReviewConfirmation>,
    },
    Agent,
    Import,
}

impl InitialReview {
    pub fn into_metadata(self) -> (ReviewOrigin, ReviewState) {
        match self {
            Self::Human { confirmation } => (
                ReviewOrigin::Human,
                confirmation.map_or(ReviewState::Pending, ReviewState::Confirmed),
            ),
            Self::Agent => (ReviewOrigin::Agent, ReviewState::Pending),
            Self::Import => (ReviewOrigin::Import, ReviewState::Pending),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewState {
    Pending,
    Confirmed(ReviewConfirmation),
    Rejected,
    Deleted,
}

impl ReviewState {
    pub const fn status(&self) -> ReviewStatus {
        match self {
            Self::Pending => ReviewStatus::Pending,
            Self::Confirmed(_) => ReviewStatus::Confirmed,
            Self::Rejected => ReviewStatus::Rejected,
            Self::Deleted => ReviewStatus::Deleted,
        }
    }
}

/// 確認済み・却下済みの記録を再レビューすると履歴上の確定が上書きされるため、仮登録だけを受け付ける。
pub fn decide_review(
    current: ReviewStatus,
    decision: HumanReviewDecision,
) -> Result<ReviewState, ReviewNotPending> {
    if current != ReviewStatus::Pending {
        return Err(ReviewNotPending(current));
    }
    Ok(match decision {
        HumanReviewDecision::Confirm(confirmation) => ReviewState::Confirmed(confirmation),
        HumanReviewDecision::Reject => ReviewState::Rejected,
        HumanReviewDecision::Delete => ReviewState::Deleted,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HumanReviewDecision {
    Confirm(ReviewConfirmation),
    Reject,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewNotPending(pub ReviewStatus);

/// 確認前の転記済み会計と確定済み会計を一緒に集計すると、確認前の金額が確定額に入る。精算の主表示と参考表示の集計対象を区別する。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettlementVisibility {
    Excluded,
    PendingViewOnly,
    BothViews,
}

impl SettlementVisibility {
    pub const fn for_purchase(lifecycle: PurchaseLifecycle, review: ReviewStatus) -> Self {
        match lifecycle {
            PurchaseLifecycle::Draft => Self::Excluded,
            PurchaseLifecycle::Posted => Self::for_posted(review),
        }
    }

    pub const fn for_transfer(
        treatment: TransferSettlementTreatment,
        review: ReviewStatus,
    ) -> Self {
        match treatment {
            TransferSettlementTreatment::Normal | TransferSettlementTreatment::Waived => {
                Self::for_posted(review)
            }
            TransferSettlementTreatment::Excluded => Self::Excluded,
        }
    }

    const fn for_posted(review: ReviewStatus) -> Self {
        match review {
            ReviewStatus::Pending => Self::PendingViewOnly,
            ReviewStatus::Confirmed => Self::BothViews,
            ReviewStatus::Rejected | ReviewStatus::Deleted => Self::Excluded,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferSettlementTreatment {
    Normal,
    Waived,
    Excluded,
}

impl TransferSettlementTreatment {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Waived => "waived",
            Self::Excluded => "excluded",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn confirmation() -> ReviewConfirmation {
        ReviewConfirmation {
            reviewer: MemberId::new("reviewer").unwrap(),
            at: DateTime::from_timestamp(0, 0).unwrap(),
        }
    }

    #[test]
    fn only_human_creation_can_supply_a_confirmation() {
        assert_eq!(
            InitialReview::Agent.into_metadata(),
            (ReviewOrigin::Agent, ReviewState::Pending)
        );
        assert_eq!(
            InitialReview::Import.into_metadata(),
            (ReviewOrigin::Import, ReviewState::Pending)
        );
        assert_eq!(
            InitialReview::Human { confirmation: None }.into_metadata(),
            (ReviewOrigin::Human, ReviewState::Pending)
        );
        let reviewed = confirmation();
        assert_eq!(
            InitialReview::Human {
                confirmation: Some(reviewed.clone()),
            }
            .into_metadata(),
            (ReviewOrigin::Human, ReviewState::Confirmed(reviewed))
        );
    }

    #[test]
    fn a_human_can_resolve_only_pending_reviews() {
        let reviewed = confirmation();
        assert_eq!(
            decide_review(
                ReviewStatus::Pending,
                HumanReviewDecision::Confirm(reviewed.clone())
            ),
            Ok(ReviewState::Confirmed(reviewed.clone()))
        );
        assert_eq!(
            decide_review(ReviewStatus::Pending, HumanReviewDecision::Reject),
            Ok(ReviewState::Rejected)
        );
        for status in [ReviewStatus::Confirmed, ReviewStatus::Rejected] {
            assert_eq!(
                decide_review(status, HumanReviewDecision::Confirm(reviewed.clone())),
                Err(ReviewNotPending(status))
            );
            assert_eq!(
                decide_review(status, HumanReviewDecision::Reject),
                Err(ReviewNotPending(status))
            );
        }
    }

    #[test]
    fn settlement_separates_posted_pending_and_excludes_drafts_and_rejections() {
        use PurchaseLifecycle::{Draft, Posted};
        use ReviewStatus::{Confirmed, Pending, Rejected};
        use SettlementVisibility::{BothViews, Excluded, PendingViewOnly};

        for (status, posted_visibility) in [
            (Pending, PendingViewOnly),
            (Confirmed, BothViews),
            (Rejected, Excluded),
        ] {
            assert_eq!(SettlementVisibility::for_purchase(Draft, status), Excluded);
            assert_eq!(
                SettlementVisibility::for_purchase(Posted, status),
                posted_visibility
            );
        }
    }

    #[test]
    fn a_waived_transfer_contributes_the_same_as_normal() {
        use ReviewStatus::{Confirmed, Pending, Rejected};
        use SettlementVisibility::{BothViews, Excluded, PendingViewOnly};

        for (status, visible) in [
            (Pending, PendingViewOnly),
            (Confirmed, BothViews),
            (Rejected, Excluded),
        ] {
            assert_eq!(
                SettlementVisibility::for_transfer(TransferSettlementTreatment::Normal, status),
                visible
            );
            assert_eq!(
                SettlementVisibility::for_transfer(TransferSettlementTreatment::Waived, status),
                visible
            );
            assert_eq!(
                SettlementVisibility::for_transfer(TransferSettlementTreatment::Excluded, status),
                Excluded
            );
        }
    }
}
