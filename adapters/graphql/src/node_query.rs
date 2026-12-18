use async_graphql::{Context, Error, ID, Result};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDate;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use crate::ledger_entry;

pub async fn graphql_node(ctx: &Context<'_>, global_id: ID) -> Result<Option<ledger_entry::Node>> {
    graphql_node_with_households(ctx, global_id, None, None, None, None).await
}

async fn graphql_node_with_households(
    ctx: &Context<'_>,
    global_id: ID,
    known_households: Option<&[Uuid]>,
    preloaded_household_nodes: Option<&HashMap<(String, Uuid), ledger_entry::Node>>,
    preloaded_settlements: Option<&HashMap<(Uuid, String), ledger_entry::Node>>,
    preloaded_observations: Option<&HashMap<(Uuid, String), ledger_entry::Node>>,
) -> Result<Option<ledger_entry::Node>> {
    let decoded = decode_relay_id(&global_id)?;
    graphql_node_from_decoded(
        ctx,
        &decoded,
        known_households,
        preloaded_household_nodes,
        preloaded_settlements,
        preloaded_observations,
    )
    .await
}

async fn graphql_node_from_decoded(
    ctx: &Context<'_>,
    decoded: &DecodedRelayId,
    known_households: Option<&[Uuid]>,
    preloaded_household_nodes: Option<&HashMap<(String, Uuid), ledger_entry::Node>>,
    preloaded_settlements: Option<&HashMap<(Uuid, String), ledger_entry::Node>>,
    preloaded_observations: Option<&HashMap<(Uuid, String), ledger_entry::Node>>,
) -> Result<Option<ledger_entry::Node>> {
    match decoded.type_name.as_str() {
        "UnmatchedObservation" => {
            let (document_id, source_reference) = decode_unmatched_payload(&decoded.payload)?;
            if let Some(observations) = preloaded_observations {
                return Ok(observations.get(&(document_id, source_reference)).cloned());
            }
            let household_ids = match known_households {
                Some(household_ids) => household_ids.to_vec(),
                None => {
                    let actor = crate::actor(ctx)?;
                    active_household_ids(ctx, actor.0).await?
                }
            };
            for household_id in household_ids {
                if let Some(node) =
                    crate::unmatched_observations_query::resolve_unmatched_observation(
                        ctx,
                        household_id,
                        document_id,
                        &source_reference,
                    )
                    .await?
                {
                    return Ok(Some(ledger_entry::Node::Observation(node)));
                }
            }
            Ok(None)
        }
        "Settlement" => {
            if let Some(settlements) = preloaded_settlements {
                let key = decode_settlement_payload(&decoded.payload)?;
                return Ok(settlements.get(&key).cloned());
            }
            resolve_settlement_node(ctx, &decoded.payload).await
        }
        type_name => {
            if !is_known_node_type(type_name) {
                return Err(Error::new(format!("unknown node type {type_name:?}")));
            }
            let id = decode_uuid_payload(type_name, &decoded.payload)?;
            if type_name == "Household"
                && let Some(node) = preloaded_household_nodes
                    .and_then(|nodes| nodes.get(&(type_name.to_owned(), id)))
            {
                return Ok(Some(node.clone()));
            }
            if type_name == "Household" {
                return crate::household_query::graphql_household(
                    ctx,
                    encode_global_node_id("Household", id),
                )
                .await
                .map(|value| value.map(ledger_entry::Node::Household));
            }
            if !is_supported_node_type(type_name) {
                return Ok(None);
            }
            if let Some(nodes) = preloaded_household_nodes
                && is_batched_node_type(type_name)
            {
                return Ok(nodes.get(&(type_name.to_owned(), id)).cloned());
            }
            let household_ids = match known_households {
                Some(household_ids) => household_ids.to_vec(),
                None => {
                    let actor = crate::actor(ctx)?;
                    active_household_ids(ctx, actor.0).await?
                }
            };
            for household_id in household_ids {
                match resolve_graphql_node(ctx, household_id, type_name, id).await {
                    Ok(node) => return Ok(Some(node)),
                    Err(error) if error.message == "not found" => continue,
                    Err(error) if error.message.starts_with("unsupported node type") => {
                        return Ok(None);
                    }
                    Err(error) => return Err(error),
                }
            }
            Ok(None)
        }
    }
}

