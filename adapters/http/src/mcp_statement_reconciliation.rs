use std::sync::Arc;

use async_graphql::{Request, Variables};
use evidence_postgres::observation_ingestion::read_reconciliation_source;
use horse_graphql_api::{Actor, Schema, encode_household_id};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor, observation_tools};

pub(super) const NAME: &str = "list_observation_link_targets";

pub(super) fn tool() -> Tool {
    let schema = json!({
        "type":"object","additionalProperties":false,
        "required":["household_id","observation_id","expected_version","target_kind"],
        "properties":{
            "household_id":{"type":"string","format":"uuid"},
            "observation_id":{"type":"string","format":"uuid"},
            "expected_version":{"type":"string","maxLength":73},
            "target_kind":{"enum":["refund_correction","loan_or_repayment"]},
            "limit":{"type":"integer","minimum":1,"maximum":50,"default":25},
            "cursor":{"type":"string","maxLength":2048},
        }
    });
    Tool::new(
        NAME,
        "List existing refund correction or loan/repayment candidates for one unmatched statement line. Supply the version from list_unmatched_observations. A loan or repayment also requires a matching existing bank account; select it explicitly. A page can contain no loan/repayment candidates while there is a next cursor. Only link a candidate when it matches the original statement; candidacy does not waive the check in link_observation.",
        Arc::new(schema.as_object().expect("tool schema is an object").clone()),
    )
    .with_annotations(ToolAnnotations::new().read_only(true).idempotent(true).open_world(false))
    .with_meta(MetaObject(Map::from_iter([("securitySchemes".into(), json!([{"type":"oauth2","scopes":[]}]))])))
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum TargetKind {
    RefundCorrection,
    LoanOrRepayment,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    household_id: Uuid,
    observation_id: Uuid,
    expected_version: String,
    target_kind: TargetKind,
    limit: Option<i32>,
    cursor: Option<String>,
}

const REFUND_CANDIDATES: &str = "query($household:ID!,$document:ID!,$line:String!,$first:Int!,$after:String) {
    page:statementRefundCorrections(householdId:$household,sourceDocumentId:$document,sourceReference:$line,first:$first,after:$after) {
        edges { node { correction_id:id amount_yen:amountYen occurred_at:occurredAt merchant source_filename:sourceFilename } }
        pageInfo { has_next_page:hasNextPage next_cursor:endCursor }
    }
}";

const LOAN_CANDIDATES: &str = "query($household:ID!,$first:Int!,$after:String) {
    page:ledger(householdId:$household,first:$first,after:$after,excludeCancelledRepayments:true) {
        edges { node {
            __typename ledger_entry_id:id occurred_at:occurredAt amount_yen:amountYen description
            ... on LoanTransferLedgerEntry { from_member:fromMember { id display_name:displayName } to_member:toMember { id display_name:displayName } }
            ... on RepaymentTransferLedgerEntry { from_member:fromMember { id display_name:displayName } to_member:toMember { id display_name:displayName } }
        } }
        pageInfo { has_next_page:hasNextPage next_cursor:endCursor }
    }
    household(id:$household) { accounts { id name kind } }
}";

pub(super) async fn targets(
    schema: &Schema,
    pool: &PgPool,
    caller: &VerifiedMcpActor,
    households: &[HouseholdContext],
    arguments: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let args: Args = serde_json::from_value(Value::Object(arguments.unwrap_or_default()))
        .map_err(|_| ErrorData::invalid_params("Invalid statement candidate arguments.", None))?;
    observation_tools::validate_observation_version(args.observation_id, &args.expected_version)?;
    let first = args.limit.unwrap_or(25);
    if !(1..=50).contains(&first)
        || args
            .cursor
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.len() > 2048)
    {
        return Err(ErrorData::invalid_params(
            "Use a limit from 1 to 50 and the previous page's cursor.",
            None,
        ));
    }
    let principal = observation_tools::principal(caller, households, args.household_id)?;
    let member_id = principal.member_id;
    let row =
        read_reconciliation_source(pool, principal, args.observation_id, &args.expected_version)
            .await
            .map_err(observation_tools::storage_error)?;
    let household = encode_household_id(args.household_id);
    let mut vars = json!({"household":household.as_str(),"first":first,"after":args.cursor});
    let query = match args.target_kind {
        TargetKind::RefundCorrection => {
            vars["document"] = json!(row.document_id);
            vars["line"] = json!(row.source_reference);
            REFUND_CANDIDATES
        }
        TargetKind::LoanOrRepayment => LOAN_CANDIDATES,
    };
    let result = schema
        .execute(
            Request::new(query)
                .variables(Variables::from_json(vars))
                .data(Actor(member_id)),
        )
        .await;
    if !result.errors.is_empty() {
        return Err(ErrorData::invalid_params(
            "Candidates are unavailable. Check the original statement type and the previous page's cursor.",
            None,
        ));
    }
    let mut data = result.data.into_json().map_err(|_| {
        ErrorData::internal_error("The statement candidates could not be encoded.", None)
    })?;
    let invalid_response =
        || ErrorData::internal_error("The statement candidates could not be loaded.", None);
    let page = data
        .get_mut("page")
        .and_then(Value::as_object_mut)
        .ok_or_else(invalid_response)?;
    let page_info = page.remove("pageInfo").ok_or_else(invalid_response)?;
    let Some(Value::Array(edges)) = page.remove("edges") else {
        return Err(invalid_response());
    };
    let mut targets = Vec::new();
    for mut edge in edges {
        let mut node = edge["node"].take();
        if matches!(args.target_kind, TargetKind::LoanOrRepayment) {
            let kind = match node.get("__typename").and_then(Value::as_str) {
                Some("LoanTransferLedgerEntry") => "loan",
                Some("RepaymentTransferLedgerEntry") => "repayment",
                _ => continue,
            };
            node.as_object_mut()
                .ok_or_else(invalid_response)?
                .remove("__typename");
            node["kind"] = json!(kind);
        }
        targets.push(node);
    }
    let mut response = json!({
        "observation_id":args.observation_id,"expected_version":args.expected_version,
        "target_kind":args.target_kind,
        "targets":targets,"page_info":{
            "has_next_page":page_info["has_next_page"],
            "next_cursor":page_info["has_next_page"].as_bool().unwrap_or(false).then_some(&page_info["next_cursor"]),
        },
    });
    if matches!(args.target_kind, TargetKind::LoanOrRepayment) {
        let accounts = data["household"]["accounts"]
            .as_array()
            .ok_or_else(invalid_response)?;
        response["bank_accounts"] = json!(
            accounts
                .iter()
                .filter(|record| record["kind"] == "BANK")
                .map(|record| json!({"account_id":record["id"],"name":record["name"]}))
                .collect::<Vec<_>>()
        );
    }
    Ok(CallToolResult::structured(response))
}

#[cfg(test)]
#[path = "mcp_statement_reconciliation_db_test.rs"]
mod db_tests;
