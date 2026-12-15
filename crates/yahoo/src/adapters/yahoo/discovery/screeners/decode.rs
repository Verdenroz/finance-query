//! Decoders for Yahoo's predefined and custom screener responses.

use super::wire::WireField;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::discovery::screeners::{CustomScreenerResults, ScreenerRow};
use finance_query_base::models::discovery::screeners::{ScreenerQuote, ScreenerResults};
use finance_query_base::models::quote::FormattedValue;
use finance_query_types::constants::screeners::Screener;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

fn structure_error(field: &str, context: impl ToString) -> FinanceError {
    FinanceError::response_structure(field.to_string(), context.to_string())
}

#[derive(Deserialize)]
struct PredefinedResponse {
    finance: PredefinedFinance,
}

#[derive(Deserialize)]
struct PredefinedFinance {
    result: Vec<PredefinedResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PredefinedResult {
    quotes: Vec<ScreenerQuote>,
    #[serde(default)]
    last_updated: Option<i64>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    total: Option<u64>,
}

/// Flattens a predefined screener response into [`ScreenerResults`].
pub(crate) fn decode_predefined(raw: Value, screener: Screener) -> Result<ScreenerResults> {
    let response: PredefinedResponse =
        serde_json::from_value(raw).map_err(|e| structure_error("screeners", e))?;
    let result = response
        .finance
        .result
        .into_iter()
        .next()
        .ok_or_else(|| structure_error("screeners", "No screener data in response"))?;
    Ok(init!(ScreenerResults {
        quotes: result
            .quotes
            .into_iter()
            .map(ScreenerQuote::with_percent_units)
            .collect(),
        screener,
        description: result.description,
        last_updated: result.last_updated.map(|ms| ms / 1000),
        total: result.total,
    }))
}

/// A rejected query is the caller's fault; any other error body is an upstream failure.
fn upstream_error(error: &Value) -> FinanceError {
    let code: String = error["code"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if matches!(
        code.as_str(),
        "badrequest" | "invalidargument" | "invalidrequest"
    ) {
        return FinanceError::invalid_parameter(
            "query",
            format!("Yahoo Finance rejected the query: {error}"),
        );
    }
    FinanceError::server(502, format!("Yahoo Finance error: {error}"))
        .with_provider(finance_query_base::Provider::Yahoo)
}

#[derive(Deserialize)]
struct CustomResponse {
    finance: CustomFinance,
}

#[derive(Deserialize)]
struct CustomFinance {
    result: Option<Vec<CustomResult>>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct CustomResult {
    #[serde(default)]
    start: u32,
    #[serde(default)]
    total: Option<i64>,
    #[serde(default)]
    records: Vec<Value>,
}

/// Maps a custom screener response into rows carrying the requested `columns`.
pub(super) fn decode_page<F: WireField>(
    raw: Value,
    columns: &[F],
) -> Result<CustomScreenerResults<F>> {
    let response: CustomResponse =
        serde_json::from_value(raw).map_err(|e| structure_error("custom_screener", e))?;
    if let Some(error) = response.finance.error {
        return Err(upstream_error(&error));
    }
    let result = response
        .finance
        .result
        .and_then(|results| results.into_iter().next())
        .ok_or_else(|| structure_error("custom_screener", "No screener data in response"))?;

    let mut rows = Vec::with_capacity(result.records.len());
    let mut skipped = 0;
    for record in result.records {
        match decode_row(record, columns)? {
            Some(row) => rows.push(row),
            None => {
                skipped += 1;
                tracing::warn!(target: log_target!(), "dropped an undecodable custom screener record");
            }
        }
    }
    Ok(init!(CustomScreenerResults::<F> {
        records: rows.len() as u32 + skipped,
        rows,
        total: result.total.map(|total| total.max(0) as u64),
        offset: result.start,
        skipped,
    }))
}

fn decode_row<F: WireField>(record: Value, columns: &[F]) -> Result<Option<ScreenerRow<F>>> {
    let Value::Object(mut record) = record else {
        return Err(structure_error(
            "custom_screener",
            "record is not an object",
        ));
    };
    let Some(symbol) = record.remove("ticker").filter(Value::is_string) else {
        return Ok(None);
    };

    let values: BTreeMap<String, FormattedValue<f64>> = columns
        .iter()
        .filter_map(|field| {
            let (_, response_key) = field.keys()?;
            let value = serde_json::from_value(record.get(response_key)?.clone()).ok()?;
            Some((field.name().to_string(), value))
        })
        .collect();
    let categories = F::CATEGORY_KEYS
        .iter()
        .filter_map(|(name, key)| Some((name.to_string(), record.get(*key)?.as_str()?.to_string())))
        .collect();

    record.insert("symbol".to_string(), symbol);
    let Some(quote) = quote_from_record::<F>(record) else {
        return Ok(None);
    };
    Ok(Some(init!(ScreenerRow::<F> {
        quote,
        values,
        categories,
        marker: std::marker::PhantomData,
    })))
}

fn rename(record: &mut Map<String, Value>, from: &str, to: &str) {
    if let Some(value) = record.remove(from) {
        record.entry(to).or_insert(value);
    }
}

// Yahoo sends integer columns such as market cap as floats.
fn round_to_integer(record: &mut Map<String, Value>, key: &str) {
    let Some(value) = record.get_mut(key) else {
        return;
    };
    let raw = match value {
        Value::Object(formatted) => formatted.get_mut("raw"),
        plain => Some(plain),
    };
    if let Some(raw) = raw.filter(|raw| raw.is_f64()) {
        *raw = Value::from(raw.as_f64().unwrap_or_default().round() as i64);
    }
}

fn fill(record: &mut Map<String, Value>, key: &str, value: Value) {
    if record.get(key).is_none_or(Value::is_null) {
        record.insert(key.to_string(), value);
    }
}

fn quote_from_record<F: WireField>(mut record: Map<String, Value>) -> Option<ScreenerQuote> {
    rename(&mut record, "companyName", "shortName");
    rename(&mut record, "peRatioLtm", "trailingPE");
    rename(&mut record, "avgDailyVol3m", "averageDailyVolume3m");
    round_to_integer(&mut record, "marketCap");
    round_to_integer(&mut record, "sharesOutstanding");
    fill(&mut record, "quoteType", Value::from(F::WIRE_QUOTE_TYPE));
    for key in [
        "regularMarketPrice",
        "regularMarketChange",
        "regularMarketChangePercent",
    ] {
        record.entry(key).or_insert(Value::Null);
    }
    serde_json::from_value(Value::Object(record)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::models::discovery::screeners::{
        EquityExchange, EquityField, EquityIndustry, EquityPeerGroup, EquityRegion, EquitySector,
        FundCategory, FundExchange, FundField,
    };
    use finance_query_types::constants::exchange_codes::ExchangeCode;
    use finance_query_types::constants::sectors::Sector;
    use serde_json::json;

    const EQUITY: &str =
        include_str!("../../../../../../../tests/fixtures/yahoo/custom_screener_equity.json");
    const FUND: &str =
        include_str!("../../../../../../../tests/fixtures/yahoo/custom_screener_fund.json");

    fn equity_fixture() -> Value {
        serde_json::from_str(EQUITY).unwrap()
    }

    #[test]
    fn requested_column_is_present_in_percent_points() {
        let page = decode_page(equity_fixture(), &[EquityField::ReturnOnEquity]).unwrap();
        assert_eq!(page.rows.len(), 5);
        let apple = &page.rows[0];
        assert_eq!(apple.quote().symbol, "AAPL");
        assert_eq!(apple.get(EquityField::ReturnOnEquity), Some(142.2567));
        assert_eq!(
            apple.formatted(EquityField::ReturnOnEquity),
            Some("142.26%")
        );
    }

    #[test]
    fn columns_not_requested_stay_out_of_values() {
        let page = decode_page(equity_fixture(), &[EquityField::ReturnOnEquity]).unwrap();
        assert_eq!(page.rows[0].values().len(), 1);
        assert_eq!(page.rows[0].get(EquityField::Beta), None);
    }

    #[test]
    fn page_metadata_comes_from_the_response() {
        let page = decode_page::<EquityField>(equity_fixture(), &[]).unwrap();
        assert_eq!((page.offset, page.records, page.skipped), (0, 5, 0));
        assert_eq!(page.total, Some(19999));
        assert_eq!(page.next_offset(), Some(5));
    }

    #[test]
    fn quote_fields_and_sector_are_mapped() {
        let page = decode_page::<EquityField>(equity_fixture(), &[]).unwrap();
        let apple = &page.rows[0];
        assert_eq!(apple.quote().short_name.as_deref(), Some("Apple Inc."));
        assert!(
            apple
                .quote()
                .market_cap
                .as_ref()
                .and_then(|v| v.raw)
                .unwrap()
                > 1_000_000_000_000
        );
        assert!(
            apple
                .quote()
                .trailing_pe
                .as_ref()
                .and_then(|v| v.raw)
                .is_some()
        );
        assert_eq!(
            apple.category_str(finance_query_base::models::discovery::screeners::EquitySector),
            Some("Technology")
        );
    }

    #[test]
    fn every_equity_category_is_typed() {
        let page = decode_page::<EquityField>(equity_fixture(), &[]).unwrap();
        for row in &page.rows {
            assert!(row.category(EquitySector).is_some());
            assert!(row.category(EquityRegion).is_some());
            assert!(row.category(EquityIndustry).is_some());
            assert!(row.category(EquityExchange).is_some());
            assert_eq!(
                row.category(EquityPeerGroup).is_some(),
                row.category_str(EquityPeerGroup).is_some()
            );
        }
        assert_eq!(
            page.rows[0].category(EquitySector),
            Some(Sector::Technology)
        );
        assert_eq!(
            page.rows[0].category(EquityExchange),
            Some(ExchangeCode::Nms)
        );
    }

    #[test]
    fn every_fund_category_is_typed() {
        let body: Value = serde_json::from_str(FUND).unwrap();
        let page = decode_page::<FundField>(body, &[]).unwrap();
        for row in &page.rows {
            assert!(
                row.category(FundCategory).is_some(),
                "{:?}",
                row.category_str(FundCategory)
            );
            assert!(row.category(FundExchange).is_some());
        }
    }

    #[test]
    fn record_without_ticker_is_skipped_and_counted() {
        let mut body = equity_fixture();
        let records = body["finance"]["result"][0]["records"]
            .as_array_mut()
            .unwrap();
        records[1].as_object_mut().unwrap().remove("ticker");
        let page = decode_page::<EquityField>(body, &[]).unwrap();
        assert_eq!(page.rows.len(), 4);
        assert_eq!(page.skipped, 1);
        assert_eq!(page.records, 5);
    }

    #[test]
    fn undecodable_record_is_skipped_and_counted() {
        let mut body = equity_fixture();
        let records = body["finance"]["result"][0]["records"]
            .as_array_mut()
            .unwrap();
        records[2]["regularMarketPrice"] = json!("not a price");
        let page = decode_page::<EquityField>(body, &[]).unwrap();
        assert_eq!(page.rows.len(), 4);
        assert_eq!(page.skipped, 1);
    }

    #[test]
    fn null_name_and_exchange_are_none() {
        let body = json!({"finance": {"result": [{"start": 0, "total": 1, "records": [
            {"ticker": "ABC", "companyName": null, "exchange": null}
        ]}], "error": null}});
        let page = decode_page::<EquityField>(body, &[]).unwrap();
        assert_eq!(page.rows[0].quote().short_name, None);
        assert_eq!(page.rows[0].quote().exchange, None);
    }

    #[test]
    fn missing_column_is_none_not_an_error() {
        let body = json!({"finance": {"result": [{"start": 0, "total": 1, "records": [
            {"ticker": "ABC", "companyName": "Abc Corp"}
        ]}], "error": null}});
        let page = decode_page(body, &[EquityField::ReturnOnEquity]).unwrap();
        assert_eq!(page.rows[0].get(EquityField::ReturnOnEquity), None);
        assert!(!page.has_more());
    }

    #[test]
    fn structural_failures_are_response_structure_errors() {
        for body in [
            json!({"finance": {"result": [], "error": null}}),
            json!({"nope": 1}),
            json!({"finance": {"result": [{"records": [5]}], "error": null}}),
        ] {
            let err = decode_page::<EquityField>(body, &[]).unwrap_err();
            assert!(
                matches!(err, FinanceError::ResponseStructure { .. }),
                "{err}"
            );
        }
    }

    #[test]
    fn upstream_rejection_is_an_invalid_query() {
        let body = json!({"finance": {"result": null, "error": {"code": "Bad Request"}}});
        let err = decode_page::<EquityField>(body, &[]).unwrap_err();
        assert!(
            matches!(&err, FinanceError::InvalidParameter { param, .. } if param == "query"),
            "{err}"
        );
    }

    #[test]
    fn other_upstream_errors_are_retriable_server_errors() {
        let body = json!({"finance": {"result": null, "error": {"code": "Internal Server Error"}}});
        let err = decode_page::<EquityField>(body, &[]).unwrap_err();
        assert!(matches!(err, FinanceError::Server { .. }), "{err}");
        assert!(err.is_retriable());
    }

    #[test]
    fn fund_rows_carry_ratings() {
        let body: Value = serde_json::from_str(FUND).unwrap();
        let page = decode_page(
            body,
            &[FundField::RiskRating, FundField::MinInitialInvestment],
        )
        .unwrap();
        assert_eq!(page.rows[0].get(FundField::RiskRating), Some(3.0));
        assert_eq!(
            page.rows[3].get(FundField::MinInitialInvestment),
            Some(5000.0)
        );
        assert_eq!(page.rows[0].quote().exchange.as_deref(), Some("NAS"));
    }

    #[test]
    fn predefined_units_match_quote() {
        let response = decode_predefined(
            json!({
                "finance": {"result": [{"canonicalName": "MOST_ACTIVES", "total": 429, "quotes": [{
                    "symbol": "AAPL",
                    "quoteType": "EQUITY",
                    "exchange": "NMS",
                    "regularMarketPrice": {"raw": 230.0, "fmt": "230.00"},
                    "regularMarketChange": {"raw": 1.5, "fmt": "1.50"},
                    "regularMarketChangePercent": {"raw": 0.66, "fmt": "0.66%"},
                    "dividendYield": {"raw": 0.78, "fmt": "0.78%"},
                "trailingAnnualDividendYield": {"raw": 0.0041, "fmt": "0.41%"},
                "fiftyDayAverageChangePercent": {"raw": 0.0508, "fmt": "5.08%"},
                    "twoHundredDayAverageChangePercent": {"raw": -0.02, "fmt": "-2.00%"},
                    "fiftyTwoWeekChangePercent": {"raw": 33.2, "fmt": "33.20%"}
                }]}]}
            }),
            Screener::MostActives,
        )
        .unwrap();
        assert_eq!(response.screener, Screener::MostActives);
        assert_eq!(response.total, Some(429));
        let quote = &response.quotes[0];
        let raw = |v: &Option<FormattedValue<f64>>| v.as_ref().and_then(|v| v.raw).unwrap();
        assert!((raw(&quote.fifty_day_average_change_percent) - 5.08).abs() < 1e-9);
        assert!((raw(&quote.two_hundred_day_average_change_percent) + 2.0).abs() < 1e-9);
        assert!((raw(&quote.fifty_two_week_change_percent) - 33.2).abs() < 1e-9);
        assert!((raw(&quote.dividend_yield) - 0.0078).abs() < 1e-9);
        assert!((raw(&quote.trailing_annual_dividend_yield) - 0.0041).abs() < 1e-9);
    }

    #[test]
    fn captured_most_actives_last_updated_is_epoch_seconds() {
        let page: Value = serde_json::from_str(include_str!(
            "../../../../../../../benches/fixtures/screener.json"
        ))
        .unwrap();
        let response = decode_predefined(
            json!({"finance": {"result": [page]}}),
            Screener::MostActives,
        )
        .unwrap();
        assert_eq!(response.last_updated, Some(1747133602));
    }

    #[test]
    fn predefined_last_updated_is_epoch_seconds() {
        let response = decode_predefined(
            json!({"finance": {"result": [{"lastUpdated": 1747133602605_i64, "quotes": []}]}}),
            Screener::MostActives,
        )
        .unwrap();
        assert_eq!(response.last_updated, Some(1747133602));
    }
}
