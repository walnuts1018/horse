use bookkeeping_domain::{
    RecordedYen,
    purchase_commands::{CreatePurchaseCommand, CreatePurchaseItem},
    review::{ReviewOrigin, ReviewStatus},
};
use diesel::{ExpressionMethods, result::Error};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use crate::{
    AsyncPgConnection, persistence_values,
    schema::public::{purchase_items, purchases},
};

pub async fn insert_purchase(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
    purchase_id: Uuid,
    purchase: &CreatePurchaseCommand,
    confirmed: bool,
    origin: ReviewOrigin,
) -> Result<(), Error> {
    use purchases::dsl as p;

    let (status, review, confirmed_by, confirmed_at) = if confirmed {
        (
            "POSTED",
            ReviewStatus::Confirmed,
            Some(actor_id),
            Some(chrono::Utc::now()),
        )
    } else {
        ("DRAFT", ReviewStatus::Pending, None, None)
    };
    diesel::insert_into(p::purchases)
        .values((
            p::id.eq(purchase_id),
            p::household_id.eq(household_id),
            p::created_by.eq(actor_id),
            p::occurred_at.eq(purchase.occurred_at.value()),
            p::merchant.eq(purchase.merchant.trim()),
            p::status.eq(status),
            p::allocation_rule_version.eq(0_i64),
            p::date_precision.eq(persistence_values::date_precision(purchase.date_precision)),
            p::origin.eq(persistence_values::purchase_origin(purchase.origin)),
            p::review_status.eq(review.as_str()),
            p::created_by_kind.eq(origin.as_str()),
            p::confirmed_by_member_id.eq(confirmed_by),
            p::confirmed_at.eq(confirmed_at),
        ))
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn insert_purchase_item(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    item_id: Uuid,
    item: &CreatePurchaseItem,
    amount: RecordedYen,
    origin: ReviewOrigin,
) -> Result<(), Error> {
    use purchase_items::dsl as i;

    let measure = item.quantity;
    let price = item.printed_unit_price.as_ref();
    diesel::insert_into(i::purchase_items)
        .values((
            i::id.eq(item_id),
            i::household_id.eq(household_id),
            i::purchase_id.eq(purchase_id),
            i::name.eq(item.name.trim()),
            i::amount_yen.eq(amount.value()),
            i::created_by_kind.eq(origin.as_str()),
            i::category_id.eq(item.category_id.map(|category| category.value())),
            i::product_variant_id.eq(item.product_variant_id.map(|product| product.value())),
            i::quantity_numerator.eq(measure.map(|value| value.numerator())),
            i::quantity_denominator.eq(measure.map(|value| value.denominator())),
            i::quantity_unit
                .eq(measure.map(|value| persistence_values::quantity_unit(value.unit()))),
            i::printed_unit_price_yen.eq(price.map(|value| value.amount_yen.value())),
            i::printed_unit_price_quantity_numerator.eq(price.map(|value| value.basis.numerator())),
            i::printed_unit_price_quantity_denominator
                .eq(price.map(|value| value.basis.denominator())),
            i::printed_unit_price_unit
                .eq(price.map(|value| persistence_values::quantity_unit(value.basis.unit()))),
        ))
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn update_purchase_item(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    purchase_id: Uuid,
    item_id: Uuid,
    item: &CreatePurchaseItem,
    amount: RecordedYen,
) -> Result<(), Error> {
    use diesel::QueryDsl;
    use purchase_items::dsl as i;

    let measure = item.quantity;
    let price = item.printed_unit_price.as_ref();
    diesel::update(
        i::purchase_items
            .find(item_id)
            .filter(i::household_id.eq(household_id))
            .filter(i::purchase_id.eq(purchase_id)),
    )
    .set((
        i::revision.eq(i::revision + 1_i64),
        i::updated_at.eq(chrono::Utc::now()),
        i::name.eq(item.name.trim()),
        i::amount_yen.eq(amount.value()),
        i::category_id.eq(item.category_id.map(|category| category.value())),
        i::product_variant_id.eq(item.product_variant_id.map(|product| product.value())),
        i::quantity_numerator.eq(measure.map(|value| value.numerator())),
        i::quantity_denominator.eq(measure.map(|value| value.denominator())),
        i::quantity_unit.eq(measure.map(|value| persistence_values::quantity_unit(value.unit()))),
        i::printed_unit_price_yen.eq(price.map(|value| value.amount_yen.value())),
        i::printed_unit_price_quantity_numerator.eq(price.map(|value| value.basis.numerator())),
        i::printed_unit_price_quantity_denominator.eq(price.map(|value| value.basis.denominator())),
        i::printed_unit_price_unit
            .eq(price.map(|value| persistence_values::quantity_unit(value.basis.unit()))),
    ))
    .execute(conn)
    .await?;
    Ok(())
}
