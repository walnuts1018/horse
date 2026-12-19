use async_graphql::{Context, Error, ID, Result};
use chrono::NaiveDate;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use crate::ledger_entry;
use crate::node_id::{self, NodeKind};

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
    let decoded = DecodedNodeId::decode(&global_id)?;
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

/// 1つのRelay IDを一度だけデコードした結果。
/// 種別ごとにpayloadの形式が異なるため、種別の判定とpayloadの解釈をここでまとめて行う。
enum DecodedNodeId {
    Settlement {
        household_id: Uuid,
        period: String,
    },
    UnmatchedObservation {
        document_id: Uuid,
        source_reference: String,
    },
    Uuid {
        kind: NodeKind,
        id: Uuid,
    },
}

impl DecodedNodeId {
    fn decode(global_id: &ID) -> Result<Self> {
        let (kind, payload) = node_id::split(global_id.as_str()).map_err(|error| match error {
            node_id::NodeIdError::UnknownKind => Error::new("unknown node type"),
            _ => Error::new("invalid node ID"),
        })?;
        match kind {
            NodeKind::Settlement => {
                let (household_id, period) = decode_settlement_payload(&payload)?;
                Ok(Self::Settlement {
                    household_id,
                    period,
                })
            }
            NodeKind::UnmatchedObservation => {
                let (document_id, source_reference) = decode_unmatched_payload(&payload)?;
                Ok(Self::UnmatchedObservation {
                    document_id,
                    source_reference,
                })
            }
            kind => Ok(Self::Uuid {
                kind,
                id: node_id::uuid_from_payload(&payload)
                    .map_err(|_| Error::new("invalid node ID"))?,
            }),
        }
    }
}

