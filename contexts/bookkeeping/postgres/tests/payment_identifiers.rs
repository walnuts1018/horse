use bookkeeping_application::payment_identifiers::{
    ManagePaymentIdentifiers, PaymentIdentifiers, PaymentIdentifiersError,
};
use bookkeeping_domain::purchase_payer::{PaymentIdentifierOwner, PurchasePayer};
use bookkeeping_postgres::{
    AsyncPgConnection,
    payment_identifiers::PostgresPaymentIdentifiers,
    purchase_payer::find_payment_identifier_owner,
    schema::public::{household_members, households, members},
};
use diesel::{ExpressionMethods, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::connect;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn payment_labels_are_managed_by_household_owners_and_resolve_only_in_their_household() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    let mut conn = pool.get().await.unwrap();
    let household_id = create_household(&mut conn, "North").await;
    let other_household = create_household(&mut conn, "South").await;
    let owner = create_member(&mut conn, household_id, "OWNER").await;
    let member = create_member(&mut conn, household_id, "MEMBER").await;
    let other_owner = create_member(&mut conn, other_household, "OWNER").await;
    let scope = ManagePaymentIdentifiers {
        household_id,
        actor_id: owner,
    };
    let member_scope = ManagePaymentIdentifiers {
        actor_id: member,
        ..scope
    };
    let other_scope = ManagePaymentIdentifiers {
        household_id: other_household,
        actor_id: other_owner,
    };
    let service = PostgresPaymentIdentifiers::new(pool.clone());
    let card = PaymentIdentifierOwner {
        payer: PurchasePayer::Shared,
        used_by_member_id: Some(member),
    };

    assert!(matches!(
        service.list(member_scope).await,
        Err(PaymentIdentifiersError::NotFound)
    ));
    assert!(matches!(
        service
            .save(member_scope, None, "VISA 1234".into(), card)
            .await,
        Err(PaymentIdentifiersError::NotFound)
    ));
    assert!(matches!(
        service
            .save(
                scope,
                None,
                "VISA 1234".into(),
                PaymentIdentifierOwner {
                    used_by_member_id: Some(other_owner),
                    ..card
                }
            )
            .await,
        Err(PaymentIdentifiersError::InvalidMember)
    ));
    let id = service
        .save(scope, None, " VISA 1234 ".into(), card)
        .await
        .unwrap()
        .id;
    assert_eq!(service.list(scope).await.unwrap()[0].label, "VISA 1234");
    assert!(matches!(
        service.save(scope, None, "visa 1234".into(), card).await,
        Err(PaymentIdentifiersError::DuplicateLabel)
    ));
    assert!(matches!(
        service
            .save(
                other_scope,
                Some(id),
                "Changed".into(),
                PaymentIdentifierOwner {
                    used_by_member_id: None,
                    ..card
                }
            )
            .await,
        Err(PaymentIdentifiersError::NotFound)
    ));
    assert!(matches!(
        service.delete(other_scope, id).await,
        Err(PaymentIdentifiersError::NotFound)
    ));
    assert!(matches!(
        service.delete(member_scope, id).await,
        Err(PaymentIdentifiersError::NotFound)
    ));
    assert_eq!(
        find_payment_identifier_owner(&mut conn, household_id, "visa 1234")
            .await
            .unwrap(),
        Some(card)
    );
    assert_eq!(
        find_payment_identifier_owner(&mut conn, other_household, "VISA 1234")
            .await
            .unwrap(),
        None
    );
    let personal = PaymentIdentifierOwner {
        payer: PurchasePayer::Member(owner),
        used_by_member_id: Some(member),
    };
    let result = service
        .save(scope, Some(id), "別の決済ラベル".into(), personal)
        .await
        .unwrap();
    assert_eq!(result.owner, personal);
    assert_eq!(
        find_payment_identifier_owner(&mut conn, household_id, "VISA 1234")
            .await
            .unwrap(),
        None
    );
    service.delete(scope, id).await.unwrap();
    assert!(service.list(scope).await.unwrap().is_empty());
}

async fn create_household(conn: &mut AsyncPgConnection, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    insert_into(households::table)
        .values((households::id.eq(id), households::name.eq(name)))
        .execute(conn)
        .await
        .unwrap();
    id
}

async fn create_member(conn: &mut AsyncPgConnection, household_id: Uuid, role: &str) -> Uuid {
    let id = Uuid::now_v7();
    insert_into(members::table)
        .values((
            members::id.eq(id),
            members::oidc_subject.eq(id.to_string()),
            members::display_name.eq(role),
        ))
        .execute(conn)
        .await
        .unwrap();
    insert_into(household_members::table)
        .values((
            household_members::household_id.eq(household_id),
            household_members::member_id.eq(id),
            household_members::role.eq(role),
        ))
        .execute(conn)
        .await
        .unwrap();
    id
}
