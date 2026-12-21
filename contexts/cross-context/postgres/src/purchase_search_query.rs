use bookkeeping_domain::{purchase_payer::PurchasePayer, review::ReviewStatus};
use chrono::{DateTime, Utc};
use diesel::pg::Pg;
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, NullableExpressionMethods,
    OptionalExtension, PgTextExpressionMethods, QueryDsl,
    dsl::{exists, max, sql},
    result::Error as DieselError,
    sql_types::{BigInt, Bool, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::{PgPool, schema::public};

use bookkeeping_application::purchase_search_query::{
    PurchaseItemAllocationProjection, PurchaseItemProjection, PurchasePaymentProjection,
    PurchasePendingReason, PurchaseProjection, PurchaseSearchCursor as ApplicationCursor,
    PurchaseSearchFilter as ApplicationFilter, PurchaseSearchPage as ApplicationPage,
    PurchaseSearchQuery as ApplicationQuery, PurchaseSearchQueryError as ApplicationError,
    PurchaseSearchRow as ApplicationRow, PurchaseSourceKind, PurchaseSpendingScope,
};

use crate::purchase_command_result::{PurchaseCommandResult, PurchaseCommandResultError};

// 品目取消の差額も調整履歴に保存されるため、実効額は取消前の品目と調整差額を一度ずつ合算する。
const EFFECTIVE_PURCHASE_AMOUNT_YEN: &str = r"(SELECT COALESCE(sum(amount_yen), 0)
    FROM (
        SELECT i.amount_yen
        FROM purchase_items i
        WHERE i.household_id = purchases.household_id AND i.purchase_id = purchases.id
        UNION ALL
        SELECT a.amount_delta_yen
        FROM recorded_purchase_adjustments a
        WHERE a.household_id = purchases.household_id AND a.purchase_id = purchases.id
          AND purchases.review_status = 'confirmed'
    ) recorded_amounts)";
#[derive(Clone, Debug)]
pub struct PurchaseSearchFilter {
    pub household_id: Uuid,
    pub own_confirmed_manual: bool,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub origin: Option<String>,
    pub status: Option<String>,
    pub review_status: Option<ReviewStatus>,
    pub spending_scope: Option<PurchaseSpendingScope>,
    pub has_evidence: Option<bool>,
    pub search: Option<String>,
    pub reporting_merchant: Option<String>,
    pub category_id: Option<Uuid>,
    pub uncategorized: bool,
    pub tag_id: Option<Uuid>,
    pub payment_account_id: Option<Uuid>,
    pub pool_id: Option<Uuid>,
    pub payer: Option<PurchasePayer>,
    pub allocation_member_id: Option<Uuid>,
    pub source_kind: Option<PurchaseSourceKind>,
    pub pending_reason: Option<PurchasePendingReason>,
    pub minimum_amount: Option<i64>,
    pub maximum_amount: Option<i64>,
    pub amount_target: PurchaseAmountTarget,
    pub highest_amount_first: bool,
}

pub use bookkeeping_application::purchase_search_query::PurchaseAmountTarget;

