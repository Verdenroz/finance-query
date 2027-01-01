//! Commodity price endpoints: oil, gas, metals, agriculture, and composite index.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;

use super::build_client;
use super::models::*;

/// Helper to parse a commodity/economic-style response.
fn parse_commodity_series(json: &serde_json::Value) -> Result<CommoditySeriesDTO> {
    let name = json
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);
    let interval = json
        .get("interval")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let unit = json
        .get("unit")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);

    let data = json
        .get("data")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            FinanceError::response_structure("data", "Missing data array in commodity response")
        })?
        .iter()
        .filter_map(|d| {
            let date = d.get("date")?.as_str()?.to_string();
            let raw = d.get("value")?.as_str()?;
            let value = if raw == "." || raw == "None" || raw.is_empty() {
                None
            } else {
                raw.parse::<f64>().ok()
            };
            Some(CommodityDataPointDTO { date, value })
        })
        .collect();

    Ok(CommoditySeriesDTO {
        name,
        interval,
        unit,
        data,
    })
}

/// Fetch a commodity series by function name and optional interval.
pub(crate) async fn fetch_commodity(
    function: &str,
    interval: Option<&str>,
) -> Result<CommoditySeriesDTO> {
    let client = build_client()?;
    let params: Vec<(&str, &str)> = match interval {
        Some(i) => vec![("interval", i)],
        None => vec![],
    };
    let json = client.get(function, &params).await?;
    parse_commodity_series(&json)
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical CommodityQuote for a commodity symbol.
pub async fn fetch_commodities_quote_response(
    symbol: &str,
) -> Result<finance_query_base::models::commodities::CommodityQuote> {
    let interval = finest_interval(symbol);
    let series = fetch_commodity(symbol, Some(interval))
        .await
        .map_err(|error| super::unknown_symbol(symbol, error))?;
    Ok(series_to_quote(symbol, series, interval == "daily"))
}

/// The finest interval Alpha Vantage serves for `function`: daily for oil and
/// gas, monthly for the metal, crop and index series.
fn finest_interval(function: &str) -> &'static str {
    match function {
        "WTI" | "BRENT" | "NATURAL_GAS" => "daily",
        _ => "monthly",
    }
}

