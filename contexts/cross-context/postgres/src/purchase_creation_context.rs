use crate::schema::public;
use bookkeeping_domain::purchase_commands::CreatePurchaseDecision;
use bookkeeping_postgres::create_purchase::{
    CreatePurchasePersistenceError, PersistPurchaseSourceConfirmation,
    PersistPurchaseSourceEvidence, PurchaseCreationCrossContext,
};
use diesel::{ExpressionMethods, JoinOnDsl, OptionalExtension, QueryDsl, dsl::now};
use diesel_async::RunQueryDsl;
use policy_application::purchase_allocation::{
    AllocationRuleTargetQuery, PurchaseAllocationRulesRead,
};
use uuid::Uuid;

async fn validate_catalog_references(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    decision: &CreatePurchaseDecision,
) -> Result<(), CreatePurchasePersistenceError> {
    use public::accounts::dsl as accounts;
    use public::allocation_defaults::dsl as defaults;
    use public::categories::dsl as categories;
    use public::households::dsl as households;
    use public::pools::dsl as pools;
    use public::product_concepts::dsl as concepts;
    use public::product_variants::dsl as variants;

    let default_version =
        i64::try_from(decision.allocation_rule_version.value()).map_err(|_| {
            CreatePurchasePersistenceError::NumericOutOfRange("allocation_rule_version")
        })?;
    let current_default_version = households::households
        .filter(households::id.eq(household_id))
        .select(households::default_allocation_version)
        .first::<i64>(conn)
        .await
        .optional()?
        .ok_or(CreatePurchasePersistenceError::HouseholdNotFound)?;
    if current_default_version != default_version {
        return Err(CreatePurchasePersistenceError::AllocationRuleMismatch);
    }
    let configured_defaults = defaults::allocation_defaults
        .filter(defaults::household_id.eq(household_id))
        .filter(defaults::version.eq(default_version))
        .select(defaults::pool_id)
        .load::<Uuid>(conn)
        .await?;
    if configured_defaults.is_empty() {
        return Err(CreatePurchasePersistenceError::MissingDefaultAllocation);
    }

    for payment in &decision.payments {
        let account_id = parse_uuid(payment.account_id.as_str(), "account_id")?;
        let found = accounts::accounts
            .filter(accounts::household_id.eq(household_id))
            .filter(accounts::id.eq(account_id))
            .select(accounts::id)
            .first::<Uuid>(conn)
            .await
            .optional()?
            .is_some();
        if !found {
            return Err(CreatePurchasePersistenceError::ReferenceNotFound("account"));
        }
    }

    for item in &decision.items {
        if let Some(category_id) = item.category_id.map(|id| id.value()) {
            let found = categories::categories
                .filter(categories::household_id.eq(household_id))
                .filter(categories::id.eq(category_id))
                .select(categories::id)
                .first::<Uuid>(conn)
                .await
                .optional()?
                .is_some();
            if !found {
                return Err(CreatePurchasePersistenceError::ReferenceNotFound(
                    "category",
                ));
            }
        }
        let mut concept_id = None;
        if let Some(variant_id) = item.product_variant_id.map(|id| id.value()) {
            let found_concept_id = variants::product_variants
                .filter(variants::household_id.eq(household_id))
                .filter(variants::id.eq(variant_id))
                .filter(variants::archived.eq(false))
                .inner_join(concepts::product_concepts.on(concepts::id.eq(variants::concept_id)))
                .filter(concepts::household_id.eq(household_id))
                .filter(concepts::archived.eq(false))
                .select(variants::concept_id)
                .first::<Uuid>(conn)
                .await
                .optional()?
                .ok_or(CreatePurchasePersistenceError::ReferenceNotFound(
                    "product_variant",
                ))?;
            concept_id = Some(found_concept_id);
        }

        let first = item
            .allocations
            .as_slice()
            .first()
            .ok_or(CreatePurchasePersistenceError::InvalidDecision)?;
        if item.allocations.iter().any(|allocation| {
            allocation.rule_version != first.rule_version || allocation.rule_id != first.rule_id
        }) {
            return Err(CreatePurchasePersistenceError::AllocationRuleMismatch);
        }
        for allocation in &item.allocations {
            let pool_id = parse_uuid(allocation.pool_id.as_str(), "pool_id")?;
            let found = pools::pools
                .filter(pools::household_id.eq(household_id))
                .filter(pools::id.eq(pool_id))
                .select(pools::id)
                .first::<Uuid>(conn)
                .await
                .optional()?
                .is_some();
            if !found {
                return Err(CreatePurchasePersistenceError::ReferenceNotFound("pool"));
            }
        }
        if item.allocation_override {
            if first.rule_id.is_some()
                || first.rule_version.value() != decision.allocation_rule_version.value()
            {
                return Err(CreatePurchasePersistenceError::AllocationRuleMismatch);
            }
            continue;
        }

        let merchant_key = decision
            .merchant
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let category_id = item.category_id.map(|id| id.value().to_string());
        let variant_id = item.product_variant_id.map(|id| id.value().to_string());
        let target = AllocationRuleTargetQuery {
            product_variant_id: variant_id
                .as_deref()
                .map(|id| parse_uuid(id, "product_variant_id"))
                .transpose()?,
            product_concept_id: concept_id,
            category_id: category_id
                .as_deref()
                .map(|id| parse_uuid(id, "category_id"))
                .transpose()?,
            merchant_key: (!merchant_key.is_empty()).then_some(merchant_key.clone()),
        };
        let policy_rules = policy_postgres::purchase_allocation::PostgresPurchaseAllocationRulesRead
            .read(conn, household_id, &[target])
            .await
            .map_err(|error| match error {
                policy_application::purchase_allocation::PurchaseAllocationRulesFailure::Infrastructure(error) => {
                    CreatePurchasePersistenceError::Database(
                        diesel::result::Error::SerializationError(Box::new(
                            std::io::Error::other(error),
                        )),
                    )
                }
            })?;
        let candidates = policy_rules
            .iter()
            .map(|rule| {
                Ok(
                    bookkeeping_domain::purchase_commands::AllocationRuleCandidate {
                        rule_id: rule.id.to_string(),
                        revision: u64::try_from(rule.revision)
                            .map_err(|_| CreatePurchasePersistenceError::AllocationRuleMismatch)?,
                        product_variant_id: rule.product_variant_id.map(|id| id.to_string()),
                        product_concept_id: rule.product_concept_id.map(|id| id.to_string()),
                        category_id: rule.category_id.map(|id| id.to_string()),
                        merchant_key: rule.merchant_key.clone(),
                    },
                )
            })
            .collect::<Result<Vec<_>, CreatePurchasePersistenceError>>()?;
        let selected_rule = bookkeeping_domain::purchase_commands::select_allocation_rule(
            &candidates,
            variant_id.as_deref(),
            concept_id.map(|id| id.to_string()).as_deref(),
            category_id.as_deref(),
            &merchant_key,
        );
        let selected_rule_id = selected_rule
            .map(|candidate| candidate.rule_id.as_str())
            .map(|id| parse_uuid(id, "allocation_rule_id"))
            .transpose()?;
        if selected_rule_id != first.rule_id.map(|id| id.value()) {
            return Err(CreatePurchasePersistenceError::AllocationRuleMismatch);
        }
        if first.rule_id.is_none()
            && first.rule_version.value() != decision.allocation_rule_version.value()
        {
            return Err(CreatePurchasePersistenceError::AllocationRuleMismatch);
        }

        let expected = if let Some(rule_id) = first.rule_id.map(|id| id.value()) {
            let rule_revision = i64::try_from(first.rule_version.value())
                .map_err(|_| CreatePurchasePersistenceError::NumericOutOfRange("rule_version"))?;
            let revision_matches = candidates.iter().any(|candidate| {
                candidate.rule_id == rule_id.to_string()
                    && candidate.revision == first.rule_version.value()
            });
            if !revision_matches {
                return Err(CreatePurchasePersistenceError::AllocationRuleMismatch);
            }
            policy_rules
                .iter()
                .find(|rule| rule.id == rule_id)
                .filter(|rule| rule.revision == rule_revision)
                .ok_or(CreatePurchasePersistenceError::AllocationRuleMismatch)?
                .allocations
                .iter()
                .map(|allocation| (allocation.pool_id, allocation.weight))
                .collect::<Vec<_>>()
        } else {
            let version = i64::try_from(first.rule_version.value())
                .map_err(|_| CreatePurchasePersistenceError::NumericOutOfRange("rule_version"))?;
            defaults::allocation_defaults
                .filter(defaults::household_id.eq(household_id))
                .filter(defaults::version.eq(version))
                .select((defaults::pool_id, defaults::weight))
                .load::<(Uuid, i64)>(conn)
                .await?
        };
        let mut expected = expected;
        let mut actual = item
            .allocations
            .iter()
            .map(|allocation| {
                Ok((
                    parse_uuid(allocation.pool_id.as_str(), "pool_id")?,
                    allocation.weight.value(),
                ))
            })
            .collect::<Result<Vec<_>, CreatePurchasePersistenceError>>()?;
        expected.sort_unstable();
        actual.sort_unstable();
        if expected != actual {
            return Err(CreatePurchasePersistenceError::AllocationRuleMismatch);
        }
    }
    Ok(())
}