async fn active_household_ids(ctx: &Context<'_>, actor_id: Uuid) -> Result<Vec<Uuid>> {
    ctx.data::<Arc<dyn household_application::household_query::HouseholdQuery>>()?
        .list_household_ids(actor_id)
        .await
        .map_err(crate::internal_error)
}

struct DecodedRelayId {
    type_name: String,
    payload: Vec<u8>,
}

fn decode_relay_id(global_id: &ID) -> Result<DecodedRelayId> {
    let bytes = URL_SAFE_NO_PAD
        .decode(global_id.as_str())
        .map_err(|_| Error::new("invalid node ID"))?;
    let separator = bytes
        .iter()
        .position(|byte| *byte == b':')
        .ok_or_else(|| Error::new("invalid node ID"))?;
    let (type_name, payload) = bytes.split_at(separator);
    let payload = &payload[1..];
    let type_name = std::str::from_utf8(type_name)
        .map_err(|_| Error::new("invalid node ID"))?
        .to_owned();
    Ok(DecodedRelayId {
        type_name,
        payload: payload.to_vec(),
    })
}

fn decode_uuid_payload(type_name: &str, payload: &[u8]) -> Result<Uuid> {
    if payload.len() != 16 {
        return Err(Error::new(format!("invalid {type_name} node ID payload")));
    }
    let id = Uuid::from_slice(payload)
        .map_err(|_| Error::new(format!("invalid {type_name} node ID")))?;
    if id.is_nil() {
        return Err(Error::new(format!("invalid {type_name} node ID")));
    }
    Ok(id)
}

fn decode_unmatched_payload(payload: &[u8]) -> Result<(Uuid, String)> {
    // UUIDのバイト列には0x00が含まれ得るため、区切りを探索せずUUIDの固定長で分割する。
    // 16バイトのバイナリ形式と、旧形式の36バイト文字列表現の両方を受け付ける。
    let (document_bytes, rest) = if payload.len() >= 17 && payload[16] == 0 {
        (&payload[..16], &payload[17..])
    } else if payload.len() >= 37 && payload[36] == 0 {
        (&payload[..36], &payload[37..])
    } else {
        return Err(Error::new("invalid UnmatchedObservation node ID payload"));
    };
    let document_id = match document_bytes.len() {
        16 => Uuid::from_slice(document_bytes),
        36 => Uuid::parse_str(
            std::str::from_utf8(document_bytes)
                .map_err(|_| Error::new("invalid UnmatchedObservation node ID payload"))?,
        ),
        _ => return Err(Error::new("invalid UnmatchedObservation node ID payload")),
    }
    .map_err(|_| Error::new("invalid UnmatchedObservation node ID payload"))?;
    if document_id.is_nil() {
        return Err(Error::new("invalid UnmatchedObservation node ID payload"));
    }
    let reference = if rest.len() >= 8
        && u64::from_be_bytes(rest[..8].try_into().expect("length slice has eight bytes"))
            == (rest.len() - 8) as u64
    {
        &rest[8..]
    } else if rest.len() >= 4
        && u32::from_be_bytes(rest[..4].try_into().expect("length slice has four bytes"))
            == (rest.len() - 4) as u32
    {
        &rest[4..]
    } else {
        return Err(Error::new("invalid UnmatchedObservation node ID payload"));
    };
    let source_reference = std::str::from_utf8(reference)
        .map_err(|_| Error::new("invalid UnmatchedObservation node ID payload"))?
        .to_owned();
    Ok((document_id, source_reference))
}

fn is_known_node_type(type_name: &str) -> bool {
    matches!(
        type_name,
        "Account"
            | "AccountIncome"
            | "AccountMovement"
            | "AccountOpeningBalance"
            | "AllocationRule"
            | "Budget"
            | "Category"
            | "FundingSchedule"
            | "Household"
            | "HouseholdInvitation"
            | "LoanBalance"
            | "Member"
            | "LedgerEntry"
            | "Pool"
            | "ProductAlias"
            | "ProductConcept"
            | "ProductVariant"
            | "Purchase"
            | "PurchaseCorrection"
            | "PurchaseItem"
            | "RecurringExpense"
            | "Tag"
    )
}

