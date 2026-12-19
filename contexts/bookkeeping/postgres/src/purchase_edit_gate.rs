use bookkeeping_domain::review::ReviewStatus;
use diesel::{
    ExpressionMethods, QueryDsl,
    dsl::{Eq, EqAny, Filter, sql},
    expression::SqlLiteral,
    sql_types::Bool,
};

use crate::schema::public::purchases;

type LegacyEditable = Filter<
    Filter<purchases::table, EqAny<purchases::review_status, [&'static str; 2]>>,
    SqlLiteral<Bool>,
>;
type LegacyCorrectable =
    Filter<Filter<purchases::table, Eq<purchases::review_status, &'static str>>, SqlLiteral<Bool>>;

fn legacy_purchase() -> SqlLiteral<Bool> {
    // 旧編集は口座・プールの仕訳だけを更新するため、支払元と品目別負担で計上した会計には適用できない。
    sql::<Bool>(
        "NOT EXISTS (SELECT 1 FROM purchase_payers pp
          WHERE pp.purchase_id = purchases.id AND pp.household_id = purchases.household_id)",
    )
}

// 却下済み会計の元仕訳が変わると、逆仕訳が変更後の金額を相殺できなくなる。編集時はロック対象から除外する。
pub(crate) fn editable_purchases() -> LegacyEditable {
    purchases::table
        .filter(purchases::review_status.eq_any([
            ReviewStatus::Pending.as_str(),
            ReviewStatus::Confirmed.as_str(),
        ]))
        .filter(legacy_purchase())
}

// 保留中に訂正仕訳を作ると、会計を却下しても訂正仕訳が残る。訂正は確認済みの会計だけに許可する。
pub(crate) fn correctable_purchases() -> LegacyCorrectable {
    purchases::table
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .filter(legacy_purchase())
}
