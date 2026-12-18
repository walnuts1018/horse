use bookkeeping_domain::review::ReviewStatus;
use diesel::{
    ExpressionMethods, QueryDsl,
    dsl::{Eq, Filter, NotEq},
};

use crate::schema::public::purchases;

// 却下済み会計の元仕訳が変わると、逆仕訳が変更後の金額を相殺できなくなる。編集時はロック対象から除外する。
pub(crate) fn editable_purchases()
-> Filter<purchases::table, NotEq<purchases::review_status, &'static str>> {
    purchases::table.filter(purchases::review_status.ne(ReviewStatus::Rejected.as_str()))
}

// 保留中に訂正仕訳を作ると、会計を却下しても訂正仕訳が残る。訂正は確認済みの会計だけに許可する。
pub(crate) fn correctable_purchases()
-> Filter<purchases::table, Eq<purchases::review_status, &'static str>> {
    purchases::table.filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
}
