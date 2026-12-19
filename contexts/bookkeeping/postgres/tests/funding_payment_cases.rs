use bookkeeping_application::funding_record::{RecordFundingCommand, RecordFundingWorkflowCommand};
use bookkeeping_application::settlement_query::GetSettlementQuery;
use bookkeeping_domain::{AccountingPeriod, YearMonth};
use bookkeeping_postgres::{
    close_period, funding_record,
    policy_data::PolicyData,
    schema::public,
    settlement_preview::{
        FundingRuleRow, FundingScheduleRow, FundingShareRow, HouseholdFundingScheduleRow,
        PolicySettlementData,
    },
    settlement_query,
};
use chrono::{NaiveDate, TimeZone, Utc};
use diesel::{ExpressionMethods, JoinOnDsl, QueryDsl, insert_into};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::{AsyncPgConnection, connect};
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

struct FundingPolicy {
    member_id: Uuid,
    schedule_id: Uuid,
    pool_id: Uuid,
}

#[async_trait::async_trait]
impl PolicyData for FundingPolicy {
    async fn pool_funding_owner(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
        _: Uuid,
        _: i32,
    ) -> Result<Option<Uuid>, diesel::result::Error> {
        Ok(None)
    }

    async fn active_funding_schedule(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
        _: Uuid,
        _: Uuid,
    ) -> Result<Option<Uuid>, diesel::result::Error> {
        Ok(Some(self.schedule_id))
    }
}

#[async_trait::async_trait]
impl PolicySettlementData for FundingPolicy {
    async fn household_members_for_settlement(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
    ) -> Result<Vec<(Uuid, String, Option<chrono::DateTime<Utc>>)>, diesel::result::Error> {
        Ok(vec![(self.member_id, "Member".to_owned(), None)])
    }

    async fn household_members_present_after(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
        _: chrono::DateTime<Utc>,
    ) -> Result<Vec<(Uuid, String)>, diesel::result::Error> {
        Ok(vec![(self.member_id, "Member".to_owned())])
    }

    async fn schedules_for_period(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
        start: NaiveDate,
        _: NaiveDate,
    ) -> Result<Vec<FundingScheduleRow>, diesel::result::Error> {
        let schedule_start = NaiveDate::from_ymd_opt(2026, 9, 1).unwrap();
        if start >= schedule_start {
            Ok(vec![(
                self.schedule_id,
                self.member_id,
                self.pool_id,
                10_000,
                "MONTHLY".to_owned(),
                schedule_start,
                None,
                true,
                Utc.with_ymd_and_hms(2026, 8, 1, 0, 0, 0).unwrap(),
            )])
        } else {
            Ok(Vec::new())
        }
    }

    async fn schedules_overlapping(
        &mut self,
        _: &mut AsyncPgConnection,
        households: &[Uuid],
        _: NaiveDate,
        _: NaiveDate,
    ) -> Result<Vec<HouseholdFundingScheduleRow>, diesel::result::Error> {
        let household = households[0];
        Ok(vec![
            (
                household,
                self.schedule_id,
                self.member_id,
                self.pool_id,
                10_000,
                "MONTHLY".to_owned(),
                NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
                None,
                true,
            ),
            (
                household,
                Uuid::nil(),
                self.member_id,
                self.pool_id,
                9_000,
                "MONTHLY".to_owned(),
                NaiveDate::from_ymd_opt(2026, 8, 1).unwrap(),
                Some(NaiveDate::from_ymd_opt(2026, 9, 30).unwrap()),
                false,
            ),
        ])
    }

    async fn earliest_schedule_start(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
    ) -> Result<Option<NaiveDate>, diesel::result::Error> {
        Ok(Some(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()))
    }

    async fn rules_and_shares(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
    ) -> Result<(Vec<FundingRuleRow>, Vec<FundingShareRow>), diesel::result::Error> {
        Ok((Vec::new(), Vec::new()))
    }

    async fn historical_rules(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
        _: &[Uuid],
        _: &[i32],
    ) -> Result<Vec<FundingRuleRow>, diesel::result::Error> {
        Ok(Vec::new())
    }

    async fn rule_owner(
        &mut self,
        _: &mut AsyncPgConnection,
        _: Uuid,
        _: Uuid,
        _: i32,
    ) -> Result<Option<Uuid>, diesel::result::Error> {
        Ok(None)
    }
}