#[derive(Clone, Debug)]
pub struct PurchaseSearchCursor {
    pub id: Uuid,
    pub occurred_at: Option<DateTime<Utc>>,
    pub total_yen: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct PurchaseSearchRow {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub matching_item_ids: Option<HashSet<Uuid>>,
}

#[derive(Clone, Debug)]
pub struct PurchaseSearchPage {
    pub rows: Vec<PurchaseSearchRow>,
    pub total_count: i64,
    pub total_item_count: Option<i64>,
    pub sync_cursor: i64,
    pub has_extra: bool,
    pub backward: bool,
}

#[derive(Debug)]
pub enum PurchaseSearchQueryError {
    Projection(PurchaseCommandResultError),
    Database(DieselError),
    HouseholdNotFound,
    InvalidPagination,
    InvalidCursor,
    CursorNotFound,
    PurchaseNotFound,
    InvalidFilter,
}

pub struct PostgresPurchaseSearchQuery {
    pool: PgPool,
}

impl PostgresPurchaseSearchQuery {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl ApplicationQuery for PostgresPurchaseSearchQuery {
    fn query<'a>(
        &'a self,
        actor_id: Uuid,
        filter: ApplicationFilter,
        after: Option<ApplicationCursor>,
        before: Option<ApplicationCursor>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<ApplicationPage, ApplicationError>> + Send + 'a,
        >,
    > {
        Box::pin(async move {
            let filter = PurchaseSearchFilter {
                household_id: filter.household_id,
                own_confirmed_manual: filter.own_confirmed_manual,
                from: filter.from,
                to: filter.to,
                origin: filter.origin,
                status: filter.status,
                review_status: filter.review_status,
                spending_scope: filter.spending_scope,
                has_evidence: filter.has_evidence,
                search: filter.search,
                reporting_merchant: filter.reporting_merchant,
                category_id: filter.category_id,
                uncategorized: filter.uncategorized,
                tag_id: filter.tag_id,
                payment_account_id: filter.payment_account_id,
                pool_id: filter.pool_id,
                payer: filter.payer,
                allocation_member_id: filter.allocation_member_id,
                source_kind: filter.source_kind,
                pending_reason: filter.pending_reason,
                minimum_amount: filter.minimum_amount,
                maximum_amount: filter.maximum_amount,
                highest_amount_first: filter.highest_amount_first,
                amount_target: filter.amount_target,
            };
            let cursor = |cursor: ApplicationCursor| PurchaseSearchCursor {
                id: cursor.id,
                occurred_at: cursor.occurred_at,
                total_yen: cursor.total_yen,
            };
            let mut conn = self
                .pool
                .get()
                .await
                .map_err(|error| ApplicationError::Infrastructure(error.to_string()))?;
            conn.build_transaction()
                .repeatable_read()
                .read_only()
                .run(async move |conn| {
                    let household_id = filter.household_id;
                    let page = purchases(
                        conn,
                        actor_id,
                        filter,
                        after.map(cursor),
                        before.map(cursor),
                        first,
                        last,
                    )
                    .await?;
                    hydrate_page(conn, household_id, page).await
                })
                .await
                .map_err(application_error)
        })
    }

    fn purchase<'a>(
        &'a self,
        actor_id: Uuid,
        household_id: Uuid,
        purchase_id: Uuid,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<PurchaseProjection, ApplicationError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let active =
                crate::household_access::is_active_member(&self.pool, household_id, actor_id)
                    .await
                    .map_err(|error| ApplicationError::Infrastructure(format!("{error:?}")))?;
            if !active {
                return Err(ApplicationError::HouseholdNotFound);
            }
            crate::purchase_command_result::load_purchase_command_result(
                &self.pool,
                household_id,
                purchase_id,
            )
            .await
            .map(to_projection)
            .map_err(|error| match error {
                PurchaseCommandResultError::PurchaseNotFound => ApplicationError::PurchaseNotFound,
                error => ApplicationError::Infrastructure(format!("{error:?}")),
            })
        })
    }

    fn purchases_by_ids<'a>(
        &'a self,
        actor_id: Uuid,
        household_ids: &'a [Uuid],
        purchase_ids: &'a [Uuid],
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Vec<PurchaseProjection>, ApplicationError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            if household_ids.is_empty() || purchase_ids.is_empty() {
                return Ok(Vec::new());
            }
            let mut conn = self
                .pool
                .get()
                .await
                .map_err(|error| ApplicationError::Infrastructure(error.to_string()))?;
            // 個別取得は購入ごとにメンバーシップを確認する。一括取得でも同じ境界を保つため、
            // 要求された世帯のうち現在アクティブなメンバーであるものだけを読み取り対象にする。
            let accessible_household_ids = public::household_members::table
                .filter(public::household_members::household_id.eq_any(household_ids))
                .filter(public::household_members::member_id.eq(actor_id))
                .filter(public::household_members::left_at.is_null())
                .select(public::household_members::household_id)
                .load::<Uuid>(&mut conn)
                .await
                .map_err(|error| ApplicationError::Infrastructure(error.to_string()))?;
            if accessible_household_ids.is_empty() {
                return Ok(Vec::new());
            }
            conn.build_transaction()
                .repeatable_read()
                .read_only()
                .run(async move |conn| {
                    crate::purchase_command_result::load_purchase_command_results_on(
                        conn,
                        &accessible_household_ids,
                        purchase_ids,
                    )
                    .await
                })
                .await
                .map(|results| results.into_iter().map(to_projection).collect())
                .map_err(|error| ApplicationError::Infrastructure(format!("{error:?}")))
        })
    }
}