fn is_supported_node_type(type_name: &str) -> bool {
    matches!(
        type_name,
        "AccountOpeningBalance"
            | "AccountMovement"
            | "AccountIncome"
            | "Account"
            | "Category"
            | "Member"
            | "Pool"
            | "FundingSchedule"
            | "Budget"
            | "LoanBalance"
            | "AllocationRule"
            | "HouseholdInvitation"
            | "ProductAlias"
            | "ProductConcept"
            | "ProductVariant"
            | "Purchase"
            | "PurchaseCorrection"
            | "PurchaseItem"
            | "RecurringExpense"
            | "Tag"
            | "LedgerEntry"
    )
}

async fn resolve_settlement_node(
    ctx: &Context<'_>,
    payload: &[u8],
) -> Result<Option<ledger_entry::Node>> {
    let (household_id, period) = decode_settlement_payload(payload)?;
    let month = NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d")
        .map_err(|_| Error::new("invalid Settlement period"))?;
    match crate::settlement_mutations::settlement(
        ctx,
        encode_global_node_id("Household", household_id),
        crate::policy_mutations::YearMonth::from_naive_date(month),
    )
    .await
    {
        Ok(crate::settlement_mutations::Settlement::OpenSettlement(value)) => {
            Ok(Some(ledger_entry::Node::OpenSettlement(value)))
        }
        Ok(crate::settlement_mutations::Settlement::ClosedSettlement(value)) => {
            Ok(Some(ledger_entry::Node::ClosedSettlement(value)))
        }
        Err(error)
            if error
                .message
                .starts_with("settlement query returned no result") =>
        {
            Ok(None)
        }
        Err(error) if error.message == "not found" => Ok(None),
        Err(error) => Err(error),
    }
}

fn decode_settlement_payload(payload: &[u8]) -> Result<(Uuid, String)> {
    let payload = std::str::from_utf8(payload)
        .map_err(|_| Error::new("invalid Settlement node ID payload"))?;
    let (household_id, period) = payload
        .split_once(':')
        .ok_or_else(|| Error::new("invalid Settlement node ID payload"))?;
    let household_id =
        Uuid::parse_str(household_id).map_err(|_| Error::new("invalid Settlement household ID"))?;
    if household_id.is_nil() {
        return Err(Error::new("invalid Settlement household ID"));
    }
    if period.len() != 7 || period.as_bytes().get(4) != Some(&b'-') {
        return Err(Error::new("invalid Settlement period"));
    }
    NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d")
        .map_err(|_| Error::new("invalid Settlement period"))?;
    Ok((household_id, period.to_owned()))
}

fn map_settlement_node(settlement: crate::settlement_mutations::Settlement) -> ledger_entry::Node {
    match settlement {
        crate::settlement_mutations::Settlement::OpenSettlement(value) => {
            ledger_entry::Node::OpenSettlement(value)
        }
        crate::settlement_mutations::Settlement::ClosedSettlement(value) => {
            ledger_entry::Node::ClosedSettlement(value)
        }
    }
}