#[tokio::test]
async fn live_settlement_counts_actual_funding_without_changing_saved_snapshots() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    let household_id = Uuid::now_v7();
    let member_id = Uuid::now_v7();
    let pool_id = Uuid::now_v7();
    let schedule_id = Uuid::now_v7();

    {
        let mut conn = pool.get().await.unwrap();
        use public::{household_members, households, members, pools};
        insert_into(households::table)
            .values((
                households::id.eq(household_id),
                households::name.eq("Funding payment cases"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(members::table)
            .values((
                members::id.eq(member_id),
                members::oidc_subject.eq("funding-payment-cases"),
                members::display_name.eq("Member"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(household_id),
                household_members::member_id.eq(member_id),
                household_members::role.eq("OWNER"),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(pools::table)
            .values((
                pools::id.eq(pool_id),
                pools::household_id.eq(household_id),
                pools::name.eq("Shared"),
                pools::kind.eq("SHARED"),
                pools::current_funding_version.eq(None::<i32>),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
        insert_into(public::funding_schedules::table)
            .values((
                public::funding_schedules::id.eq(schedule_id),
                public::funding_schedules::household_id.eq(household_id),
                public::funding_schedules::member_id.eq(member_id),
                public::funding_schedules::pool_id.eq(pool_id),
                public::funding_schedules::amount_yen.eq(10_000_i64),
                public::funding_schedules::cadence.eq("MONTHLY"),
                public::funding_schedules::starts_on
                    .eq(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()),
                public::funding_schedules::ends_on.eq(None::<NaiveDate>),
                public::funding_schedules::active.eq(true),
                public::funding_schedules::created_at
                    .eq(Utc.with_ymd_and_hms(2026, 8, 1, 0, 0, 0).unwrap()),
            ))
            .execute(&mut *conn)
            .await
            .unwrap();
    }

    let mut policy = FundingPolicy {
        member_id,
        schedule_id,
        pool_id,
    };
    let preview = settlement_query::get_many(
        &pool,
        &[GetSettlementQuery {
            household_id: household_id.to_string(),
            period: "2026-09".to_owned(),
        }],
        &mut policy,
    )
    .await
    .unwrap();
    let evidence = &preview[0].evidence;
    assert_eq!(preview[0].lines[0].scheduled_yen, 0);
    assert_eq!(preview[0].lines[0].amount_due_yen, 0);
    assert_eq!(preview[0].actuals.cumulative.shared_deposits_yen, 0);
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].source_id, schedule_id.to_string());
    assert_eq!(evidence[0].amount_yen, 10_000);

    let monthly_payments: [(u32, &[i64]); 3] = [(9, &[]), (10, &[4_000]), (11, &[2_000, 3_000])];
    let expected_paid = [0, 4_000, 5_000];

    for ((month, payments), paid_yen) in monthly_payments.into_iter().zip(expected_paid) {
        for (payment_index, amount_yen) in payments.iter().copied().enumerate() {
            let occurred_at = Utc
                .with_ymd_and_hms(2026, month, 10 + payment_index as u32, 12, 0, 0)
                .unwrap();
            let month_number = u8::try_from(month).unwrap();
            let command = RecordFundingWorkflowCommand {
                record: RecordFundingCommand {
                    actor_id: member_id.to_string(),
                    member_id: member_id.to_string(),
                    pool_id: pool_id.to_string(),
                    amount_yen,
                    accounting_period: AccountingPeriod::open(
                        YearMonth::new(2026, month_number).unwrap(),
                        1,
                    )
                    .unwrap()
                    .into_open()
                    .unwrap(),
                    source_account: None,
                    destination_account: None,
                },
                household_id: household_id.to_string(),
                occurred_at,
                idempotency_key: format!("funding-{month}-{payment_index}"),
                request_fingerprint: [u8::try_from(month + payment_index as u32).unwrap(); 32],
                source_account_id: None,
                destination_account_id: None,
            };
            funding_record::record_funding_workflow(
                &pool,
                command,
                FundingPolicy {
                    member_id,
                    schedule_id,
                    pool_id,
                },
            )
            .await
            .unwrap();
        }

        let period = format!("2026-{month:02}");
        close_period::close_period(
            &pool,
            &household_id.to_string(),
            &member_id.to_string(),
            &period,
            1,
            &mut policy,
        )
        .await
        .unwrap();

        let mut conn = pool.get().await.unwrap();
        let obligation = public::funding_obligations::table
            .filter(public::funding_obligations::household_id.eq(household_id))
            .filter(
                public::funding_obligations::period_start
                    .eq(NaiveDate::from_ymd_opt(2026, month, 1).unwrap()),
            )
            .select((
                public::funding_obligations::amount_yen,
                public::funding_obligations::paid_yen,
            ))
            .first::<(i64, i64)>(&mut *conn)
            .await
            .unwrap();
        assert_eq!(obligation, (10_000, paid_yen));
    }

    let mut conn = pool.get().await.unwrap();
    let saved = || {
        use public::{settlement_run_lines as lines, settlement_runs as runs};
        runs::table
            .inner_join(lines::table.on(lines::settlement_run_id.eq(runs::id)))
            .filter(runs::household_id.eq(household_id))
            .order(runs::period_start)
            .select((
                runs::status,
                lines::scheduled_yen,
                lines::paid_yen,
                lines::amount_due_yen,
            ))
    };
    let snapshots = saved()
        .load::<(String, i64, i64, i64)>(&mut conn)
        .await
        .unwrap();
    assert_eq!(snapshots.len(), 3);
    assert_eq!(
        snapshots
            .iter()
            .map(|(status, scheduled, paid, _)| (status.as_str(), *scheduled, *paid))
            .collect::<Vec<_>>(),
        vec![
            ("CLOSED", 10_000, 0),
            ("CLOSED", 10_000, 4_000),
            ("CLOSED", 10_000, 5_000)
        ],
    );

    conn.batch_execute(include_str!(
        "../../../../rust-migrations/20261219150000_keep_accounting_months_editable.sql"
    ))
    .await
    .unwrap();
    let as_of = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
    let live = settlement_query::live_outstanding(&mut conn, household_id, as_of)
        .await
        .unwrap();
    assert_eq!(live.shared_deposits_yen, 9_000);
    assert_eq!(live.shared_carry_yen, 9_000);
    assert_eq!(
        live.members[&member_id.to_string()].shared_deposits_yen,
        9_000
    );
    assert_eq!(live.members[&member_id.to_string()].net_yen, 9_000);
    assert_eq!(
        saved()
            .load::<(String, i64, i64, i64)>(&mut conn)
            .await
            .unwrap(),
        snapshots
    );
}
