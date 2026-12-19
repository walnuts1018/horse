use heck::ToSnakeCase;
use rmcp::ErrorData;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use serde_path_to_error::{Path, Segment};

pub(super) fn input_error(field: &str, problem: &'static str, hint: &'static str) -> ErrorData {
    ErrorData::invalid_params(
        format!("{field}: {hint}"),
        Some(json!({ "code": "INVALID_ARGUMENT", "field": field, "problem": problem })),
    )
}

pub(super) fn use_alias(
    input: &mut Map<String, Value>,
    preferred: &'static str,
    old: &'static str,
    hint: &'static str,
) -> Result<(), ErrorData> {
    if let Some(value) = input.remove(old) {
        if input.contains_key(preferred) {
            return Err(input_error(preferred, "conflicting_arguments", hint));
        }
        input.insert(preferred.to_owned(), value);
    }
    Ok(())
}

pub(super) fn check_fields(
    input: &Map<String, Value>,
    schema: &Value,
    prefix: &str,
    hint: &'static str,
) -> Result<(), ErrorData> {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Ok(());
    };
    if input.keys().any(|key| !properties.contains_key(key)) {
        let field = prefix.trim_end_matches('.');
        return Err(input_error(
            if field.is_empty() { "arguments" } else { field },
            "unknown_field",
            hint,
        ));
    }
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for name in required.iter().filter_map(Value::as_str) {
            if !input.contains_key(name) {
                return Err(input_error(
                    &format!("{prefix}{name}"),
                    "required",
                    "Provide this field.",
                ));
            }
        }
    }
    for (key, value) in input {
        if let (Some(child_schema), Some(child_input)) = (properties.get(key), value.as_object()) {
            check_fields(child_input, child_schema, &format!("{prefix}{key}."), hint)?;
        }
    }
    Ok(())
}

pub(super) fn arguments<T: DeserializeOwned>(input: Value, schema: &Value) -> Result<T, ErrorData> {
    serde_path_to_error::deserialize(input).map_err(|error| {
        let field = public_field(error.path(), schema);
        input_error(
            &field,
            "invalid_type_or_format",
            "Use the type and format shown in the tool schema.",
        )
    })
}

fn public_field(path: &Path, mut schema: &Value) -> String {
    let mut field = String::new();
    for segment in path {
        let Segment::Map { key } = segment else { break };
        let Some(property) = schema.get("properties").and_then(|fields| fields.get(key)) else {
            break;
        };
        if !field.is_empty() {
            field.push('.');
        }
        field.push_str(key);
        schema = property;
    }
    if field.is_empty() {
        "arguments".to_owned()
    } else {
        field
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ResponseFormat {
    #[default]
    Legacy,
    SnakeCase,
}

impl ResponseFormat {
    pub(super) fn purchase(self, purchase: Value) -> Result<Value, ErrorData> {
        Ok(json!({
            "purchase": match self {
                Self::Legacy => purchase,
                Self::SnakeCase => snake_keys(purchase)?,
            }
        }))
    }

    pub(super) fn purchases(self, mut result: Value) -> Result<Value, ErrorData> {
        if matches!(self, Self::Legacy) {
            return Ok(json!({"purchases": result}));
        }
        let page = result["pageInfo"].take();
        let purchases = result["edges"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .map(|edge| snake_keys(edge["node"].take()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(json!({
            "purchases": purchases,
            "total_count": result["totalCount"],
            "page_info": page_info(&page["hasNextPage"], &page["endCursor"]),
        }))
    }

    pub(super) fn page(self, mut result: Value, flag: &str) -> Result<Value, ErrorData> {
        if matches!(self, Self::Legacy) {
            return Ok(result);
        }
        let Some(fields) = result.as_object_mut() else {
            return Err(invalid_response());
        };
        let more = fields.remove(flag).unwrap_or(Value::Null);
        let next = fields.remove("next_cursor").unwrap_or(Value::Null);
        let count = fields.remove("count");
        fields.insert("page_info".to_owned(), page_info(&more, &next));
        if let Some(count) = count {
            fields.insert("total_count".to_owned(), count);
        }
        snake_keys(result)
    }
}

fn page_info(has_next_page: &Value, next_cursor: &Value) -> Value {
    let has_next_page = has_next_page.as_bool().unwrap_or(false);
    json!({ "has_next_page": has_next_page, "next_cursor": has_next_page.then_some(next_cursor) })
}

fn snake_keys(value: Value) -> Result<Value, ErrorData> {
    match value {
        Value::Object(fields) => {
            let mut mapped = Map::new();
            for (key, value) in fields {
                if mapped
                    .insert(key.to_snake_case(), snake_keys(value)?)
                    .is_some()
                {
                    return Err(invalid_response());
                }
            }
            Ok(Value::Object(mapped))
        }
        Value::Array(values) => Ok(Value::Array(
            values
                .into_iter()
                .map(snake_keys)
                .collect::<Result<_, _>>()?,
        )),
        other => Ok(other),
    }
}

fn invalid_response() -> ErrorData {
    ErrorData::internal_error(
        "The response could not be encoded in the requested format.",
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatibility_keeps_existing_keys_and_new_paging_does_not_rewrite_cursor_values() {
        let legacy = json!({
            "pageInfo":{"hasNextPage":true,"endCursor":"cursor_With-case"},
            "totalCount":1,
            "edges":[{"node":{"id":"OpaqueId","totalYen":500,"registered_by":{"member_id":"RelayMember"}}}],
        });
        assert_eq!(
            ResponseFormat::Legacy.purchases(legacy.clone()).unwrap(),
            json!({"purchases":legacy})
        );
        let new = ResponseFormat::SnakeCase.purchases(legacy).unwrap();
        assert_eq!(
            new,
            json!({
                "page_info":{"has_next_page":true,"next_cursor":"cursor_With-case"},
                "total_count":1,
                "purchases":[{"id":"OpaqueId","total_yen":500,"registered_by":{"member_id":"RelayMember"}}],
            })
        );

        let item_page = json!({"items":[],"next_cursor":"last-id","has_next_page":false});
        assert_eq!(
            ResponseFormat::SnakeCase
                .page(item_page, "has_next_page")
                .unwrap(),
            json!({"items":[],"page_info":{"has_next_page":false,"next_cursor":null}})
        );
        let pending = json!({"purchases":[],"count":8,"has_more":true,"next_cursor":"pending-key"});
        assert_eq!(
            ResponseFormat::SnakeCase.page(pending, "has_more").unwrap(),
            json!({"purchases":[],"total_count":8,"page_info":{"has_next_page":true,"next_cursor":"pending-key"}})
        );
    }
}
