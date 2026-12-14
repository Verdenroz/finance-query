//! Shared DTO-to-model helpers used by more than one provider bridge.

use super::Provider;
use crate::constants::{Frequency, StatementType};
use crate::kit::common::dates::parse_date;

pub(crate) fn json_value_to_f64(value: serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|v| v as f64))
        .or_else(|| value.as_u64().map(|v| v as f64))
        .or_else(|| value.as_str().and_then(|s| s.parse::<f64>().ok()))
        .or_else(|| {
            value
                .get("raw")
                .and_then(|raw| raw.as_f64().or_else(|| raw.as_i64().map(|v| v as f64)))
        })
}

pub fn build_financial_statement(
    symbol: String,
    statement_type: StatementType,
    frequency: Frequency,
    provider_id: Provider,
    data: std::collections::HashMap<String, std::collections::HashMap<String, serde_json::Value>>,
) -> crate::models::fundamentals::FinancialStatement {
    let statement = data
        .into_iter()
        .filter_map(|(metric, values)| {
            let values: std::collections::BTreeMap<chrono::NaiveDate, f64> = values
                .into_iter()
                .filter_map(|(date, value)| Some((parse_date(&date)?, json_value_to_f64(value)?)))
                .collect();
            if values.is_empty() {
                None
            } else {
                Some((metric, values))
            }
        })
        .collect();
    crate::models::fundamentals::FinancialStatement {
        symbol,
        statement_type,
        frequency,
        statement: super::statement_metrics::canonicalize(provider_id, statement_type, statement),
        provider_id: Some(provider_id),
    }
}

pub fn build_options(
    symbol: String,
    provider_id: Provider,
    expiration_dates: Vec<chrono::NaiveDate>,
    calls: Vec<crate::models::options::OptionContract>,
    puts: Vec<crate::models::options::OptionContract>,
) -> crate::models::options::Options {
    let mut options =
        crate::models::options::Options::from_contracts(symbol, expiration_dates, calls, puts);
    options.provider_id = Some(provider_id);
    options
}

pub fn range_to_dates(range: crate::TimeRange) -> (String, String) {
    use chrono::{Datelike, Utc};
    let end = Utc::now();
    if range == crate::TimeRange::YearToDate {
        let year = end.year();
        let start = chrono::NaiveDate::from_ymd_opt(year, 1, 1)
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .map(|dt| dt.and_utc())
            .unwrap_or(end);
        return (
            start.format("%Y-%m-%d").to_string(),
            end.format("%Y-%m-%d").to_string(),
        );
    }
    let days = range.approx_duration_secs() / 86_400;
    let start = end - chrono::Duration::days(days);
    (
        start.format("%Y-%m-%d").to_string(),
        end.format("%Y-%m-%d").to_string(),
    )
}