async fn hydrate_page(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    page: PurchaseSearchPage,
) -> Result<ApplicationPage, PurchaseSearchQueryError> {
    let ids = page.rows.iter().map(|row| row.id).collect::<Vec<_>>();
    let mut projections = crate::purchase_command_result::load_purchase_command_results_on(
        conn,
        &[household_id],
        &ids,
    )
    .await
    .map_err(PurchaseSearchQueryError::Projection)?
    .into_iter()
    .map(|result| (result.id, to_projection(result)))
    .collect::<HashMap<_, _>>();
    let mut rows = Vec::with_capacity(page.rows.len());
    for row in page.rows {
        rows.push(ApplicationRow {
            id: row.id,
            occurred_at: row.occurred_at,
            matching_item_ids: row.matching_item_ids,
            purchase: projections
                .remove(&row.id)
                .ok_or(PurchaseSearchQueryError::PurchaseNotFound)?,
        });
    }
    Ok(ApplicationPage {
        rows,
        total_count: page.total_count,
        total_item_count: page.total_item_count,
        sync_cursor: page.sync_cursor,
        has_extra: page.has_extra,
        backward: page.backward,
    })
}

fn to_projection(result: PurchaseCommandResult) -> PurchaseProjection {
    PurchaseProjection {
        payer: result.payer,
        recorded_adjustments: result.recorded_adjustments,
        effective_settlement: result.effective_settlement,
        id: result.id,
        household_id: result.household_id,
        occurred_at: result.occurred_at,
        date_precision: result.date_precision,
        merchant: result.merchant,
        origin: result.origin,
        status: result.status,
        review_status: result.review_status,
        revision: result.revision,
        created_at: result.created_at,
        updated_at: result.updated_at,
        has_evidence: result.has_evidence,
        source_kinds: result.source_kinds,
        total_yen: result.total_yen,
        correction_amount_yen: result.correction_amount_yen,
        correction_count: result.correction_count,
        remaining_refundable_amount_yen: result.remaining_refundable_amount_yen,
        items: result
            .items
            .into_iter()
            .map(|item| PurchaseItemProjection {
                member_allocations: item.member_allocations,
                id: item.id,
                name: item.name,
                amount_yen: item.amount_yen,
                category_id: item.category_id,
                product_variant_id: item.product_variant_id,
                revision: item.revision,
                quantity_numerator: item.quantity_numerator,
                quantity_denominator: item.quantity_denominator,
                quantity_unit: item.quantity_unit,
                printed_unit_price_yen: item.printed_unit_price_yen,
                printed_unit_price_quantity_numerator: item.printed_unit_price_quantity_numerator,
                printed_unit_price_quantity_denominator: item
                    .printed_unit_price_quantity_denominator,
                printed_unit_price_unit: item.printed_unit_price_unit,
                allocations: item
                    .allocations
                    .into_iter()
                    .map(|allocation| PurchaseItemAllocationProjection {
                        pool_id: allocation.pool_id,
                        pool_name: allocation.pool_name,
                        weight: allocation.weight,
                        amount_yen: allocation.amount_yen,
                    })
                    .collect(),
                tags: item.tags,
                remaining_refundable_amount_yen: item.remaining_refundable_amount_yen,
            })
            .collect(),
        payments: result
            .payments
            .into_iter()
            .map(|payment| PurchasePaymentProjection {
                account_id: payment.account_id,
                account_name: payment.account_name,
                account_kind: payment.account_kind,
                account_card_last4: payment.account_card_last4,
                account_pool_id: payment.account_pool_id,
                amount_yen: payment.amount_yen,
            })
            .collect(),
    }
}

