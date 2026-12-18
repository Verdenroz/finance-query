//! Yahoo fundamentals-timeseries response parsing.

use finance_query_base::init;
use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use chrono::NaiveDate;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::fundamentals::FinancialStatement;
use finance_query_base::support::common::dates::parse_date;
use finance_query_types::constants::{Frequency, StatementType};

/// Dated values per statement field.
pub(crate) type Series = BTreeMap<String, BTreeMap<NaiveDate, f64>>;

/// Raw response structure from Yahoo Finance fundamentals-timeseries API
#[derive(Debug, Clone, Deserialize)]
struct RawTimeseriesResponse {
    timeseries: RawTimeseries,
}

#[derive(Debug, Clone, Deserialize)]
struct RawTimeseries {
    result: Vec<RawTimeseriesResult>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawTimeseriesResult {
    meta: RawMeta,
    #[serde(flatten)]
    data: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawMeta {
    #[serde(rename = "type")]
    data_type: Vec<String>,
}

/// Parse the raw Yahoo Finance JSON response
///
/// Converts the nested Yahoo Finance response structure into a clean,
/// user-friendly format by extracting data from timeseries.result[].
pub(crate) fn parse_statement(
    raw: serde_json::Value,
    symbol: &str,
    statement_type: StatementType,
    frequency: Frequency,
) -> Result<FinancialStatement> {
    let what = format!("{} {}", frequency.as_str(), statement_type.as_str());
    let statement = parse_series(raw, symbol, &what)?;
    Ok(init!(FinancialStatement {
        symbol: symbol.to_uppercase(),
        statement_type,
        frequency,
        statement,
        provider_id: None,
    }))
}

/// Parse a timeseries response into one dated series per field, named without
/// its period prefix. `what` names the request in the not-found error.
pub(crate) fn parse_series(raw: serde_json::Value, symbol: &str, what: &str) -> Result<Series> {
    let raw_response: RawTimeseriesResponse = serde_json::from_value(raw).map_err(|e| {
        FinanceError::response_structure(
            "timeseries",
            format!("Failed to parse financials response: {}", e),
        )
    })?;

    if raw_response.timeseries.result.is_empty() {
        return Err(FinanceError::symbol_not_found(
            symbol,
            format!("No {what} data found"),
        ));
    }

    let mut statement: Series = BTreeMap::new();

    for result in raw_response.timeseries.result {
        // Get the metric name from meta.type (e.g., "annualTotalRevenue")
        let metric_name_with_prefix = result.meta.data_type.first().cloned().unwrap_or_default();

        if metric_name_with_prefix.is_empty() {
            continue;
        }

        let code_field = super::data_ids::field_for_code_type(&metric_name_with_prefix);

        // Get the data array using the full metric name as key
        let data_points = match result.data.get(&metric_name_with_prefix) {
            Some(serde_json::Value::Array(arr)) => arr,
            _ => continue,
        };

        let mut date_values: BTreeMap<NaiveDate, f64> = BTreeMap::new();

        for point in data_points {
            if point.is_null() {
                continue;
            }

            let Some(as_of_date) = point
                .get("asOfDate")
                .and_then(|v| v.as_str())
                .and_then(parse_date)
            else {
                continue;
            };

            // Extract the raw value, handling Yahoo's nested structure
            let mut value = extract_value(point.get("reportedValue"));
            if code_field.is_some() {
                value = value.or_else(|| extract_value(point.get("restatedValue")));
            }

            if let Some(v) = value {
                date_values.insert(as_of_date, v);
            }
        }

        if date_values.is_empty() {
            continue;
        }
        // Legacy values overwrite a date and code values only fill gaps, so legacy
        // wins per date whichever series arrives first.
        match code_field {
            Some(field) => {
                let series = statement.entry(field.to_string()).or_default();
                for (date, value) in date_values {
                    series.entry(date).or_insert(value);
                }
            }
            None => statement
                .entry(strip_frequency_prefix(&metric_name_with_prefix))
                .or_default()
                .extend(date_values),
        }
    }

    if statement.is_empty() {
        return Err(FinanceError::symbol_not_found(
            symbol,
            format!("No {what} data found"),
        ));
    }

    Ok(statement)
}

/// Strip frequency prefix from metric name
/// "annualTotalRevenue" -> "TotalRevenue"
/// "quarterlyNetIncome" -> "NetIncome"
fn strip_frequency_prefix(name: &str) -> String {
    for prefix in &["annual", "quarterly", "trailing"] {
        if let Some(stripped) = name.strip_prefix(prefix) {
            return stripped.to_string();
        }
    }
    name.to_string()
}

/// Extract numeric value from Yahoo's reportedValue structure
/// Handles both simple: { "raw": 123.45 }
/// And nested: { "raw": { "parsedValue": 123456789 } }
fn extract_value(reported_value: Option<&serde_json::Value>) -> Option<f64> {
    let rv = reported_value?;

    // Try direct raw field first
    if let Some(raw) = rv.get("raw") {
        // Check if raw is a number
        if let Some(n) = raw.as_f64() {
            return Some(n);
        }
        // Check if raw is an object with parsedValue
        if let Some(parsed) = raw.get("parsedValue") {
            return parsed
                .as_f64()
                .or_else(|| parsed.as_i64().map(|i| i as f64));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(date: &str) -> NaiveDate {
        date.parse().unwrap()
    }

    #[test]
    fn test_strip_frequency_prefix() {
        assert_eq!(strip_frequency_prefix("annualTotalRevenue"), "TotalRevenue");
        assert_eq!(strip_frequency_prefix("quarterlyNetIncome"), "NetIncome");
        assert_eq!(strip_frequency_prefix("trailingMarketCap"), "MarketCap");
        assert_eq!(strip_frequency_prefix("SomeOther"), "SomeOther");
    }

    #[test]
    fn public_metric_names_match_statement_keys() {
        use finance_query_base::fundamental_types::TOTAL_REVENUE;
        let wire = finance_query_base::Frequency::Annual.prefix(TOTAL_REVENUE);
        assert_eq!(strip_frequency_prefix(&wire), TOTAL_REVENUE);
    }

    #[test]
    fn test_extract_value_simple() {
        let json: serde_json::Value = serde_json::json!({
            "raw": 123.45,
            "fmt": "123.45"
        });
        assert_eq!(extract_value(Some(&json)), Some(123.45));
    }

    #[test]
    fn test_extract_value_nested() {
        let json: serde_json::Value = serde_json::json!({
            "raw": {
                "source": "1.23E12",
                "parsedValue": 1230000000000_i64
            },
            "fmt": "1.23T"
        });
        assert_eq!(extract_value(Some(&json)), Some(1230000000000.0));
    }

    #[test]
    fn test_from_response() {
        let json: serde_json::Value = serde_json::json!({
            "timeseries": {
                "result": [
                    {
                        "meta": {
                            "symbol": ["AAPL"],
                            "type": ["annualTotalRevenue"]
                        },
                        "annualTotalRevenue": [
                            {
                                "asOfDate": "2024-09-30",
                                "periodType": "12M",
                                "currencyCode": "USD",
                                "reportedValue": {
                                    "raw": 391035000000.0,
                                    "fmt": "391.04B"
                                }
                            },
                            {
                                "asOfDate": "2023-09-30",
                                "periodType": "12M",
                                "currencyCode": "USD",
                                "reportedValue": {
                                    "raw": 383285000000.0,
                                    "fmt": "383.29B"
                                }
                            }
                        ]
                    },
                    {
                        "meta": {
                            "symbol": ["AAPL"],
                            "type": ["annualNetIncome"]
                        },
                        "annualNetIncome": [
                            {
                                "asOfDate": "2024-09-30",
                                "periodType": "12M",
                                "currencyCode": "USD",
                                "reportedValue": {
                                    "raw": 100913000000.0,
                                    "fmt": "100.91B"
                                }
                            }
                        ]
                    }
                ],
                "error": null
            }
        });

        let result = parse_statement(json, "AAPL", StatementType::Income, Frequency::Annual);
        assert!(result.is_ok());

        let statement = result.unwrap();
        assert_eq!(statement.symbol, "AAPL");
        assert_eq!(statement.statement_type, StatementType::Income);
        assert_eq!(statement.frequency, Frequency::Annual);
        assert!(statement.statement.contains_key("TotalRevenue"));
        assert!(statement.statement.contains_key("NetIncome"));

        let revenue = statement.statement.get("TotalRevenue").unwrap();
        assert_eq!(revenue.get(&day("2024-09-30")), Some(&391035000000.0));
        assert_eq!(revenue.get(&day("2023-09-30")), Some(&383285000000.0));
    }

    fn point(date: &str, key: &str, raw: f64) -> serde_json::Value {
        serde_json::json!({ "asOfDate": date, "periodType": "12M", key: { "raw": raw } })
    }

    #[test]
    fn data_id_series_fills_an_empty_legacy_field() {
        let json = serde_json::json!({
            "timeseries": {
                "result": [
                    { "meta": { "type": ["annualTotalRevenue"] } },
                    {
                        "meta": { "type": ["EQT07_12M"] },
                        "EQT07_12M": [point("2026-09-30", "restatedValue", 478834000000.0)]
                    }
                ],
                "error": null
            }
        });

        let statement =
            parse_statement(json, "AAPL", StatementType::Income, Frequency::Annual).unwrap();

        assert_eq!(statement.statement.len(), 1);
        assert_eq!(
            statement.statement["TotalRevenue"].get(&day("2026-09-30")),
            Some(&478834000000.0)
        );
    }

    #[test]
    fn data_id_fills_only_dates_the_legacy_series_lacks() {
        let code = serde_json::json!({
            "meta": { "type": ["EQYZU_12M"] },
            "EQYZU_12M": [
                point("2025-09-30", "restatedValue", 2.0),
                point("2026-09-30", "restatedValue", 3.0)
            ]
        });
        let legacy = serde_json::json!({
            "meta": { "type": ["annualTotalAssets"] },
            "annualTotalAssets": [point("2025-09-30", "reportedValue", 1.0)]
        });

        for result in [
            vec![code.clone(), legacy.clone()],
            vec![legacy.clone(), code.clone()],
        ] {
            let json = serde_json::json!({ "timeseries": { "result": result, "error": null } });
            let statement =
                parse_statement(json, "AAPL", StatementType::Balance, Frequency::Annual).unwrap();

            let assets = &statement.statement["TotalAssets"];
            assert_eq!(assets.len(), 2);
            assert_eq!(assets.get(&day("2025-09-30")), Some(&1.0));
            assert_eq!(assets.get(&day("2026-09-30")), Some(&3.0));
            assert!(!statement.statement.contains_key("EQYZU_12M"));
        }
    }

    #[test]
    fn legacy_series_ignores_restated_values() {
        let json = serde_json::json!({
            "timeseries": {
                "result": [{
                    "meta": { "type": ["annualNetIncome"] },
                    "annualNetIncome": [point("2026-09-30", "restatedValue", 1.0)]
                }],
                "error": null
            }
        });

        assert!(parse_statement(json, "AAPL", StatementType::Income, Frequency::Annual).is_err());
    }

    #[test]
    fn test_from_response_empty() {
        let json: serde_json::Value = serde_json::json!({
            "timeseries": {
                "result": [],
                "error": null
            }
        });

        let result = parse_statement(json, "INVALID", StatementType::Income, Frequency::Annual);
        assert!(result.is_err());
    }
}