pub async fn graphql_nodes(
    ctx: &Context<'_>,
    global_ids: Vec<ID>,
) -> Result<Vec<Option<ledger_entry::Node>>> {
    if global_ids.is_empty() {
        return Ok(Vec::new());
    }
    if global_ids.len() > 100 {
        return Err(Error::new("too many node ids (max 100)"));
    }
    // 検証・分類・解決で同じIDを何度もデコードしないよう、先頭で一度だけデコードする。
    let decoded_ids = global_ids
        .iter()
        .map(decode_relay_id)
        .collect::<Result<Vec<_>>>()?;
    for decoded in &decoded_ids {
        match decoded.type_name.as_str() {
            "Settlement" => {
                decode_settlement_payload(&decoded.payload)?;
            }
            "UnmatchedObservation" => {
                decode_unmatched_payload(&decoded.payload)?;
            }
            type_name => {
                if !is_known_node_type(type_name) {
                    return Err(Error::new(format!("unknown node type {type_name:?}")));
                }
                decode_uuid_payload(type_name, &decoded.payload)?;
            }
        }
    }
    let actor = crate::actor(ctx)?;
    let household_ids = active_household_ids(ctx, actor.0).await?;
    let mut household_node_ids = Vec::new();
    let mut settlement_keys = Vec::new();
    let mut observation_keys = Vec::new();
    for decoded in &decoded_ids {
        if decoded.type_name == "Settlement" {
            let key = decode_settlement_payload(&decoded.payload)?;
            if !household_ids.contains(&key.0) {
                continue;
            }
            if !settlement_keys.contains(&key) {
                settlement_keys.push(key);
            }
            continue;
        }
        if decoded.type_name == "UnmatchedObservation" {
            let key = decode_unmatched_payload(&decoded.payload)?;
            if !observation_keys.contains(&key) {
                observation_keys.push(key);
            }
            continue;
        }
        if matches!(
            decoded.type_name.as_str(),
            "Account"
                | "Category"
                | "Member"
                | "Pool"
                | "AccountOpeningBalance"
                | "AccountMovement"
                | "AccountIncome"
                | "FundingSchedule"
                | "Budget"
                | "LoanBalance"
                | "AllocationRule"
                | "HouseholdInvitation"
                | "ProductAlias"
                | "ProductConcept"
                | "ProductVariant"
                | "RecurringExpense"
                | "Tag"
                | "LedgerEntry"
                | "Purchase"
                | "PurchaseItem"
                | "PurchaseCorrection"
                | "Household"
        ) {
            let id = decode_uuid_payload(&decoded.type_name, &decoded.payload)?;
            household_node_ids.push((decoded.type_name.clone(), id));
        }
    }
    let household_types = household_node_ids
        .iter()
        .filter(|(type_name, _)| {
            matches!(
                type_name.as_str(),
                "Account" | "Category" | "Member" | "Pool"
            )
        })
        .collect::<Vec<_>>();
    let requested_household_ids = requested_ids(&household_node_ids, "Household");
    // 各バッチローダは同じ要求ID群から独立して読み込むため、直列に待たず並列に実行する。
    let household_nodes = async {
        let mut household_nodes = HashMap::new();
        if !household_types.is_empty() || !requested_household_ids.is_empty() {
            for household in crate::household_query::load_households_for_actor(
                ctx.data::<Arc<dyn household_application::household_query::HouseholdQuery>>()?
                    .as_ref(),
                actor.0,
            )
            .await?
            {
                for (type_name, id) in &household_types {
                    if let Some(node) =
                        crate::household_lifecycle::resolve_household_node_from_model(
                            &household, type_name, *id,
                        )
                    {
                        household_nodes
                            .entry(((*type_name).clone(), *id))
                            .or_insert(node);
                    }
                }
                let Ok(id) = decode_global_node_id(&household.id, "Household") else {
                    continue;
                };
                if requested_household_ids.contains(&id) {
                    household_nodes.insert(
                        ("Household".to_owned(), id),
                        ledger_entry::Node::Household(household),
                    );
                }
            }
        }
        Ok::<_, Error>(household_nodes)
    };
    let account_nodes = load_account_nodes(ctx, &household_ids, &household_node_ids);
    let financial_nodes = async {
        crate::node_financial_batch::load_node_financial_batch(
            ctx.data::<std::sync::Arc<
                dyn cross_context_application::node_financial_batch::NodeFinancialBatchQuery,
            >>()?
            .as_ref(),
            &household_ids,
            &requested_ids(&household_node_ids, "FundingSchedule"),
            &requested_ids(&household_node_ids, "Budget"),
            &requested_ids(&household_node_ids, "LoanBalance"),
        )
        .await
    };
    let catalog_nodes =
        crate::node_batch_catalog_planning::load(ctx, &household_ids, &household_node_ids);
    let ledger_nodes = async {
        crate::node_ledger_entry_batch::load(
            ctx,
            &household_ids,
            &requested_ids(&household_node_ids, "LedgerEntry"),
        )
        .await
        .map(|nodes| {
            nodes
                .into_iter()
                .map(|(id, node)| (("LedgerEntry".to_owned(), id), node))
                .collect::<HashMap<_, _>>()
        })
    };
    let purchase_nodes = crate::node_purchase_batch::load(ctx, &household_ids, &household_node_ids);
    let settlements = async {
        crate::settlement_mutations::load_settlements_for_nodes(
            ctx.data::<Arc<dyn cross_context_application::settlement_workflow::SettlementWorkflow>>()?
                .as_ref(),
            &settlement_keys,
        )
        .await
        .map(|settlements| {
            settlements
                .into_iter()
                .map(|(key, settlement)| (key, map_settlement_node(settlement)))
                .collect::<HashMap<_, _>>()
        })
    };
    let observations = crate::node_observation_batch::load(ctx, &household_ids, &observation_keys);
    let (
        mut household_nodes,
        account_nodes,
        financial_nodes,
        catalog_nodes,
        ledger_nodes,
        purchase_nodes,
        settlements,
        observations,
    ) = tokio::try_join!(
        household_nodes,
        account_nodes,
        financial_nodes,
        catalog_nodes,
        ledger_nodes,
        purchase_nodes,
        settlements,
        observations
    )?;
    household_nodes.extend(account_nodes);
    household_nodes.extend(financial_nodes);
    household_nodes.extend(catalog_nodes);
    household_nodes.extend(ledger_nodes);
    household_nodes.extend(purchase_nodes);
    let mut result = Vec::with_capacity(decoded_ids.len());
    for decoded in &decoded_ids {
        result.push(
            graphql_node_from_decoded(
                ctx,
                decoded,
                Some(&household_ids),
                Some(&household_nodes),
                Some(&settlements),
                Some(&observations),
            )
            .await?,
        );
    }
    Ok(result)
}