async fn resolve_source_confirmation(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    source_document_id: Option<&str>,
    source_reference: &str,
) -> Result<Option<Uuid>, CreatePurchasePersistenceError> {
    let Some(source_document_id) = source_document_id else {
        return Ok(None);
    };
    use public::source_confirmations::dsl as confirmations;
    use public::source_documents::dsl as documents;

    let source_document_id = parse_uuid(source_document_id, "source_document_id")?;
    let found = documents::source_documents
        .filter(documents::household_id.eq(household_id))
        .filter(documents::id.eq(source_document_id))
        .for_update()
        .select(documents::id)
        .first::<Uuid>(conn)
        .await
        .optional()?
        .is_some();
    if !found {
        return Err(CreatePurchasePersistenceError::ReferenceNotFound(
            "source_document",
        ));
    }
    if !source_reference.is_empty() {
        use evidence_postgres::observation_ingestion::{self as review, Error};
        use public::source_observations::dsl as observations;

        let current = observations::source_observations
            .filter(observations::household_id.eq(household_id))
            .filter(observations::source_document_id.eq(source_document_id))
            .filter(observations::source_reference.eq(source_reference))
            .order((observations::created_at.desc(), observations::id.desc()))
            .select(observations::id)
            .first::<Uuid>(conn)
            .await
            .optional()?;

        if let Some(id) = current {
            review::lock_observation_for_confirmation(conn, household_id, id)
                .await
                .map_err(|error| match error {
                    Error::Conflict => CreatePurchasePersistenceError::SourceExcluded,
                    Error::NotFound => {
                        CreatePurchasePersistenceError::ReferenceNotFound("observation")
                    }
                    Error::Database(error) => CreatePurchasePersistenceError::Database(error),
                    _ => CreatePurchasePersistenceError::Database(
                        diesel::result::Error::RollbackTransaction,
                    ),
                })?;
        }
    }
    let latest = confirmations::source_confirmations
        .filter(confirmations::household_id.eq(household_id))
        .filter(confirmations::source_document_id.eq(source_document_id))
        .filter(confirmations::source_reference.eq(source_reference))
        .order_by(confirmations::changed_at.desc())
        .select((
            confirmations::entity_kind,
            confirmations::entity_id,
            confirmations::status,
        ))
        .first::<(String, Uuid, String)>(conn)
        .await
        .optional()?;
    match latest {
        Some((kind, entity_id, status)) if status == "confirmed" && kind == "purchase" => {
            Ok(Some(entity_id))
        }
        Some((_, _, status)) if status == "confirmed" => {
            Err(CreatePurchasePersistenceError::SourceAlreadyConfirmedAsCorrection)
        }
        _ => Ok(None),
    }
}

