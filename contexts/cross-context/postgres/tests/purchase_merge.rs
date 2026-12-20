use std::collections::BTreeMap;

use bookkeeping_postgres::settlement_query::live_outstanding;
use chrono::{TimeZone, Utc};
use cross_context_postgres::{
    create_purchase_workflow::find_mcp_purchase_registration,
    purchase_correction_approvals::{Actor, list},
    purchase_merge::{MergeCommand, MergeError, PurchaseVersion, apply, merged_into, preview},
};
use diesel::{
    ExpressionMethods, QueryDsl, QueryableByName, sql_query,
    sql_types::{Jsonb, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::{evidence_links, purchase_items, purchases};
use horse_test_infra::{TestPostgres, apply_migrations};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(QueryableByName)]
struct ProposalHistory {
    #[diesel(sql_type = Jsonb)]
    history: Value,
}

const READ_PROPOSAL_HISTORY: &str = "
    SELECT jsonb_agg(to_jsonb(q) ORDER BY q.id) AS history
    FROM mcp_purchase_correction_proposals q";

#[tokio::test]
async fn merge_preserves_settlement_item_and_evidence_identity_under_revision_checks() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let u = Uuid::from_u128;
    let (household, actor, member, destination, source, evidence) =
        (u(1), u(2), u(3), u(0x10), u(0x11), u(0x31));
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(r#"
        INSERT INTO households(id, name)
        VALUES ('00000000-0000-0000-0000-000000000001', 'Test');
        INSERT INTO members(id, oidc_subject, display_name)
        VALUES ('00000000-0000-0000-0000-000000000002', 'actor', 'Actor'),
               ('00000000-0000-0000-0000-000000000003', 'member', 'Member');
        INSERT INTO household_members(household_id, member_id, role)
        VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER'),
               ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'MEMBER');
        INSERT INTO purchases(id, household_id, occurred_at, merchant, status, review_status, created_by, allocation_rule_version)
        SELECT id::uuid, '00000000-0000-0000-0000-000000000001', '2026-05-02T00:00:00Z', 'Shop',
               'POSTED', 'confirmed', '00000000-0000-0000-0000-000000000002', 0
        FROM (VALUES ('00000000-0000-0000-0000-000000000010'),
                     ('00000000-0000-0000-0000-000000000011')) AS records(id);
        INSERT INTO purchase_payers(purchase_id, household_id, kind, member_id)
        SELECT id, household_id, 'MEMBER', created_by FROM purchases;
        INSERT INTO purchase_items(id, household_id, purchase_id, name, amount_yen)
        SELECT item.id::uuid, purchase.household_id, purchase.id, 'Item', item.amount
        FROM (VALUES
            ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000010', 1200),
            ('00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000011', -300),
            ('00000000-0000-0000-0000-000000000022', '00000000-0000-0000-0000-000000000011', 100)
        ) AS item(id,purchase_id,amount)
        JOIN purchases purchase ON purchase.id = item.purchase_id::uuid;
        INSERT INTO purchase_item_member_allocations(household_id, purchase_id, item_id, member_id, weight, amount_yen)
        SELECT household_id, purchase_id, id, '00000000-0000-0000-0000-000000000003', 1, amount_yen
        FROM purchase_items;
        INSERT INTO source_documents(id,household_id,sha256,object_key,mime_type,source_kind,created_by)
        VALUES ('00000000-0000-0000-0000-000000000030','00000000-0000-0000-0000-000000000001',
                repeat('a',64), 'fixture', 'text/plain', 'receipt','00000000-0000-0000-0000-000000000002');
        INSERT INTO evidence_links(id,household_id,source_document_id,entity_kind,entity_id,item_id,created_by)
        VALUES ('00000000-0000-0000-0000-000000000031','00000000-0000-0000-0000-000000000001',
                '00000000-0000-0000-0000-000000000030','purchase','00000000-0000-0000-0000-000000000011',
                '00000000-0000-0000-0000-000000000021','00000000-0000-0000-0000-000000000002');
        INSERT INTO idempotency_records(household_id,operation,key,request_fingerprint,resource_kind,resource_id)
        VALUES ('00000000-0000-0000-0000-000000000001','mcp.create_purchase_draft','source-key',
                decode(repeat('a',64),'hex'),'purchase','00000000-0000-0000-0000-000000000011');
        UPDATE purchases SET revision = 2 WHERE id = '00000000-0000-0000-0000-000000000011';
        INSERT INTO mcp_purchase_correction_proposals(id,household_id,purchase_id,proposed_by,base_revision,
                   idempotency_key,reason,previous,proposed,approval)
        SELECT fixture.id::uuid, p.household_id, p.id, p.created_by, fixture.base_revision,
               fixture.id, 'Fixture', '{}', fixture.proposed::jsonb, fixture.approval::jsonb
        FROM (VALUES
            ('00000000-0000-0000-0000-000000000040', '00000000-0000-0000-0000-000000000011', 2, '{}', NULL),
            ('00000000-0000-0000-0000-000000000041', '00000000-0000-0000-0000-000000000011', 1, '{}', NULL),
            ('00000000-0000-0000-0000-000000000042', '00000000-0000-0000-0000-000000000010', 1, '{}', NULL),
            ('00000000-0000-0000-0000-000000000043', '00000000-0000-0000-0000-000000000010', 1, '{"webPatch":{}}', NULL),
            ('00000000-0000-0000-0000-000000000044', '00000000-0000-0000-0000-000000000010', 1, '{}', '{}')
        ) AS fixture(id, purchase_id, base_revision, proposed, approval)
        JOIN purchases p ON p.id = fixture.purchase_id::uuid;
    "#).await.unwrap();
    let now = Utc.with_ymd_and_hms(2026, 6, 2, 0, 0, 0).unwrap();
    let before = live_outstanding(&mut conn, household, now).await.unwrap();
    let history = sql_query(READ_PROPOSAL_HISTORY)
        .get_result::<ProposalHistory>(&mut *conn)
        .await
        .unwrap()
        .history;
    drop(conn);

    let reviewer = Actor {
        household_id: household,
        member_id: actor,
    };
    let proposals = list(&pool, reviewer, 10, None).await.unwrap();
    assert_eq!(proposals.proposals.len(), 3);

    let command = MergeCommand {
        household_id: household,
        actor_id: actor,
        destination: PurchaseVersion {
            purchase_id: destination,
            revision: 1,
        },
        sources: vec![PurchaseVersion {
            purchase_id: source,
            revision: 2,
        }],
        occurred_at: Some(Utc.with_ymd_and_hms(2026, 5, 2, 2, 0, 0).unwrap()),
    };
    let mut invalid = command.clone();
    invalid.actor_id = u(0x99);
    assert_eq!(preview(&pool, invalid).await, Err(MergeError::NotFound));

    let plan = preview(&pool, command.clone()).await.unwrap();
    assert_eq!(plan.total_yen, 1000);
    assert_eq!(plan.member_amounts, BTreeMap::from([(member, 1000)]));
    assert_eq!(plan.item_count, 3);
    assert_eq!(plan.evidence_count, 1);
    assert_eq!(plan.affected_proposal_ids, [u(0x40), u(0x41), u(0x42)]);

    let mut altered = plan.clone();
    altered.total_yen = 0;
    assert_eq!(
        apply(&pool, command.clone(), altered, "altered".into()).await,
        Err(MergeError::Changed)
    );
    let result = apply(&pool, command.clone(), plan.clone(), "merge".into())
        .await
        .unwrap();
    assert_eq!(result.destination_id, destination);
    assert_eq!(result.revision, 2);
    assert_eq!(
        apply(&pool, command.clone(), plan.clone(), "merge".into())
            .await
            .unwrap(),
        result
    );
    assert_eq!(
        apply(&pool, command, plan, "another-key".into()).await,
        Err(MergeError::Changed)
    );
    assert_eq!(
        merged_into(&pool, household, member, source).await.unwrap(),
        Some(destination)
    );
    assert_eq!(
        find_mcp_purchase_registration(&pool, household, actor, "source-key")
            .await
            .unwrap(),
        Some(source)
    );

    let mut conn = pool.get().await.unwrap();
    let count = purchases::table
        .filter(purchases::review_status.eq("confirmed"))
        .count()
        .get_result::<i64>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let rows = purchase_items::table
        .order_by(purchase_items::id)
        .select((purchase_items::id, purchase_items::purchase_id))
        .load::<(Uuid, Uuid)>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(
        rows,
        [
            (u(0x20), destination),
            (u(0x21), destination),
            (u(0x22), destination)
        ]
    );
    assert_eq!(
        evidence_links::table
            .find(evidence)
            .select(evidence_links::entity_id)
            .first::<Uuid>(&mut *conn)
            .await
            .unwrap(),
        destination
    );
    #[derive(QueryableByName)]
    struct Counted {
        #[diesel(sql_type = SqlUuid)]
        purchase_id: Uuid,
    }
    let counted = sql_query("SELECT purchase_id FROM category_spending_facts")
        .load::<Counted>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(
        counted
            .into_iter()
            .map(|row| row.purchase_id)
            .collect::<Vec<_>>(),
        [destination; 3]
    );
    assert_eq!(
        live_outstanding(&mut conn, household, now).await.unwrap(),
        before
    );
    assert_eq!(
        sql_query(READ_PROPOSAL_HISTORY)
            .get_result::<ProposalHistory>(&mut *conn)
            .await
            .unwrap()
            .history,
        history
    );
    sql_query(
        "INSERT INTO mcp_purchase_correction_proposals(id, household_id, purchase_id, proposed_by,
            base_revision, idempotency_key, reason, previous, proposed)
         SELECT $2, household_id, id, created_by, revision, 'after-merge', 'New correction', '{}', '{}'
         FROM purchases WHERE id = $1",
    )
    .bind::<SqlUuid, _>(destination)
    .bind::<SqlUuid, _>(u(0x45))
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    let remaining = list(&pool, reviewer, 10, None).await.unwrap();
    let remaining = serde_json::to_value(remaining.proposals).unwrap();
    assert_eq!(remaining.as_array().unwrap().len(), 1);
    assert_eq!(remaining[0]["id"], json!(u(0x45)));
    assert_eq!(remaining[0]["status"], "pending");
    postgres.terminate().await.unwrap();
}