fn requested_ids(requested: &[(String, Uuid)], type_name: &str) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for (requested_type, id) in requested {
        if requested_type == type_name && !ids.contains(id) {
            ids.push(*id);
        }
    }
    ids
}

pub(crate) async fn load_account_nodes(
    ctx: &Context<'_>,
    household_ids: &[Uuid],
    requested: &[(String, Uuid)],
) -> Result<HashMap<(String, Uuid), ledger_entry::Node>> {
    let projection = ctx
        .data::<Arc<dyn bookkeeping_application::account_node_batch_query::AccountNodeBatchQuery>>(
        )?
        .load(
            household_ids,
            &requested_ids(requested, "AccountOpeningBalance"),
            &requested_ids(requested, "AccountMovement"),
            &requested_ids(requested, "AccountIncome"),
        )
        .await
        .map_err(crate::internal_error)?;
    let mut result = HashMap::new();
    for account in projection.opening_balances {
        let kind = account_kind(&account.account_kind)?;
        result.insert(
            ("AccountOpeningBalance".to_owned(), account.account_id),
            ledger_entry::Node::AccountOpeningBalance(
                crate::account_balance_analysis::AccountOpeningBalance {
                    id: encode_global_node_id("AccountOpeningBalance", account.account_id),
                    account: crate::account_mutations::AccountObject {
                        id: encode_global_node_id("Account", account.account_id),
                        name: account.account_name,
                        kind,
                        card_last4: account.card_last4,
                        pool_id: account.pool_id.map(|id| encode_global_node_id("Pool", id)),
                    },
                },
            ),
        );
    }
    for movement in projection.movements {
        let kind = match movement.kind.as_str() {
            "TRANSFER" => crate::account_mutations::AccountMovementKind::Transfer,
            "CARD_BILL_PAYMENT" => crate::account_mutations::AccountMovementKind::CardBillPayment,
            value => {
                return Err(crate::internal_error(format!(
                    "invalid account movement kind {value}"
                )));
            }
        };
        result.insert(
            ("AccountMovement".to_owned(), movement.id),
            ledger_entry::Node::AccountMovement(crate::account_mutations::AccountMovementObject {
                id: encode_global_node_id("AccountMovement", movement.id),
                household_id: encode_global_node_id("Household", movement.household_id),
                kind,
                occurred_at: movement.occurred_at.into(),
                from_account_id: encode_global_node_id("Account", movement.from_account_id),
                from_account: movement.from_account.into(),
                to_account_id: encode_global_node_id("Account", movement.to_account_id),
                to_account: movement.to_account.into(),
                amount_yen: crate::Long(movement.amount_yen),
                currency: "JPY".to_owned(),
                description: movement.description,
                created_at: movement.created_at.into(),
            }),
        );
    }
    for income in projection.incomes {
        result.insert(
            ("AccountIncome".to_owned(), income.id),
            ledger_entry::Node::AccountIncome(crate::account_mutations::AccountIncomeObject {
                id: encode_global_node_id("AccountIncome", income.id),
                household_id: encode_global_node_id("Household", income.household_id),
                account_id: encode_global_node_id("Account", income.account_id),
                amount_yen: crate::Long(income.amount_yen),
                currency: "JPY".to_owned(),
                occurred_at: income.occurred_at.into(),
                description: income.description,
                created_at: income.created_at.into(),
            }),
        );
    }
    Ok(result)
}

