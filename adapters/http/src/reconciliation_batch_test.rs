use super::{ReconciliationObservation, reconciliation_candidate_rows};
use chrono::{Duration, Utc};
use diesel::ExpressionMethods;
use diesel_async::RunQueryDsl;
use horse_postgres_common::{
    AsyncPgConnection,
    schema::public::{
        extraction_jobs, household_members, households, members, source_documents,
        source_observations,
    },
};
use uuid::Uuid;

fn hash(value: &str) -> String {
    format!("{value:0<64}")
}

#[allow(clippy::too_many_arguments)]
fn observation(
    document_id: Uuid,
    source_reference: &str,
    hash: &str,
    order_id: &str,
    transaction_id: &str,
    merchant: &str,
    occurred_at: Option<chrono::DateTime<Utc>>,
    amount: i64,
    amount_missing: bool,
) -> ReconciliationObservation {
    ReconciliationObservation {
        document_id,
        source_reference: source_reference.to_owned(),
        hash: hash.to_owned(),
        source_kind: "receipt".to_owned(),
        transaction_kind: "RECEIPT_PURCHASE".to_owned(),
        order_id: order_id.to_owned(),
        transaction_id: transaction_id.to_owned(),
        merchant: merchant.to_owned(),
        occurred_at,
        amount,
        amount_missing,
        card_last4: String::new(),
    }
}

async fn insert_document(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    member_id: Uuid,
    document_id: Uuid,
    suffix: &str,
) -> Uuid {
    diesel::insert_into(source_documents::table)
        .values((
            source_documents::id.eq(document_id),
            source_documents::household_id.eq(household_id),
            source_documents::sha256.eq(hash(&format!("document-{suffix}"))),
            source_documents::object_key.eq(format!("test/{suffix}")),
            source_documents::mime_type.eq("application/pdf"),
            source_documents::source_kind.eq("receipt"),
            source_documents::original_filename.eq(format!("{suffix}.pdf")),
            source_documents::metadata.eq(serde_json::json!({})),
            source_documents::created_by.eq(member_id),
            source_documents::created_at.eq(Utc::now()),
        ))
        .execute(conn)
        .await
        .unwrap();
    let job_id = Uuid::now_v7();
    diesel::insert_into(extraction_jobs::table)
        .values((
            extraction_jobs::id.eq(job_id),
            extraction_jobs::household_id.eq(household_id),
            extraction_jobs::source_document_id.eq(document_id),
            extraction_jobs::idempotency_key.eq(format!("job-{suffix}")),
        ))
        .execute(conn)
        .await
        .unwrap();
    job_id
}

#[allow(clippy::too_many_arguments)]
async fn insert_observation(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    document_id: Uuid,
    job_id: Uuid,
    source_reference: &str,
    hash: &str,
    order_id: &str,
    transaction_id: &str,
    merchant: &str,
    occurred_at: Option<chrono::DateTime<Utc>>,
    amount: Option<i64>,
) {
    diesel::insert_into(source_observations::table)
        .values((
            source_observations::id.eq(Uuid::now_v7()),
            source_observations::household_id.eq(household_id),
            source_observations::source_document_id.eq(document_id),
            source_observations::extraction_job_id.eq(job_id),
            source_observations::source_reference.eq(source_reference),
            source_observations::source_hash.eq(hash.to_owned()),
            source_observations::source_kind.eq("receipt"),
            source_observations::transaction_kind.eq("RECEIPT_PURCHASE"),
            source_observations::external_order_id.eq(order_id),
            source_observations::external_transaction_id.eq(transaction_id),
            source_observations::merchant.eq(merchant),
            source_observations::occurred_at.eq(occurred_at),
            source_observations::amount_yen.eq(amount),
            source_observations::card_last4.eq(""),
        ))
        .execute(conn)
        .await
        .unwrap();
}

fn references(rows: &[ReconciliationObservation]) -> Vec<&str> {
    rows.iter()
        .map(|row| row.source_reference.as_str())
        .collect()
}

