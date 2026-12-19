use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_postgres_common::schema::public::{
    household_members, households, members, purchase_item_member_allocations, purchase_items,
    purchases,
};
use horse_test_infra::{TestPostgres, apply_migrations};
use household_postgres::{
    AsyncPgConnection, MemberAllocationError, MemberAllocationIssue, MemberAllocationWeight,
    PurchaseItemAllocationRequest,
    member_allocation::{get_member_allocation_defaults, set_member_allocation_defaults},
    persist_purchase_member_allocations,
};
use uuid::Uuid;

#[tokio::test]
async fn effective_defaults_and_overrides_are_snapshotted_by_purchase_date() {
    let db = TestPostgres::start().await.unwrap();
    apply_migrations(db.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(db.connection_url())
        .await
        .unwrap();
    let (household, owner, member, outside) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let mut conn = pool.get().await.unwrap();
    insert_into(households::table)
        .values((households::id.eq(household), households::name.eq("旅行")))
        .execute(&mut conn)
        .await
        .unwrap();
    for (id, label, role) in [
        (owner, "owner", "OWNER"),
        (member, "member", "MEMBER"),
        (outside, "outside", "MEMBER"),
    ] {
        insert_into(members::table)
            .values((
                members::id.eq(id),
                members::oidc_subject.eq(label),
                members::display_name.eq(label),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
        if id != outside {
            insert_into(household_members::table)
                .values((
                    household_members::household_id.eq(household),
                    household_members::member_id.eq(id),
                    household_members::role.eq(role),
                ))
                .execute(&mut conn)
                .await
                .unwrap();
        }
    }
    let date = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
    let weights = |a, b| {
        [
            MemberAllocationWeight {
                member_id: owner,
                weight: a,
            },
            MemberAllocationWeight {
                member_id: member,
                weight: b,
            },
        ]
    };
    set_member_allocation_defaults(&pool, owner, household, date(19), &weights(2, 3))
        .await
        .unwrap();
    set_member_allocation_defaults(&pool, owner, household, date(20), &weights(1, 2))
        .await
        .unwrap();
    assert!(matches!(
        set_member_allocation_defaults(
            &pool,
            owner,
            household,
            date(19),
            &[MemberAllocationWeight {
                member_id: outside,
                weight: 1
            }]
        )
        .await,
        Err(MemberAllocationError::Invalid(
            MemberAllocationIssue::InvalidMember
        ))
    ));
    assert!(matches!(
        set_member_allocation_defaults(&pool, member, household, date(19), &weights(1, 1)).await,
        Err(MemberAllocationError::NotFound)
    ));
    let as_of = get_member_allocation_defaults(&pool, member, household, date(19))
        .await
        .unwrap()
        .into_iter()
        .map(|weight| (weight.member_id, weight.weight))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(as_of, BTreeMap::from([(owner, 2), (member, 3)]));

    let first = insert_purchase(
        &mut conn,
        household,
        owner,
        "2026-12-19T14:59:59Z".parse().unwrap(),
        &[],
        &[&[], &weights(3, 2)],
    )
    .await;
    let second = insert_purchase(
        &mut conn,
        household,
        owner,
        "2026-12-19T15:00:00Z".parse().unwrap(),
        &[],
        &[&[]],
    )
    .await;
    let explicit = insert_purchase(
        &mut conn,
        household,
        owner,
        "2026-12-19T15:00:00Z".parse().unwrap(),
        &weights(1, 1),
        &[&[]],
    )
    .await;

    set_member_allocation_defaults(&pool, owner, household, date(19), &weights(9, 1))
        .await
        .unwrap();
    for (item, expected) in [
        (first[0], [120, 180]),
        (first[1], [180, 120]),
        (second[0], [100, 200]),
        (explicit[0], [150, 150]),
    ] {
        let snapshot = purchase_item_member_allocations::table
            .filter(purchase_item_member_allocations::item_id.eq(item))
            .select((
                purchase_item_member_allocations::member_id,
                purchase_item_member_allocations::amount_yen,
            ))
            .load::<(Uuid, i64)>(&mut conn)
            .await
            .unwrap()
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        assert_eq!(
            snapshot,
            BTreeMap::from([(owner, expected[0]), (member, expected[1])])
        );
    }
}

async fn insert_purchase(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    owner: Uuid,
    occurred_at: DateTime<Utc>,
    weights: &[MemberAllocationWeight],
    item_weights: &[&[MemberAllocationWeight]],
) -> Vec<Uuid> {
    conn.transaction::<_, MemberAllocationError, _>(async move |conn| {
        let purchase = Uuid::now_v7();
        insert_into(purchases::table)
            .values((
                purchases::id.eq(purchase),
                purchases::household_id.eq(household),
                purchases::occurred_at.eq(occurred_at),
                purchases::created_by.eq(owner),
                purchases::allocation_rule_version.eq(1_i64),
            ))
            .execute(conn)
            .await?;
        let mut items = Vec::new();
        for &allocations in item_weights {
            let item = Uuid::now_v7();
            insert_into(purchase_items::table)
                .values((
                    purchase_items::id.eq(item),
                    purchase_items::household_id.eq(household),
                    purchase_items::purchase_id.eq(purchase),
                    purchase_items::name.eq("食料"),
                    purchase_items::amount_yen.eq(300_i64),
                ))
                .execute(conn)
                .await?;
            items.push(PurchaseItemAllocationRequest {
                item_id: item,
                amount_yen: 300,
                allocations: allocations.to_vec(),
            });
        }
        persist_purchase_member_allocations(
            conn,
            household,
            purchase,
            occurred_at,
            weights,
            &items,
        )
        .await?;
        Ok(items.into_iter().map(|item| item.item_id).collect())
    })
    .await
    .unwrap()
}