async fn graphql_node_from_decoded(
    ctx: &Context<'_>,
    decoded: &DecodedNodeId,
    known_households: Option<&[Uuid]>,
    preloaded_household_nodes: Option<&HashMap<(String, Uuid), ledger_entry::Node>>,
    preloaded_settlements: Option<&HashMap<(Uuid, String), ledger_entry::Node>>,
    preloaded_observations: Option<&HashMap<(Uuid, String), ledger_entry::Node>>,
) -> Result<Option<ledger_entry::Node>> {
    match decoded {
        DecodedNodeId::UnmatchedObservation {
            document_id,
            source_reference,
        } => {
            if let Some(observations) = preloaded_observations {
                return Ok(observations
                    .get(&(*document_id, source_reference.clone()))
                    .cloned());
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
                        *document_id,
                        source_reference,
                    )
                    .await?
                {
                    return Ok(Some(ledger_entry::Node::Observation(node)));
                }
            }
            Ok(None)
        }
        DecodedNodeId::Settlement {
            household_id,
            period,
        } => {
            if let Some(settlements) = preloaded_settlements {
                return Ok(settlements.get(&(*household_id, period.clone())).cloned());
            }
            resolve_settlement_node(ctx, *household_id, period).await
        }
        DecodedNodeId::Uuid { kind, id } => {
            if *kind == NodeKind::Household {
                if let Some(node) = preloaded_household_nodes
                    .and_then(|nodes| nodes.get(&(kind.as_str().to_owned(), *id)))
                {
                    return Ok(Some(node.clone()));
                }
                return crate::household_query::graphql_household(ctx, node_id::encode(*kind, *id))
                    .await
                    .map(|value| value.map(ledger_entry::Node::Household));
            }
            if let Some(nodes) = preloaded_household_nodes {
                return Ok(nodes.get(&(kind.as_str().to_owned(), *id)).cloned());
            }
            let household_ids = match known_households {
                Some(household_ids) => household_ids.to_vec(),
                None => {
                    let actor = crate::actor(ctx)?;
                    active_household_ids(ctx, actor.0).await?
                }
            };
            for household_id in household_ids {
                if let Some(node) = resolve_graphql_node(ctx, household_id, *kind, *id).await? {
                    return Ok(Some(node));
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

async fn resolve_settlement_node(
    ctx: &Context<'_>,
    household_id: Uuid,
    period: &str,
) -> Result<Option<ledger_entry::Node>> {
    let month = NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d")
        .map_err(|_| Error::new("invalid Settlement period"))?;
    let settlement = crate::settlement_mutations::settlement(
        ctx,
        node_id::encode(NodeKind::Household, household_id),
        crate::policy_mutations::YearMonth::from_naive_date(month),
    )
    .await?;
    Ok(settlement.map(map_settlement_node))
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
        .map(DecodedNodeId::decode)
        .collect::<Result<Vec<_>>>()?;
    let actor = crate::actor(ctx)?;
    let household_ids = active_household_ids(ctx, actor.0).await?;
    let mut household_node_ids = Vec::new();
    let mut settlement_keys = Vec::new();
    let mut observation_keys = Vec::new();
    for decoded in &decoded_ids {
        match decoded {
            DecodedNodeId::Settlement {
                household_id,
                period,
            } => {
                if !household_ids.contains(household_id) {
                    continue;
                }
                let key = (*household_id, period.clone());
                if !settlement_keys.contains(&key) {
                    settlement_keys.push(key);
                }
            }
            DecodedNodeId::UnmatchedObservation {
                document_id,
                source_reference,
            } => {
                let key = (*document_id, source_reference.clone());
                if !observation_keys.contains(&key) {
                    observation_keys.push(key);
                }
            }
            DecodedNodeId::Uuid { kind, id } => household_node_ids.push((*kind, *id)),
        }
    }
    let household_types = household_node_ids
        .iter()
        .filter(|(kind, _)| {
            matches!(
                kind,
                NodeKind::Account | NodeKind::Category | NodeKind::Member | NodeKind::Pool
            )
        })
        .collect::<Vec<_>>();
    let requested_household_ids = requested_ids(&household_node_ids, NodeKind::Household);
    let string_requested = household_node_ids
        .iter()
        .map(|(kind, id)| (kind.as_str().to_owned(), *id))
        .collect::<Vec<_>>();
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
                for (kind, id) in &household_types {
                    if let Some(node) =
                        crate::household_lifecycle::resolve_household_node_from_model(
                            &household,
                            kind.as_str(),
                            *id,
                        )
                    {
                        household_nodes
                            .entry((kind.as_str().to_owned(), *id))
                            .or_insert(node);
                    }
                }
                let Ok(id) = node_id::decode(&household.id, NodeKind::Household) else {
                    continue;
                };
                if requested_household_ids.contains(&id) {
                    household_nodes.insert(
                        (NodeKind::Household.as_str().to_owned(), id),
                        ledger_entry::Node::Household(household),
                    );
                }
            }
        }
        Ok::<_, Error>(household_nodes)
    };
    let account_nodes = load_account_nodes(ctx, &household_ids, &string_requested);
    let financial_nodes = async {
        crate::node_financial_batch::load_node_financial_batch(
            ctx.data::<std::sync::Arc<
                dyn cross_context_application::node_financial_batch::NodeFinancialBatchQuery,
            >>()?
            .as_ref(),
            &household_ids,
            &requested_ids(&household_node_ids, NodeKind::FundingSchedule),
            &requested_ids(&household_node_ids, NodeKind::Budget),
            &requested_ids(&household_node_ids, NodeKind::LoanBalance),
        )
        .await
    };
    let catalog_nodes =
        crate::node_batch_catalog_planning::load(ctx, &household_ids, &string_requested);
    let ledger_nodes = async {
        crate::node_ledger_entry_batch::load(
            ctx,
            &household_ids,
            &requested_ids(&household_node_ids, NodeKind::LedgerEntry),
        )
        .await
        .map(|nodes| {
            nodes
                .into_iter()
                .map(|(id, node)| ((NodeKind::LedgerEntry.as_str().to_owned(), id), node))
                .collect::<HashMap<_, _>>()
        })
    };
    let purchase_nodes = crate::node_purchase_batch::load(ctx, &household_ids, &string_requested);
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

fn requested_ids(requested: &[(NodeKind, Uuid)], kind: NodeKind) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for (requested_kind, id) in requested {
        if *requested_kind == kind && !ids.contains(id) {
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
            &requested_ids_str(requested, "AccountOpeningBalance"),
            &requested_ids_str(requested, "AccountMovement"),
            &requested_ids_str(requested, "AccountIncome"),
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

fn requested_ids_str(requested: &[(String, Uuid)], type_name: &str) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for (requested_type, id) in requested {
        if requested_type == type_name && !ids.contains(id) {
            ids.push(*id);
        }
    }
    ids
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

/// 世帯に所属していることを確認したうえで、指定ノードを1件読み込む。
/// ノードが存在しない場合は`Ok(None)`を返し、内部障害だけを`Err`にする。
async fn resolve_graphql_node(
    ctx: &Context<'_>,
    household_id: Uuid,
    kind: NodeKind,
    id: Uuid,
) -> Result<Option<ledger_entry::Node>> {
    let actor = crate::actor(ctx)?;
    let household_query =
        ctx.data::<Arc<dyn household_application::household_query::HouseholdQuery>>()?;
    let household = match household_query.load_household(actor.0, household_id).await {
        Ok(household) => household,
        Err(household_application::household_query::HouseholdQueryError::HouseholdNotFound) => {
            return Ok(None);
        }
        Err(error) => return Err(crate::internal_error(error)),
    };
    let key = (kind.as_str().to_owned(), id);
    let requested = std::slice::from_ref(&key);

    match kind {
        NodeKind::Household => Ok(Some(ledger_entry::Node::Household(
            crate::household_lifecycle::map_household(household)?,
        ))),
        NodeKind::FundingSchedule | NodeKind::Budget | NodeKind::LoanBalance => {
            let (funding_schedule_ids, budget_ids, loan_balance_ids) = match kind {
                NodeKind::FundingSchedule => (vec![id], Vec::new(), Vec::new()),
                NodeKind::Budget => (Vec::new(), vec![id], Vec::new()),
                _ => (Vec::new(), Vec::new(), vec![id]),
            };
            Ok(crate::node_financial_batch::load_node_financial_batch(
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
            .remove(&key))
        }
        NodeKind::AllocationRule
        | NodeKind::HouseholdInvitation
        | NodeKind::ProductAlias
        | NodeKind::ProductConcept
        | NodeKind::ProductVariant
        | NodeKind::RecurringExpense
        | NodeKind::Tag => {
            Ok(
                crate::node_batch_catalog_planning::load(ctx, &[household_id], requested)
                    .await?
                    .remove(&key),
            )
        }
        NodeKind::Account | NodeKind::Category | NodeKind::Member | NodeKind::Pool => {
            let household = crate::household_lifecycle::map_household(household)?;
            Ok(
                crate::household_lifecycle::resolve_household_node_from_model(
                    &household,
                    kind.as_str(),
                    id,
                ),
            )
        }
        NodeKind::AccountOpeningBalance | NodeKind::AccountMovement | NodeKind::AccountIncome => {
            Ok(load_account_nodes(ctx, &[household_id], requested)
                .await?
                .remove(&key))
        }
        NodeKind::Purchase | NodeKind::PurchaseItem | NodeKind::PurchaseCorrection => Ok(
            crate::node_purchase_batch::load(ctx, &[household_id], requested)
                .await?
                .remove(&key),
        ),
        NodeKind::LedgerEntry => {
            Ok(
                crate::node_ledger_entry_batch::load(ctx, &[household_id], &[id])
                    .await?
                    .remove(&id),
            )
        }
        // SettlementとUnmatchedObservationはUUIDではなく期間や参照を含むpayloadを持つため、
        // DecodedNodeIdの段階で別の経路に解決され、ここには到達しない。
        NodeKind::Settlement | NodeKind::UnmatchedObservation => Err(Error::new("invalid node ID")),
    }
}

pub(crate) fn decode_global_node_id(value: &ID, expected_type: &str) -> Result<Uuid> {
    node_id::decode_str(value.as_str(), expected_type).map_err(|_| Error::new("invalid node ID"))
}

pub(crate) fn encode_global_node_id(type_name: &str, id: Uuid) -> ID {
    node_id::encode_str(type_name, id)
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

    #[test]
    fn decoded_node_ids_reject_nil_and_classify_settlements() {
        use super::DecodedNodeId;
        use crate::node_id::{NodeKind, encode, encode_str};
        use async_graphql::ID;

        let purchase_id = Uuid::now_v7();
        assert!(matches!(
            DecodedNodeId::decode(&encode(NodeKind::Purchase, purchase_id)).unwrap(),
            DecodedNodeId::Uuid {
                kind: NodeKind::Purchase,
                id
            } if id == purchase_id
        ));
        assert!(DecodedNodeId::decode(&encode(NodeKind::Purchase, Uuid::nil())).is_err());
        assert!(DecodedNodeId::decode(&ID(encode_str("Unknown", purchase_id).into())).is_err());

        let settlement_id = ID(URL_SAFE_NO_PAD.encode(format!("Settlement:{purchase_id}:2026-01")));
        match DecodedNodeId::decode(&settlement_id).unwrap() {
            DecodedNodeId::Settlement {
                household_id,
                period,
            } => {
                assert_eq!(household_id, purchase_id);
                assert_eq!(period, "2026-01");
            }
            _ => panic!("Settlement:のIDはSettlementとして分類される必要がある"),
        }
    }
}