/// Map a commodity series to the canonical
/// [`CommodityQuote`](finance_query_base::models::commodities::CommodityQuote), deriving
/// change from the two most recent data points that have a value when `daily`.
fn series_to_quote(
    symbol: &str,
    series: CommoditySeriesDTO,
    daily: bool,
) -> finance_query_base::models::commodities::CommodityQuote {
    let mut values = series.data.iter().filter_map(|point| point.value);
    let (price, change, change_percent) = match (values.next(), values.next()) {
        (Some(l), Some(p)) if daily && p != 0.0 => {
            let chg = l - p;
            (Some(l), Some(chg), Some((chg / p) * 100.0))
        }
        (Some(l), _) => (Some(l), None, None),
        _ => (None, None, None),
    };
    init!(finance_query_base::models::commodities::CommodityQuote {
        symbol: symbol.to_string(),
        name: series.name,
        unit: series.unit,
        price,
        change,
        change_percent,
        timestamp: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_commodity_series() {
        let json = serde_json::json!({
            "name": "Crude Oil Prices - West Texas Intermediate (WTI)",
            "interval": "monthly",
            "unit": "dollars per barrel",
            "data": [
                { "date": "2024-01-01", "value": "72.68" },
                { "date": "2023-12-01", "value": "71.65" },
                { "date": "2023-11-01", "value": "." }
            ]
        });

        let series = parse_commodity_series(&json).unwrap();
        assert_eq!(
            series.name.as_deref(),
            Some("Crude Oil Prices - West Texas Intermediate (WTI)")
        );
        assert_eq!(series.interval, "monthly");
        assert_eq!(series.unit.as_deref(), Some("dollars per barrel"));
        assert_eq!(series.data.len(), 3);
        assert!((series.data[0].value.unwrap() - 72.68).abs() < 0.01);
        assert!(series.data[2].value.is_none()); // "." → None
    }

    #[test]
    fn test_parse_commodity_missing_data() {
        let json = serde_json::json!({"name": "WTI"});
        assert!(parse_commodity_series(&json).is_err());
    }

    #[tokio::test]
    async fn test_commodity_wti_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "WTI".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "name": "WTI",
                    "interval": "monthly",
                    "unit": "dollars per barrel",
                    "data": [
                        { "date": "2024-01-01", "value": "72.68" }
                    ]
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client.get("WTI", &[]).await.unwrap();
        let series = parse_commodity_series(&json).unwrap();
        assert_eq!(series.data.len(), 1);
        assert!((series.data[0].value.unwrap() - 72.68).abs() < 0.01);

        // Mocked HTTP → parse → canonical CommodityQuote, covering the full
        // fetch_commodities_quote_response pipeline without a network call.
        let quote = series_to_quote("WTI", series, true);
        assert_eq!(quote.symbol, "WTI");
        assert_eq!(quote.unit.as_deref(), Some("dollars per barrel"));
        assert_eq!(quote.price, Some(72.68));
        assert!(quote.change.is_none(), "single point has no change");
    }

    #[tokio::test]
    async fn an_unknown_commodity_function_is_symbol_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "GOLD".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"Error Message":"This API function (GOLD) does not exist."}"#)
            .create_async()
            .await;

        let err =
            super::super::with_mock_server(&server.url(), fetch_commodities_quote_response("GOLD"))
                .await
                .unwrap_err();
        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "GOLD"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_invalid_key_on_a_commodity_is_an_authentication_failure() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "WTI".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"Error Message": "the parameter apikey is invalid or missing. Please claim your free API key on (https://www.alphavantage.co/support/#api-key). It should take less than 20 seconds."}"#)
            .create_async()
            .await;

        let err =
            super::super::with_mock_server(&server.url(), fetch_commodities_quote_response("WTI"))
                .await
                .unwrap_err();
        assert!(
            matches!(err, FinanceError::AuthenticationFailed { .. }),
            "{err:?}"
        );
    }

    async fn quote_from(function: &str, interval: &str) -> CommodityQuoteResult {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), function.into()),
                mockito::Matcher::UrlEncoded("interval".into(), interval.into()),
            ]))
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "name": function,
                    "interval": interval,
                    "unit": "dollars",
                    "data": [
                        { "date": "2024-02-01", "value": "80.0" },
                        { "date": "2024-01-01", "value": "70.0" }
                    ]
                })
                .to_string(),
            )
            .create_async()
            .await;
        super::super::with_mock_server(&server.url(), fetch_commodities_quote_response(function))
            .await
    }

    type CommodityQuoteResult = Result<finance_query_base::models::commodities::CommodityQuote>;

    #[tokio::test]
    async fn oil_and_gas_quotes_use_daily_points_for_the_change() {
        for function in ["WTI", "BRENT", "NATURAL_GAS"] {
            let quote = quote_from(function, "daily").await.unwrap();
            assert_eq!(quote.price, Some(80.0), "{function}");
            assert_eq!(quote.change, Some(10.0), "{function}");
        }
    }

    #[tokio::test]
    async fn monthly_only_quotes_have_a_price_but_no_change() {
        for function in [
            "COPPER",
            "ALUMINUM",
            "WHEAT",
            "CORN",
            "COTTON",
            "SUGAR",
            "COFFEE",
            "ALL_COMMODITIES",
        ] {
            let quote = quote_from(function, "monthly").await.unwrap();
            assert_eq!(quote.price, Some(80.0), "{function}");
            assert_eq!(quote.change, None, "{function}");
            assert_eq!(quote.change_percent, None, "{function}");
        }
    }

    fn wti_series(data: serde_json::Value) -> CommoditySeriesDTO {
        serde_json::from_value(serde_json::json!({
            "name": "WTI",
            "interval": "daily",
            "unit": "dollars per barrel",
            "data": data
        }))
        .unwrap()
    }

    #[test]
    fn series_to_quote_derives_change_from_two_latest_points() {
        let quote = series_to_quote(
            "WTI",
            wti_series(serde_json::json!([
                {"date": "2024-01-02", "value": 74.0},
                {"date": "2024-01-01", "value": 72.0}
            ])),
            true,
        );
        assert_eq!(quote.symbol, "WTI");
        assert_eq!(quote.name.as_deref(), Some("WTI"));
        assert_eq!(quote.unit.as_deref(), Some("dollars per barrel"));
        assert_eq!(quote.price, Some(74.0));
        assert_eq!(quote.change, Some(2.0));
        let pct = quote.change_percent.unwrap();
        assert!((pct - (2.0 / 72.0 * 100.0)).abs() < 1e-9);
    }

    #[test]
    fn series_to_quote_skips_missing_points_for_latest_and_previous() {
        let quote = series_to_quote(
            "WTI",
            wti_series(serde_json::json!([
                {"date": "2024-01-04", "value": null},
                {"date": "2024-01-03", "value": 74.0},
                {"date": "2024-01-02", "value": null},
                {"date": "2024-01-01", "value": 72.0}
            ])),
            true,
        );
        assert_eq!(quote.price, Some(74.0));
        assert_eq!(quote.change, Some(2.0));
    }

    #[test]
    fn series_to_quote_single_point_has_price_but_no_change() {
        let quote = series_to_quote(
            "WTI",
            wti_series(serde_json::json!([{"date": "2024-01-02", "value": 74.0}])),
            true,
        );
        assert_eq!(quote.price, Some(74.0));
        assert!(quote.change.is_none());
    }

    #[test]
    fn series_to_quote_missing_prev_value_yields_price_only() {
        let quote = series_to_quote(
            "WTI",
            wti_series(serde_json::json!([
                {"date": "2024-01-02", "value": 74.0},
                {"date": "2024-01-01", "value": null}
            ])),
            true,
        );
        assert_eq!(quote.price, Some(74.0));
        assert!(quote.change.is_none());
        assert!(quote.change_percent.is_none());
    }

    #[test]
    fn series_to_quote_zero_prev_value_yields_price_only() {
        let quote = series_to_quote(
            "WTI",
            wti_series(serde_json::json!([
                {"date": "2024-01-02", "value": 74.0},
                {"date": "2024-01-01", "value": 0.0}
            ])),
            true,
        );
        assert_eq!(quote.price, Some(74.0));
        assert!(quote.change.is_none(), "division by zero prev is avoided");
    }

    #[test]
    fn series_to_quote_empty_series_yields_no_values() {
        let quote = series_to_quote("WTI", wti_series(serde_json::json!([])), true);
        assert!(quote.price.is_none());
        assert!(quote.change.is_none());
    }
}