#[tokio::test]
async fn batched_candidate_rows_keep_per_candidate_filters() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let household_id = Uuid::now_v7();
    let member_id = Uuid::now_v7();
    let incoming_document = Uuid::now_v7();
    let counterpart_document = Uuid::now_v7();
    let far_document = Uuid::now_v7();
    let occurred_at = "2026-10-17T12:00:00Z"
        .parse::<chrono::DateTime<Utc>>()
        .unwrap();
    let hash_one = hash("hash-one");
    let hash_two = hash("hash-two");
    let hash_three = hash("hash-three");
    let hash_five = hash("hash-five");
    let hash_six = hash("hash-six");
    {
        let mut conn = pool.get().await.unwrap();
        diesel::insert_into(households::table)
            .values((
                households::id.eq(household_id),
                households::name.eq("Reconciliation batch household"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        diesel::insert_into(members::table)
            .values((
                members::id.eq(member_id),
                members::oidc_subject.eq("reconciliation-batch-member"),
                members::display_name.eq("Reconciliation batch member"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        diesel::insert_into(household_members::table)
            .values((
                household_members::household_id.eq(household_id),
                household_members::member_id.eq(member_id),
                household_members::role.eq("OWNER"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        let incoming_job = insert_document(
            &mut conn,
            household_id,
            member_id,
            incoming_document,
            "incoming",
        )
        .await;
        let counterpart_job = insert_document(
            &mut conn,
            household_id,
            member_id,
            counterpart_document,
            "counterpart",
        )
        .await;
        let far_job =
            insert_document(&mut conn, household_id, member_id, far_document, "far").await;
        // ハッシュ一致で拾われる行。
        insert_observation(
            &mut conn,
            household_id,
            counterpart_document,
            counterpart_job,
            "a:1",
            &hash_one,
            "",
            "",
            "Amazon",
            Some(occurred_at),
            Some(1000),
        )
        .await;
        // 反対符号の金額と取引IDで拾われる行。
        insert_observation(
            &mut conn,
            household_id,
            counterpart_document,
            counterpart_job,
            "a:2",
            &hash_two,
            "",
            "txn-2",
            "Amazon",
            Some(occurred_at + Duration::hours(1)),
            Some(-1000),
        )
        .await;
        // 時間窓の外にある行。
        insert_observation(
            &mut conn,
            household_id,
            far_document,
            far_job,
            "c:1",
            &hash_three,
            "",
            "",
            "Other",
            Some(occurred_at + Duration::hours(100)),
            Some(1000),
        )
        .await;
        // 問い合わせ対象の文書自身に属する行は除外される。
        insert_observation(
            &mut conn,
            household_id,
            incoming_document,
            incoming_job,
            "d:1",
            &hash_one,
            "",
            "",
            "Amazon",
            Some(occurred_at),
            Some(1000),
        )
        .await;
        // 金額がNULLでも時間窓内なら近傍候補になる行。
        insert_observation(
            &mut conn,
            household_id,
            counterpart_document,
            counterpart_job,
            "a:3",
            &hash_five,
            "",
            "",
            "Amazon",
            Some(occurred_at),
            None,
        )
        .await;
        // 注文番号一致だけで拾われる行。
        insert_observation(
            &mut conn,
            household_id,
            counterpart_document,
            counterpart_job,
            "a:4",
            &hash_six,
            "order-1",
            "",
            "Different",
            Some(occurred_at - Duration::hours(2)),
            Some(5000),
        )
        .await;
    }
    let incoming = vec![
        observation(
            incoming_document,
            "d:1",
            &hash_one,
            "order-1",
            "",
            "Amazon",
            Some(occurred_at),
            1000,
            false,
        ),
        observation(
            incoming_document,
            "d:2",
            "",
            "",
            "txn-2",
            "Amazon",
            Some(occurred_at + Duration::hours(1)),
            -1000,
            false,
        ),
        observation(
            incoming_document,
            "d:3",
            "",
            "",
            "",
            "",
            Some(occurred_at),
            1000,
            false,
        ),
    ];
    let mut conn = pool.get().await.unwrap();
    let (candidates, truncated) =
        reconciliation_candidate_rows(&mut conn, household_id, incoming_document, &incoming)
            .await
            .unwrap();
    assert!(!truncated);
    assert_eq!(references(&candidates[0]), vec!["a:1", "a:4", "a:3", "a:2"]);
    assert_eq!(candidates[1][0].source_reference, "a:2");
    let mut remaining = references(&candidates[1][1..]).to_vec();
    remaining.sort_unstable();
    assert_eq!(remaining, vec!["a:1", "a:3"]);
    assert!(candidates[2].is_empty());
    drop(conn);
    postgres.terminate().await.unwrap();
}