fn account_kind(value: &str) -> Result<crate::account_mutations::AccountKind> {
    match value {
        "BANK" => Ok(crate::account_mutations::AccountKind::Bank),
        "CASH" => Ok(crate::account_mutations::AccountKind::Cash),
        "CARD" => Ok(crate::account_mutations::AccountKind::Card),
        "OTHER" => Ok(crate::account_mutations::AccountKind::Other),
        _ => Err(crate::internal_error(format!(
            "invalid account kind {value}"
        ))),
    }
}

fn is_batched_node_type(type_name: &str) -> bool {
    matches!(
        type_name,
        "Account"
            | "Category"
            | "Member"
            | "Pool"
            | "AccountOpeningBalance"
            | "AccountMovement"
            | "AccountIncome"
            | "FundingSchedule"
            | "Budget"
            | "LoanBalance"
            | "AllocationRule"
            | "HouseholdInvitation"
            | "ProductAlias"
            | "ProductConcept"
            | "ProductVariant"
            | "RecurringExpense"
            | "Tag"
            | "LedgerEntry"
            | "Purchase"
            | "PurchaseItem"
            | "PurchaseCorrection"
            | "Household"
    )
}

pub(crate) async fn resolve_graphql_node(
    ctx: &Context<'_>,
    household_id: Uuid,
    type_name: &str,
    id: Uuid,
) -> Result<ledger_entry::Node> {
    let actor = crate::actor(ctx)?;
    let household_query =
        ctx.data::<Arc<dyn household_application::household_query::HouseholdQuery>>()?;
    let household = household_query
        .load_household(actor.0, household_id)
        .await
        .map_err(|error| match error {
            household_application::household_query::HouseholdQueryError::HouseholdNotFound => {
                Error::new("not found")
            }
            error => crate::internal_error(error),
        })?;

    match type_name {
        "FundingSchedule" | "Budget" | "LoanBalance" => {
            let funding_schedule_ids = (type_name == "FundingSchedule")
                .then_some(id)
                .into_iter()
                .collect::<Vec<_>>();
            let budget_ids = (type_name == "Budget")
                .then_some(id)
                .into_iter()
                .collect::<Vec<_>>();
            let loan_balance_ids = (type_name == "LoanBalance")
                .then_some(id)
                .into_iter()
                .collect::<Vec<_>>();
            crate::node_financial_batch::load_node_financial_batch(
                ctx.data::<std::sync::Arc<
                    dyn cross_context_application::node_financial_batch::NodeFinancialBatchQuery,
                >>()?
                .as_ref(),
                &[household_id],
                &funding_schedule_ids,
                &budget_ids,
                &loan_balance_ids,
            )
            .await?
            .remove(&(type_name.to_owned(), id))
            .ok_or_else(|| Error::new("not found"))
        }
        "AllocationRule"
        | "HouseholdInvitation"
        | "ProductAlias"
        | "ProductConcept"
        | "ProductVariant"
        | "RecurringExpense"
        | "Tag" => crate::node_batch_catalog_planning::load(
            ctx,
            &[household_id],
            &[(type_name.to_owned(), id)],
        )
        .await?
        .remove(&(type_name.to_owned(), id))
        .ok_or_else(|| Error::new("not found")),
        "Account" | "Category" | "Member" | "Pool" => {
            let household = crate::household_lifecycle::map_household(household)?;
            crate::household_lifecycle::resolve_household_node_from_model(&household, type_name, id)
                .ok_or_else(|| Error::new("not found"))
        }
        "AccountOpeningBalance" => {
            let account = load_account_nodes(ctx, &[household_id], &[(type_name.to_owned(), id)])
                .await?
                .remove(&(type_name.to_owned(), id))
                .ok_or_else(|| Error::new("not found"))?;
            Ok(account)
        }
        "Purchase" | "PurchaseItem" | "PurchaseCorrection" => {
            crate::node_purchase_batch::load(ctx, &[household_id], &[(type_name.to_owned(), id)])
                .await?
                .remove(&(type_name.to_owned(), id))
                .ok_or_else(|| Error::new("not found"))
        }
        "AccountMovement" => {
            load_account_nodes(ctx, &[household_id], &[(type_name.to_owned(), id)])
                .await?
                .remove(&(type_name.to_owned(), id))
                .ok_or_else(|| Error::new("not found"))
        }
        "AccountIncome" => load_account_nodes(ctx, &[household_id], &[(type_name.to_owned(), id)])
            .await?
            .remove(&(type_name.to_owned(), id))
            .ok_or_else(|| Error::new("not found")),
        "LedgerEntry" => crate::node_ledger_entry_batch::load(ctx, &[household_id], &[id])
            .await?
            .remove(&id)
            .ok_or_else(|| Error::new("not found")),
        _ => Err(Error::new(format!("unsupported node type {type_name}"))),
    }
}