async fn persist_source_evidence(
    conn: &mut diesel_async::AsyncPgConnection,
    input: PersistPurchaseSourceEvidence<'_>,
) -> Result<(), CreatePurchasePersistenceError> {
    let PersistPurchaseSourceEvidence {
        household_id,
        source_document_id,
        source_reference,
        purchase_id,
        actor_id,
        decision,
    } = input;
    use public::source_observations::dsl as observations;

    let mut observation = serde_json::json!({});
    let mut receipt_items = Vec::new();
    let mut region_transform = serde_json::Value::Null;
    let mut transform_page = 0_i64;
    let mut receipt_total = None;
    let mut confirmed_total = None;
    let mut observation_id = None;

    if source_reference.is_empty() {
        let latest = observations::source_observations
            .filter(observations::household_id.eq(household_id))
            .filter(observations::source_document_id.eq(source_document_id))
            .filter(observations::source_reference.eq(""))
            // 旧ワーカーの要約には品目や候補がないため、原本を手動で関連付ける処理では抽出結果として扱わない。
            .filter(diesel::dsl::sql::<diesel::sql_types::Bool>(
                "jsonb_typeof(raw_observation -> 'receipt') = 'object'",
            ))
            .order_by((observations::created_at.desc(), observations::id.desc()))
            .select((observations::id, observations::raw_observation))
            .first::<(Uuid, serde_json::Value)>(conn)
            .await
            .optional()?;
        if let Some((observation_id_value, result)) = latest {
            let receipt = result
                .get("receipt")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            receipt_items = receipt
                .get("items")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            let candidate_id = decision
                .receipt_candidate_id
                .as_ref()
                .map(|id| id.as_str())
                .unwrap_or("");
            let override_reason = decision
                .manual_amount_override_reason
                .as_deref()
                .unwrap_or_default()
                .trim();
            if receipt_items.is_empty() && (!candidate_id.is_empty() || !override_reason.is_empty())
            {
                return Err(CreatePurchasePersistenceError::ReceiptConfirmationInvalid);
            }
            let amounts = decision
                .items
                .iter()
                .map(|item| item.amount_yen.value())
                .collect::<Vec<_>>();
            if !candidate_id.is_empty() {
                let candidates = result
                    .get("candidates")
                    .and_then(serde_json::Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let candidate = candidates
                    .iter()
                    .find(|candidate| {
                        candidate.get("id").and_then(serde_json::Value::as_str)
                            == Some(candidate_id)
                    })
                    .ok_or(CreatePurchasePersistenceError::ReceiptConfirmationInvalid)?;
                let candidate_amounts = candidate
                    .get("amounts")
                    .and_then(serde_json::Value::as_array)
                    .ok_or(CreatePurchasePersistenceError::ReceiptConfirmationInvalid)?
                    .iter()
                    .map(|amount| {
                        amount
                            .as_i64()
                            .ok_or(CreatePurchasePersistenceError::ReceiptConfirmationInvalid)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if override_reason.is_empty() && candidate_amounts != amounts {
                    return Err(CreatePurchasePersistenceError::ReceiptConfirmationInvalid);
                }
            } else if receipt_items.len() == amounts.len() && override_reason.is_empty() {
                let extracted_amounts = receipt_items
                    .iter()
                    .map(|item| {
                        item.get("grossAmount")
                            .and_then(serde_json::Value::as_i64)
                            .ok_or(CreatePurchasePersistenceError::ReceiptConfirmationInvalid)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if extracted_amounts != amounts {
                    return Err(CreatePurchasePersistenceError::ReceiptConfirmationInvalid);
                }
            }
            let total = receipt
                .get("total")
                .and_then(serde_json::Value::as_i64)
                .ok_or(CreatePurchasePersistenceError::ReceiptConfirmationInvalid)?;
            let calculated_total = amounts.iter().try_fold(0_i64, |sum, amount| {
                if *amount < 0 || *amount > bookkeeping_domain::MAX_YEN.saturating_sub(sum) {
                    return Err(CreatePurchasePersistenceError::ReceiptConfirmationInvalid);
                }
                sum.checked_add(*amount)
                    .ok_or(CreatePurchasePersistenceError::ReceiptConfirmationInvalid)
            })?;
            if override_reason.is_empty() && total != calculated_total {
                return Err(CreatePurchasePersistenceError::ReceiptConfirmationInvalid);
            }
            confirmed_total = Some(calculated_total);
            observation_id = Some(observation_id_value.to_string());
            transform_page = result
                .get("transformPage")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            region_transform = result
                .get("transform")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            receipt_total = Some(total);
            let mut values = serde_json::json!({
                "jobId": observation_id_value.to_string(),
                "receipt": receipt,
                "transform": region_transform,
                "transformPage": transform_page,
                    "confirmedTotal": calculated_total,
                "confirmedItems": decision.items.iter().map(confirmed_item_json).collect::<Vec<_>>(),
            });
            if !candidate_id.is_empty() {
                values["receiptCandidateId"] = serde_json::Value::String(candidate_id.to_owned());
            }
            if !override_reason.is_empty() {
                values["manualAmountOverrideReason"] =
                    serde_json::Value::String(override_reason.to_owned());
            }
            observation = values;
        } else if decision.receipt_candidate_id.is_some()
            || decision
                .manual_amount_override_reason
                .as_deref()
                .is_some_and(|reason| !reason.trim().is_empty())
        {
            return Err(CreatePurchasePersistenceError::ReceiptConfirmationInvalid);
        }
    }

    let item_evidence_matches = source_reference.is_empty()
        && !receipt_items.is_empty()
        && receipt_items.len() == decision.items.len()
        && receipt_items
            .iter()
            .zip(&decision.items)
            .all(|(receipt_item, item)| {
                let extracted_name = receipt_item
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim();
                let printed_name = receipt_item
                    .get("printedName")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim();
                let name = item.name.trim();
                name == extracted_name || name == printed_name
            });

    if item_evidence_matches {
        for (index, (receipt_item, item)) in receipt_items.iter().zip(&decision.items).enumerate() {
            let mut value = serde_json::json!({
                "jobId": observation_id,
                "itemIndex": index,
                "item": receipt_item,
                "confirmedItem": confirmed_item_json(item),
                "transform": region_transform,
                "transformPage": transform_page,
                "confirmedTotal": confirmed_total,
            });
            if let Some(total) = receipt_total {
                value["receiptTotal"] = serde_json::json!(total);
            }
            if let Some(candidate_id) = decision.receipt_candidate_id.as_ref().map(|id| id.as_str())
            {
                value["receiptCandidateId"] = serde_json::Value::String(candidate_id.to_owned());
            }
            if let Some(reason) = decision
                .manual_amount_override_reason
                .as_deref()
                .filter(|reason| !reason.trim().is_empty())
            {
                value["manualAmountOverrideReason"] =
                    serde_json::Value::String(reason.trim().to_owned());
            }
            let item_id = parse_uuid(item.item_id.as_str(), "item_id")?;
            horse_postgres_common::insert_evidence_link(
                conn,
                evidence_application::EvidenceLink {
                    created_at: chrono::Utc::now(),
                    household_id,
                    source_document_id,
                    entity_kind: "purchase",
                    entity_id: purchase_id,
                    item_id: Some(item_id),
                    evidence_region: receipt_item.get("region").cloned(),
                    observation: value,
                    actor_id,
                    source_reference: source_reference.to_owned(),
                    ignore_duplicate: true,
                },
            )
            .await?;
        }
    } else {
        if let Some(candidate_id) = decision.receipt_candidate_id.as_ref().map(|id| id.as_str()) {
            observation["receiptCandidateId"] = serde_json::Value::String(candidate_id.to_owned());
        }
        if let Some(reason) = decision
            .manual_amount_override_reason
            .as_deref()
            .filter(|reason| !reason.trim().is_empty())
        {
            observation["manualAmountOverrideReason"] =
                serde_json::Value::String(reason.trim().to_owned());
        }
        horse_postgres_common::insert_evidence_link(
            conn,
            evidence_application::EvidenceLink {
                created_at: chrono::Utc::now(),
                household_id,
                source_document_id,
                entity_kind: "purchase",
                entity_id: purchase_id,
                item_id: None,
                evidence_region: None,
                observation,
                actor_id,
                source_reference: source_reference.to_owned(),
                ignore_duplicate: true,
            },
        )
        .await?;
    }
    Ok(())
}

fn confirmed_item_json(
    item: &bookkeeping_domain::purchase_commands::DecidedPurchaseItem,
) -> serde_json::Value {
    serde_json::json!({
        "purchaseItemId": item.item_id.as_str(),
        "name": item.name,
        "amountYen": item.amount_yen.value(),
        "categoryId": item.category_id.map(|id| id.value().to_string()),
        "productVariantId": item.product_variant_id.map(|id| id.value().to_string()),
        "allocations": item.allocations.iter().map(|allocation| serde_json::json!({
            "poolId": allocation.pool_id.as_str(),
            "weight": allocation.weight.value(),
        })).collect::<Vec<_>>(),
        "quantity": item.quantity.as_ref().map(|measure| serde_json::json!({
            "numerator": measure.numerator(),
            "denominator": measure.denominator(),
            "unit": quantity_unit(measure.unit()),
        })),
        "printedUnitPrice": item.printed_unit_price.as_ref().map(|price| serde_json::json!({
            "amountYen": price.amount_yen.value(),
            "basis": {
                "numerator": price.basis.numerator(),
                "denominator": price.basis.denominator(),
                "unit": quantity_unit(price.basis.unit()),
            },
        })),
    })
}

#[derive(Default)]
pub struct PurchaseCreationContext;

impl PurchaseCreationCrossContext for PurchaseCreationContext {
    async fn require_active_member(
        &mut self,
        conn: &mut diesel_async::AsyncPgConnection,
        household_id: Uuid,
        actor_id: Uuid,
    ) -> Result<bool, CreatePurchasePersistenceError> {
        use public::household_members::dsl as members;
        let role = members::household_members
            .filter(members::household_id.eq(household_id))
            .filter(members::member_id.eq(actor_id))
            .filter(members::left_at.is_null())
            .select(members::role)
            .first::<String>(conn)
            .await
            .optional()?;
        Ok(horse_authorization::authorize(
            role.as_deref(),
            horse_authorization::Operation::FinancialData,
        )
        .is_ok())
    }
    async fn current_default_allocation_version(
        &mut self,
        conn: &mut diesel_async::AsyncPgConnection,
        household_id: Uuid,
    ) -> Result<i64, CreatePurchasePersistenceError> {
        use public::households::dsl as households;
        households::households
            .filter(households::id.eq(household_id))
            .for_share()
            .select(households::default_allocation_version)
            .first::<i64>(conn)
            .await
            .optional()?
            .ok_or(CreatePurchasePersistenceError::HouseholdNotFound)
    }
    async fn validate_catalog_references(
        &mut self,
        conn: &mut diesel_async::AsyncPgConnection,
        household_id: Uuid,
        decision: &CreatePurchaseDecision,
    ) -> Result<(), CreatePurchasePersistenceError> {
        validate_catalog_references(conn, household_id, decision).await
    }
    async fn resolve_source_confirmation(
        &mut self,
        conn: &mut diesel_async::AsyncPgConnection,
        household_id: Uuid,
        source_document_id: Option<&str>,
        source_reference: &str,
    ) -> Result<Option<Uuid>, CreatePurchasePersistenceError> {
        resolve_source_confirmation(conn, household_id, source_document_id, source_reference).await
    }
    async fn persist_source_evidence(
        &mut self,
        conn: &mut diesel_async::AsyncPgConnection,
        input: PersistPurchaseSourceEvidence<'_>,
    ) -> Result<(), CreatePurchasePersistenceError> {
        persist_source_evidence(conn, input).await
    }
    async fn persist_source_confirmation(
        &mut self,
        conn: &mut diesel_async::AsyncPgConnection,
        input: PersistPurchaseSourceConfirmation<'_>,
    ) -> Result<(), CreatePurchasePersistenceError> {
        let PersistPurchaseSourceConfirmation {
            household_id,
            actor_id,
            idempotency_key,
            source_document_id,
            source_reference,
            purchase_id,
        } = input;
        diesel::insert_into(public::source_confirmations::table)
            .values((
                public::source_confirmations::id.eq(Uuid::new_v4()),
                public::source_confirmations::household_id.eq(household_id),
                public::source_confirmations::source_document_id.eq(source_document_id),
                public::source_confirmations::observation_id.eq(None::<Uuid>),
                public::source_confirmations::source_reference.eq(source_reference),
                public::source_confirmations::entity_kind.eq("purchase"),
                public::source_confirmations::entity_id.eq(purchase_id),
                public::source_confirmations::status.eq("confirmed"),
                public::source_confirmations::idempotency_key.eq(idempotency_key),
                public::source_confirmations::changed_by.eq(actor_id),
                public::source_confirmations::changed_at.eq(now),
            ))
            .execute(conn)
            .await?;
        Ok(())
    }
    async fn publish_purchase_created(
        &mut self,
        conn: &mut diesel_async::AsyncPgConnection,
        household_id: Uuid,
        actor_id: Uuid,
        purchase_id: Uuid,
        change: horse_household_change::UiChangeDescriptor,
    ) -> Result<(), CreatePurchasePersistenceError> {
        horse_postgres_common::insert_ui_change(
            conn,
            household_id,
            purchase_id,
            1,
            actor_id,
            chrono::Utc::now(),
            change,
        )
        .await?;
        Ok(())
    }
}

fn quantity_unit(value: bookkeeping_domain::purchase_commands::QuantityUnit) -> &'static str {
    use bookkeeping_domain::purchase_commands::QuantityUnit as U;
    match value {
        U::Piece => "個",
        U::Bottle => "本",
        U::Sheet => "枚",
        U::Bag => "袋",
        U::Box => "箱",
        U::Gram => "g",
        U::Kilogram => "kg",
        U::Milliliter => "ml",
        U::Liter => "L",
    }
}

horse_postgres_common::define_parse_uuid!(CreatePurchasePersistenceError, |field, _| {
    CreatePurchasePersistenceError::InvalidUuid(field)
});
