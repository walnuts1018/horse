use bookkeeping_domain::{
    MAX_YEN, Yen,
    purchase_commands::{DatePrecision, Measure, PrintedUnitPrice, QuantityUnit},
};
use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PurchaseMeasureInput {
    numerator: i64,
    denominator: i64,
    unit: String,
}

impl PurchaseMeasureInput {
    pub(super) fn measure(&self) -> Option<Measure> {
        let unit = QuantityUnit::parse(&self.unit).ok()?;
        Measure::new(self.numerator, self.denominator, unit).ok()
    }

    pub(super) fn graphql(&self) -> Option<Value> {
        self.measure()?;
        Some(graphql_measure(
            self.numerator,
            self.denominator,
            &self.unit,
        ))
    }
}

pub(super) fn graphql_measure(numerator: i64, denominator: i64, unit: &str) -> Value {
    json!({"numerator": numerator.to_string(), "denominator": denominator.to_string(), "unit": unit})
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PurchaseUnitPriceInput {
    amount_yen: i64,
    basis: PurchaseMeasureInput,
}

impl PurchaseUnitPriceInput {
    pub(super) fn price(&self) -> Option<PrintedUnitPrice> {
        Some(PrintedUnitPrice {
            amount_yen: Yen::new(self.amount_yen).ok()?,
            basis: self.basis.measure()?,
        })
    }

    pub(super) fn graphql(&self) -> Option<Value> {
        self.price()?;
        Some(json!({"amountYen": self.amount_yen, "basis": self.basis.graphql()?}))
    }
}

pub(super) fn measure_schema() -> Value {
    json!({"type":"object", "additionalProperties":false, "required":["numerator","denominator","unit"],
        "properties":{
            "numerator":{"type":"integer","minimum":1,"maximum":MAX_YEN},
            "denominator":{"type":"integer","minimum":1,"maximum":1000000},
            "unit":{"type":"string","enum":["個","本","枚","袋","箱","g","kg","ml","L"]}
        },
        "description":"Exact positive quantity as a reduced fraction; do not guess a quantity or unit."
    })
}

pub(super) fn unit_price_schema() -> Value {
    json!({"type":"object", "additionalProperties":false, "required":["amount_yen","basis"],
        "properties":{"amount_yen":{"type":"integer","minimum":0,"maximum":MAX_YEN}, "basis":measure_schema()},
        "description":"Printed unit price and its printed basis, for reference only. Does not calculate the final line amount."
    })
}

pub(super) fn purchase_time(
    date: Option<&str>,
    timestamp: Option<&str>,
) -> Option<(DateTime<Utc>, DatePrecision)> {
    match (date, timestamp) {
        (Some(date), None) => {
            let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
            if date.len() != 10 || parsed.format("%Y-%m-%d").to_string() != date {
                return None;
            }
            Some((
                tokyo()
                    .from_local_datetime(&parsed.and_hms_opt(0, 0, 0)?)
                    .single()?
                    .to_utc(),
                DatePrecision::DateOnly,
            ))
        }
        (None, Some(timestamp)) => Some((
            DateTime::parse_from_rfc3339(timestamp).ok()?.to_utc(),
            DatePrecision::DateTime,
        )),
        _ => None,
    }
}

pub(super) fn tokyo() -> FixedOffset {
    FixedOffset::east_opt(9 * 60 * 60).expect("JST offset is valid")
}