fn application_error(error: PurchaseSearchQueryError) -> ApplicationError {
    match error {
        PurchaseSearchQueryError::HouseholdNotFound => ApplicationError::HouseholdNotFound,
        PurchaseSearchQueryError::InvalidPagination => ApplicationError::InvalidPagination,
        PurchaseSearchQueryError::InvalidCursor => ApplicationError::InvalidCursor,
        PurchaseSearchQueryError::CursorNotFound => ApplicationError::CursorNotFound,
        PurchaseSearchQueryError::PurchaseNotFound => ApplicationError::PurchaseNotFound,
        PurchaseSearchQueryError::InvalidFilter => ApplicationError::InvalidFilter,
        PurchaseSearchQueryError::Projection(error) => {
            ApplicationError::Infrastructure(format!("{error:?}"))
        }
        PurchaseSearchQueryError::Database(error) => {
            ApplicationError::Infrastructure(error.to_string())
        }
    }
}

impl From<DieselError> for PurchaseSearchQueryError {
    fn from(error: DieselError) -> Self {
        Self::Database(error)
    }
}

async fn purchases(
    conn: &mut diesel_async::AsyncPgConnection,
    actor_id: Uuid,
    filter: PurchaseSearchFilter,
    after: Option<PurchaseSearchCursor>,
    before: Option<PurchaseSearchCursor>,
    first: Option<i32>,
    last: Option<i32>,
) -> Result<PurchaseSearchPage, PurchaseSearchQueryError> {
    let (page_size, backward) = page_size(first, last)?;
    if filter.highest_amount_first && filter.review_status != Some(ReviewStatus::Pending) {
        return Err(PurchaseSearchQueryError::InvalidFilter);
    }
    if filter.category_id.is_some() && filter.uncategorized {
        return Err(PurchaseSearchQueryError::InvalidFilter);
    }
    if filter
        .minimum_amount
        .zip(filter.maximum_amount)
        .is_some_and(|(min, max)| min > max)
    {
        return Err(PurchaseSearchQueryError::InvalidFilter);
    }
    require_member(conn, actor_id, filter.household_id).await?;

    use public::{
        evidence_links, household_events, purchase_item_member_allocations, purchase_item_tags,
        purchase_items, purchase_payers, purchase_payments, purchases, source_confirmations,
        source_documents,
    };

    let mut query = purchases::table
        .filter(purchases::household_id.eq(filter.household_id))
        .into_boxed::<Pg>();
    if filter.own_confirmed_manual {
        query = query
            .filter(purchases::created_by.eq(actor_id))
            .filter(purchases::origin.eq("MANUAL"))
            .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
            .filter(purchases::status.eq_any(["POSTED", "CLOSED"]));
    }
    if let Some(origin) = &filter.origin {
        query = query.filter(purchases::origin.eq(origin));
    }
    if let Some(status) = &filter.status {
        query = query.filter(purchases::status.eq(status));
    }
    query = match filter.review_status {
        Some(status) => query.filter(purchases::review_status.eq(status.as_str())),
        None => query
            .filter(purchases::review_status.ne(ReviewStatus::Rejected.as_str()))
            .filter(purchases::review_status.ne(ReviewStatus::Deleted.as_str())),
    };
    // 店舗別集計は訂正が発生した月に計上するため、集計から開いた一覧も同じ明細の日付で絞る。
    let by_merchant_spending =
        filter.reporting_merchant.is_some() && filter.spending_scope.is_some();
    if !by_merchant_spending {
        if let Some(from) = filter.from {
            query = query.filter(purchases::occurred_at.ge(from));
        }
        if let Some(to) = filter.to {
            query = query.filter(purchases::occurred_at.lt(to));
        }
    }
    if let Some(merchant) = &filter.reporting_merchant {
        query = query.filter(
            sql::<Text>("merchant_reporting_name(purchases.household_id, purchases.merchant)")
                .eq(merchant),
        );
    }
    if let Some(include_evidence) = filter.has_evidence {
        let evidence_exists = exists(
            evidence_links::table.filter(evidence_links::purchase_id.eq(purchases::id.nullable())),
        )
        .or(exists(source_confirmations::table.filter(
            source_confirmations::purchase_id.eq(purchases::id.nullable()),
        )));
        query = if include_evidence {
            query.filter(evidence_exists)
        } else {
            query.filter(diesel::dsl::not(evidence_exists))
        };
    }
    if let Some(account_id) = filter.payment_account_id {
        query = query.filter(exists(
            purchase_payments::table
                .filter(purchase_payments::purchase_id.eq(purchases::id))
                .filter(purchase_payments::account_id.eq(account_id)),
        ));
    }

    let known_payer = || {
        exists(
            purchase_payers::table
                .filter(purchase_payers::household_id.eq(purchases::household_id))
                .filter(purchase_payers::purchase_id.eq(purchases::id))
                .filter(purchase_payers::kind.ne("UNKNOWN")),
        )
    };
    match filter.payer {
        Some(PurchasePayer::Unknown) => {
            query = query.filter(diesel::dsl::not(known_payer()));
        }
        Some(payer) => {
            let (kind, member_id) = match payer {
                PurchasePayer::Member(id) => ("MEMBER", Some(id)),
                PurchasePayer::Shared => ("SHARED", None),
                PurchasePayer::Unknown => unreachable!(),
            };
            let payer = purchase_payers::table
                .filter(purchase_payers::household_id.eq(purchases::household_id))
                .filter(purchase_payers::purchase_id.eq(purchases::id))
                .filter(purchase_payers::kind.eq(kind));
            query = if let Some(member_id) = member_id {
                query.filter(exists(
                    payer.filter(purchase_payers::member_id.eq(Some(member_id))),
                ))
            } else {
                query.filter(exists(payer))
            };
        }
        None => {}
    }
    if let Some(kind) = filter.source_kind {
        let kind = kind.as_str();
        query = query.filter(
            exists(
                evidence_links::table
                    .inner_join(
                        source_documents::table
                            .on(source_documents::id.eq(evidence_links::source_document_id)),
                    )
                    .filter(evidence_links::household_id.eq(purchases::household_id))
                    .filter(evidence_links::purchase_id.eq(purchases::id.nullable()))
                    .filter(source_documents::source_kind.eq(kind)),
            )
            .or(exists(
                source_confirmations::table
                    .inner_join(
                        source_documents::table
                            .on(source_documents::id.eq(source_confirmations::source_document_id)),
                    )
                    .filter(source_confirmations::household_id.eq(purchases::household_id))
                    .filter(source_confirmations::purchase_id.eq(purchases::id.nullable()))
                    .filter(source_documents::source_kind.eq(kind)),
            )),
        );
    }
    if let Some(reason) = filter.pending_reason {
        query = query.filter(purchases::review_status.eq(ReviewStatus::Pending.as_str()));
        let incomplete_allocation = exists(
            purchase_items::table
                .filter(purchase_items::purchase_id.eq(purchases::id))
                .filter(purchase_items::amount_yen.ne(0))
                .filter(diesel::dsl::not(exists(
                    purchase_item_member_allocations::table
                        .filter(purchase_item_member_allocations::item_id.eq(purchase_items::id))
                        .filter(
                            purchase_item_member_allocations::purchase_id
                                .eq(purchase_items::purchase_id),
                        ),
                ))),
        );
        query = match reason {
            PurchasePendingReason::UnknownPayer => query.filter(diesel::dsl::not(known_payer())),
            PurchasePendingReason::MissingAllocation => query.filter(incomplete_allocation),
            PurchasePendingReason::NeedsReview => query
                .filter(known_payer())
                .filter(diesel::dsl::not(incomplete_allocation)),
        };
    }
    let search = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(escape_like_pattern)
        .map(|value| format!("%{value}%"));
    let item_target = filter.amount_target == PurchaseAmountTarget::Item;
    let other_item_constraints = item_target
        || filter.tag_id.is_some()
        || filter.pool_id.is_some()
        || filter.allocation_member_id.is_some();
    if let Some(scope) = filter.spending_scope {
        query = query.filter(
            sql::<Bool>(
                "EXISTS (SELECT 1 FROM category_spending_facts fact
             WHERE fact.household_id = purchases.household_id AND fact.purchase_id = purchases.id
             AND (",
            )
            .bind::<Bool, _>(scope == PurchaseSpendingScope::IncludingPending)
            .sql(" OR NOT fact.pending) AND (NOT ")
            .bind::<Bool, _>(filter.category_id.is_some() || filter.uncategorized)
            .sql(" OR fact.category_id IS NOT DISTINCT FROM ")
            .bind::<Nullable<SqlUuid>, _>(filter.category_id)
            .sql(") AND (NOT ")
            .bind::<Bool, _>(by_merchant_spending)
            .sql(" OR (fact.occurred_at >= COALESCE(")
            .bind::<Nullable<Timestamptz>, _>(filter.from)
            .sql(", '-infinity'::timestamptz) AND fact.occurred_at < COALESCE(")
            .bind::<Nullable<Timestamptz>, _>(filter.to)
            .sql(", 'infinity'::timestamptz))))"),
        );
    }
    // 集計から開いた帳簿では、品目がなく訂正額だけが分類に含まれる会計も表示する。
    let has_item_constraints = other_item_constraints
        || (filter.spending_scope.is_none()
            && (filter.category_id.is_some() || filter.uncategorized));
    let matching_items = || {
        let mut items = purchase_items::table
            .inner_join(purchases::table.on(purchases::id.eq(purchase_items::purchase_id)))
            .filter(purchases::household_id.eq(filter.household_id))
            .filter(purchase_items::household_id.eq(filter.household_id))
            .filter(sql::<Bool>(
                "EXISTS (SELECT 1 FROM active_purchase_items a WHERE a.id = purchase_items.id)",
            ))
            .into_boxed::<Pg>();
        if item_target {
            if let Some(minimum) = filter.minimum_amount {
                items = items.filter(purchase_items::amount_yen.ge(minimum));
            }
            if let Some(maximum) = filter.maximum_amount {
                items = items.filter(purchase_items::amount_yen.le(maximum));
            }
        }
        if let Some(category_id) = filter.category_id {
            items = items.filter(purchase_items::category_id.eq(Some(category_id)));
        } else if filter.uncategorized {
            items = items.filter(purchase_items::category_id.is_null());
        }
        if let Some(tag_id) = filter.tag_id {
            items = items.filter(exists(
                purchase_item_tags::table
                    .filter(purchase_item_tags::item_id.eq(purchase_items::id))
                    .filter(purchase_item_tags::tag_id.eq(tag_id)),
            ));
        }
        if let Some(pool_id) = filter.pool_id {
            items = items.filter(exists(
                public::purchase_allocations::table
                    .filter(public::purchase_allocations::item_id.eq(purchase_items::id))
                    .filter(public::purchase_allocations::purchase_id.eq(purchases::id))
                    .filter(public::purchase_allocations::pool_id.eq(pool_id)),
            ));
        }
        if let Some(member_id) = filter.allocation_member_id {
            items = items.filter(exists(
                purchase_item_member_allocations::table
                    .filter(
                        purchase_item_member_allocations::household_id.eq(purchases::household_id),
                    )
                    .filter(purchase_item_member_allocations::purchase_id.eq(purchases::id))
                    .filter(purchase_item_member_allocations::item_id.eq(purchase_items::id))
                    .filter(purchase_item_member_allocations::member_id.eq(member_id))
                    .filter(purchase_item_member_allocations::amount_yen.ne(0)),
            ));
        }
        if item_target && let Some(pattern) = search.as_ref() {
            items = items.filter(
                sql::<Bool>("merchant_matches_search(purchases.household_id, purchases.merchant, ")
                    .bind::<Text, _>(pattern.clone())
                    .sql(")")
                    .or(purchase_items::name.ilike(pattern.clone())),
            );
        }
        items
    };
    if has_item_constraints {
        let purchase_ids = matching_items()
            .select(purchase_items::purchase_id)
            .distinct()
            .load::<Uuid>(conn)
            .await?;
        query = query.filter(purchases::id.eq_any(purchase_ids));
    }
    if let Some(pattern) = search.clone()
        && !item_target
    {
        query = query.filter(
            sql::<Bool>("merchant_matches_search(purchases.household_id, purchases.merchant, ")
                .bind::<Text, _>(pattern.clone())
                .sql(")")
                .or(exists(
                    purchase_items::table
                        .filter(purchase_items::purchase_id.eq(purchases::id))
                        .filter(purchase_items::name.ilike(pattern.clone()))
                        .filter(sql::<Bool>("EXISTS (SELECT 1 FROM active_purchase_items a WHERE a.id = purchase_items.id)")),
                )),
        );
    }
    if let Some(total) = match filter.amount_target {
        PurchaseAmountTarget::Purchase => Some(
            "(SELECT sum(i.amount_yen) FROM active_purchase_items i WHERE i.purchase_id = purchases.id)",
        ),
        PurchaseAmountTarget::Item => None,
        PurchaseAmountTarget::EffectivePurchase => Some(EFFECTIVE_PURCHASE_AMOUNT_YEN),
    } && (filter.minimum_amount.is_some() || filter.maximum_amount.is_some())
    {
        query = query.filter(sql::<Nullable<BigInt>>(total).between(
            filter.minimum_amount.unwrap_or(i64::MIN),
            filter.maximum_amount.unwrap_or(i64::MAX),
        ));
    }

    let matching_purchase_ids = query.select(purchases::id).load::<Uuid>(conn).await?;
    let total_count =
        i64::try_from(matching_purchase_ids.len()).expect("PostgreSQL row count fits in i64");
    let total_item_count = if item_target {
        Some(
            matching_items()
                .filter(purchase_items::purchase_id.eq_any(&matching_purchase_ids))
                .count()
                .get_result::<i64>(conn)
                .await?,
        )
    } else {
        None
    };
    let mut query = purchases::table
        .filter(purchases::household_id.eq(filter.household_id))
        .filter(purchases::id.eq_any(matching_purchase_ids))
        .into_boxed::<Pg>();
    let sync_cursor = household_events::table
        .filter(household_events::household_id.eq(filter.household_id))
        .select(max(household_events::stream_cursor))
        .first::<Option<i64>>(conn)
        .await?
        .unwrap_or_default();
    // 確認画面は未確認会計の合計金額で並べるため、ページ境界にも同じ品目合計を使う。
    const TOTAL: &str = "(SELECT COALESCE(SUM(i.amount_yen), 0)::bigint FROM purchase_items i WHERE i.purchase_id = purchases.id)";
    if let Some(after) = after {
        let total = after.total_yen;
        let (occurred_at, id) = resolve_cursor(conn, filter.household_id, after).await?;
        let older = purchases::occurred_at
            .lt(occurred_at)
            .or(purchases::occurred_at
                .eq(occurred_at)
                .and(purchases::id.lt(id)));
        query = match (filter.highest_amount_first, total) {
            (true, Some(total)) => query.filter(
                sql::<BigInt>(TOTAL)
                    .lt(total)
                    .or(sql::<BigInt>(TOTAL).eq(total).and(older)),
            ),
            (false, None) => query.filter(older),
            _ => return Err(PurchaseSearchQueryError::InvalidCursor),
        };
    }
    if let Some(before) = before {
        let total = before.total_yen;
        let (occurred_at, id) = resolve_cursor(conn, filter.household_id, before).await?;
        let newer = purchases::occurred_at
            .gt(occurred_at)
            .or(purchases::occurred_at
                .eq(occurred_at)
                .and(purchases::id.gt(id)));
        query = match (filter.highest_amount_first, total) {
            (true, Some(total)) => query.filter(
                sql::<BigInt>(TOTAL)
                    .gt(total)
                    .or(sql::<BigInt>(TOTAL).eq(total).and(newer)),
            ),
            (false, None) => query.filter(newer),
            _ => return Err(PurchaseSearchQueryError::InvalidCursor),
        };
    }
    if filter.highest_amount_first {
        query = if backward {
            query.order_by(sql::<BigInt>(TOTAL).asc())
        } else {
            query.order_by(sql::<BigInt>(TOTAL).desc())
        };
    }
    let limit = i64::try_from(page_size + 1).expect("page size is bounded");
    let mut rows = if backward {
        query
            .then_order_by(purchases::occurred_at.asc())
            .then_order_by(purchases::id.asc())
            .limit(limit)
            .select((purchases::id, purchases::occurred_at))
            .load::<(Uuid, DateTime<Utc>)>(conn)
            .await?
    } else {
        query
            .then_order_by(purchases::occurred_at.desc())
            .then_order_by(purchases::id.desc())
            .limit(limit)
            .select((purchases::id, purchases::occurred_at))
            .load::<(Uuid, DateTime<Utc>)>(conn)
            .await?
    };
    let has_extra = rows.len() > page_size;
    if has_extra {
        rows.truncate(page_size);
    }
    if backward {
        rows.reverse();
    }
    let mut page_items: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    if item_target && !rows.is_empty() {
        let purchase_ids = rows.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        for (purchase_id, item_id) in matching_items()
            .filter(purchase_items::purchase_id.eq_any(purchase_ids))
            .select((purchase_items::purchase_id, purchase_items::id))
            .load::<(Uuid, Uuid)>(conn)
            .await?
        {
            page_items.entry(purchase_id).or_default().insert(item_id);
        }
    }
    Ok(PurchaseSearchPage {
        rows: rows
            .into_iter()
            .map(|(id, occurred_at)| PurchaseSearchRow {
                id,
                occurred_at,
                matching_item_ids: item_target.then(|| page_items.remove(&id).unwrap_or_default()),
            })
            .collect(),
        total_count,
        total_item_count,
        sync_cursor,
        has_extra,
        backward,
    })
}

async fn resolve_cursor(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    cursor: PurchaseSearchCursor,
) -> Result<(DateTime<Utc>, Uuid), PurchaseSearchQueryError> {
    if let Some(occurred_at) = cursor.occurred_at {
        return Ok((occurred_at, cursor.id));
    }
    use public::purchases::dsl as purchases;
    let occurred_at = purchases::purchases
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::id.eq(cursor.id))
        .select(purchases::occurred_at)
        .first::<DateTime<Utc>>(conn)
        .await
        .optional()?
        .ok_or(PurchaseSearchQueryError::CursorNotFound)?;
    Ok((occurred_at, cursor.id))
}

async fn require_member(
    conn: &mut diesel_async::AsyncPgConnection,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<(), PurchaseSearchQueryError> {
    use public::household_members;
    let active = diesel::select(exists(
        household_members::table
            .filter(household_members::household_id.eq(household_id))
            .filter(household_members::member_id.eq(actor_id))
            .filter(household_members::left_at.is_null()),
    ))
    .get_result::<bool>(conn)
    .await?;
    if active {
        Ok(())
    } else {
        Err(PurchaseSearchQueryError::HouseholdNotFound)
    }
}

fn page_size(
    first: Option<i32>,
    last: Option<i32>,
) -> Result<(usize, bool), PurchaseSearchQueryError> {
    if first.is_some() && last.is_some() {
        return Err(PurchaseSearchQueryError::InvalidPagination);
    }
    let backward = last.is_some();
    let value = last.or(first).unwrap_or(50);
    if !(1..=100).contains(&value) {
        return Err(PurchaseSearchQueryError::InvalidPagination);
    }
    Ok((
        usize::try_from(value).expect("page size is positive"),
        backward,
    ))
}

fn escape_like_pattern(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