pub(crate) fn decode_global_node_id(value: &ID, expected_type: &str) -> Result<Uuid> {
    let bytes = URL_SAFE_NO_PAD
        .decode(value.as_str())
        .map_err(|_| Error::new("invalid node ID"))?;
    let separator = bytes
        .iter()
        .position(|byte| *byte == b':')
        .ok_or_else(|| Error::new("invalid node ID"))?;
    let (type_name, raw_id) = bytes.split_at(separator);
    let raw_id = &raw_id[1..];
    if type_name != expected_type.as_bytes() || raw_id.len() != 16 {
        return Err(Error::new("invalid node ID"));
    }
    let id = Uuid::from_slice(raw_id).map_err(|_| Error::new("invalid node ID"))?;
    if id.is_nil() {
        return Err(Error::new("invalid node ID"));
    }
    Ok(id)
}

pub(crate) fn encode_global_node_id(type_name: &str, id: Uuid) -> ID {
    let mut payload = Vec::with_capacity(type_name.len() + 17);
    payload.extend_from_slice(type_name.as_bytes());
    payload.push(b':');
    payload.extend_from_slice(id.as_bytes());
    ID(URL_SAFE_NO_PAD.encode(payload))
}

#[cfg(test)]
mod tests {
    use super::decode_unmatched_payload;
    use crate::unmatched_observations_query::encode_node_id;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use uuid::Uuid;

    #[test]
    fn unmatched_node_ids_round_trip_when_the_uuid_contains_zero_bytes() {
        // 先頭付近に0x00を含むUUIDでも、区切り探索ではなく固定長で分割できることを確かめる。
        let document_id = Uuid::from_bytes([0, 1, 2, 0, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        let global_id = encode_node_id(document_id, "receipt/2026-01").unwrap();
        let bytes = URL_SAFE_NO_PAD.decode(global_id.as_str()).unwrap();
        let payload = &bytes["UnmatchedObservation:".len()..];

        let (decoded_id, reference) = decode_unmatched_payload(payload).unwrap();

        assert_eq!(decoded_id, document_id);
        assert_eq!(reference, "receipt/2026-01");
    }
}
