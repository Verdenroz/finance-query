//! Core stock time series endpoints: intraday, daily, weekly, monthly, quotes, search, market status.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::calendar::market::{CalendarDetail, MarketCalendarEntry};
use finance_query_base::models::quote::{FormattedValue, MarketState, Price, QuoteSummaryResponse};
use finance_query_base::support::common::percent::strip_percent;

use super::build_client;
use super::models::*;

mod chart;
mod series;
pub use chart::{fetch_chart_range_response, fetch_chart_response};
pub use series::{
    time_series_daily, time_series_intraday, time_series_monthly_adjusted,
    time_series_weekly_adjusted,
};

/// Fetch the latest price and volume for a single ticker.
pub async fn global_quote(symbol: &str) -> Result<GlobalQuoteDTO> {
    let client = build_client()?;
    let json = client.get("GLOBAL_QUOTE", &[("symbol", symbol)]).await?;

    let q = json.get("Global Quote").ok_or_else(|| {
        FinanceError::response_structure("Global Quote", "Missing Global Quote in response")
    })?;
    if q.as_object().is_some_and(|o| o.is_empty()) {
        return Err(FinanceError::symbol_not_found(
            symbol,
            "Alpha Vantage returned an empty Global Quote",
        )
        .with_provider(finance_query_base::Provider::AlphaVantage));
    }

    Ok(GlobalQuoteDTO {
        symbol: q
            .get("01. symbol")
            .and_then(|v| v.as_str())
            .unwrap_or(symbol)
            .to_string(),
        open: q.get("02. open").and_then(|v| v.as_str()?.parse().ok()),
        high: q.get("03. high").and_then(|v| v.as_str()?.parse().ok()),
        low: q.get("04. low").and_then(|v| v.as_str()?.parse().ok()),
        price: q.get("05. price").and_then(|v| v.as_str()?.parse().ok()),
        volume: q.get("06. volume").and_then(|v| v.as_str()?.parse().ok()),
        latest_trading_day: q
            .get("07. latest trading day")
            .and_then(|v| v.as_str())
            .map(String::from),
        previous_close: q
            .get("08. previous close")
            .and_then(|v| v.as_str()?.parse().ok()),
        change: q.get("09. change").and_then(|v| v.as_str()?.parse().ok()),
        change_percent: q
            .get("10. change percent")
            .and_then(|v| v.as_str())
            .map(String::from),
    })
}

/// Fetch realtime bulk quotes for up to 100 symbols.
///
/// # Arguments
///
/// * `symbols` - Comma-separated symbols or a slice (e.g., `"AAPL,MSFT,GOOG"`)
pub async fn realtime_bulk_quotes(symbols: &str) -> Result<Vec<BulkQuoteDTO>> {
    let client = build_client()?;
    let json = client
        .get("REALTIME_BULK_QUOTES", &[("symbol", symbols)])
        .await?;

    let data = json.get("data").and_then(|v| v.as_array()).ok_or_else(|| {
        FinanceError::response_structure("data", "Missing data array in bulk quotes response")
    })?;

    Ok(data.iter().filter_map(bulk_quote_from).collect())
}

/// Map one `REALTIME_BULK_QUOTES` row, whose numbers are all strings.
///
/// The last price is the row's `close`, and its `timestamp` (a
/// `YYYY-MM-DD HH:MM:SS.mmm` string) gives the trading day.
fn bulk_quote_from(item: &serde_json::Value) -> Option<BulkQuoteDTO> {
    let number = |key: &str| item.get(key).and_then(|v| v.as_str()?.parse().ok());
    Some(BulkQuoteDTO {
        symbol: item.get("symbol")?.as_str()?.to_string(),
        open: number("open"),
        high: number("high"),
        low: number("low"),
        price: number("close"),
        volume: number("volume"),
        latest_trading_day: item
            .get("timestamp")
            .and_then(|v| v.as_str()?.split_whitespace().next())
            .map(String::from),
        previous_close: number("previous_close"),
        change: number("change"),
        change_percent: item
            .get("change_percent")
            .and_then(|v| v.as_str())
            .map(String::from),
    })
}

/// Search for symbols matching the given keywords.
pub async fn symbol_search(keywords: &str) -> Result<Vec<SymbolMatchDTO>> {
    let client = build_client()?;
    let json = client
        .get("SYMBOL_SEARCH", &[("keywords", keywords)])
        .await?;

    let matches = json
        .get("bestMatches")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            FinanceError::response_structure(
                "bestMatches",
                "Missing bestMatches in search response",
            )
        })?;

    Ok(matches
        .iter()
        .filter_map(|m| {
            Some(SymbolMatchDTO {
                symbol: m.get("1. symbol")?.as_str()?.to_string(),
                name: m.get("2. name")?.as_str()?.to_string(),
                asset_type: m.get("3. type")?.as_str()?.to_string(),
                region: m.get("4. region")?.as_str()?.to_string(),
                market_open: m.get("5. marketOpen")?.as_str()?.to_string(),
                market_close: m.get("6. marketClose")?.as_str()?.to_string(),
                timezone: m.get("7. timezone")?.as_str()?.to_string(),
                currency: m.get("8. currency")?.as_str()?.to_string(),
                match_score: m.get("9. matchScore")?.as_str()?.parse().ok()?,
            })
        })
        .collect())
}

/// Convert one market status DTO into a canonical calendar entry.
///
/// Reuses [`CalendarDetail::MarketHoliday`]: the closest existing shape for
/// "is this exchange open right now", rather than adding a bespoke variant
/// for a single provider's live-status snapshot. `name` carries the
/// region/market-type label Alpha Vantage reports since the entry has no
/// dedicated fields for them; `symbol`/`date` are `None` since this is a
/// live status snapshot rather than a dated event.
fn market_status_to_canonical(m: MarketStatusDTO) -> MarketCalendarEntry {
    fn non_empty(s: String) -> Option<String> {
        if s.is_empty() { None } else { Some(s) }
    }

    MarketCalendarEntry::new(
        None,
        None,
        init!(<CalendarDetail>::MarketHoliday {
            name: Some(format!("{} ({})", m.region, m.market_type)),
            exchange: non_empty(m.primary_exchanges),
            status: None,
            market_state: non_empty(m.current_status).map(|s| {
                if s.eq_ignore_ascii_case("open") {
                    MarketState::Regular
                } else {
                    s.parse().unwrap_or_default()
                }
            }),
            open: non_empty(m.local_open),
            close: non_empty(m.local_close),
        }),
    )
}

/// Fetch the current market status of every major global exchange as
/// canonical calendar entries.
pub async fn fetch_market_status_response() -> Result<Vec<MarketCalendarEntry>> {
    Ok(market_status()
        .await?
        .into_iter()
        .map(market_status_to_canonical)
        .collect())
}

/// Fetch the current market status of major global exchanges.
pub async fn market_status() -> Result<Vec<MarketStatusDTO>> {
    let client = build_client()?;
    let json = client.get("MARKET_STATUS", &[]).await?;

    let markets = json
        .get("markets")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            FinanceError::response_structure("markets", "Missing markets array in response")
        })?;

    Ok(markets
        .iter()
        .filter_map(|m| {
            Some(MarketStatusDTO {
                market_type: m.get("market_type")?.as_str()?.to_string(),
                region: m.get("region")?.as_str()?.to_string(),
                primary_exchanges: m.get("primary_exchanges")?.as_str()?.to_string(),
                local_open: m.get("local_open")?.as_str()?.to_string(),
                local_close: m.get("local_close")?.as_str()?.to_string(),
                current_status: m.get("current_status")?.as_str()?.to_string(),
                notes: m
                    .get("notes")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect())
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical QuoteSummaryResponse from a stock symbol.
pub async fn fetch_quote_response(symbol: &str) -> Result<QuoteSummaryResponse> {
    let gq = global_quote(symbol).await?;
    let price = init!(Price {
        regular_market_price: gq.price.map(FormattedValue::new),
        regular_market_change: gq.change.map(FormattedValue::new),
        regular_market_change_percent: gq
            .change_percent
            .as_deref()
            .and_then(strip_percent)
            .map(FormattedValue::new),
        regular_market_volume: gq.volume.map(FormattedValue::new),
        regular_market_previous_close: gq.previous_close.map(FormattedValue::new),
        regular_market_open: gq.open.map(FormattedValue::new),
        regular_market_day_high: gq.high.map(FormattedValue::new),
        regular_market_day_low: gq.low.map(FormattedValue::new),
        ..Default::default()
    });
    Ok(init!(QuoteSummaryResponse {
        symbol: symbol.to_string(),
        price: Some(Box::new(price)),
        ..Default::default()
    }))
}

/// Build a canonical quote response from one bulk-quote entry.
fn bulk_quote_to_canonical(q: &BulkQuoteDTO) -> QuoteSummaryResponse {
    let raw = |v: Option<f64>| v.map(FormattedValue::new);
    let price = init!(Price {
        regular_market_price: raw(q.price),
        regular_market_change: raw(q.change),
        regular_market_change_percent: raw(q.change_percent.as_deref().and_then(strip_percent)),
        regular_market_volume: q.volume.map(FormattedValue::new),
        regular_market_previous_close: raw(q.previous_close),
        regular_market_open: raw(q.open),
        regular_market_day_high: raw(q.high),
        regular_market_day_low: raw(q.low),
        ..Default::default()
    });
    init!(QuoteSummaryResponse {
        symbol: q.symbol.clone(),
        price: Some(Box::new(price)),
        ..Default::default()
    })
}

/// Most symbols `REALTIME_BULK_QUOTES` takes in one request.
const BULK_QUOTE_LIMIT: usize = 100;

/// Fetch canonical quote summaries for many symbols, 100 per request.
///
/// Alpha Vantage's `REALTIME_BULK_QUOTES` takes up to 100 comma-separated
/// symbols, so a batch costs one request per 100 symbols instead of one per
/// symbol, which matters on the 25 req/day free tier. Note this endpoint is
/// premium-only; on a free key it errors and `ProviderSet` falls back to
/// per-symbol fetches.
pub async fn fetch_quotes_batch_response(
    symbols: &[&str],
) -> Result<Vec<(String, QuoteSummaryResponse)>> {
    let mut quotes = Vec::with_capacity(symbols.len());
    for chunk in symbols.chunks(BULK_QUOTE_LIMIT) {
        let rows = realtime_bulk_quotes(&chunk.join(",")).await?;
        quotes.extend(
            rows.iter()
                .map(|q| (q.symbol.clone(), bulk_quote_to_canonical(q))),
        );
    }
    Ok(quotes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bulk_quote_row_takes_its_price_from_close() {
        let row = serde_json::json!({
            "symbol": "MSFT",
            "timestamp": "2024-10-18 19:59:55.291",
            "open": "417.61",
            "high": "419.649",
            "low": "416.2601",
            "close": "418.16",
            "volume": "17145307",
            "previous_close": "416.72",
            "change": "1.44",
            "change_percent": "0.3456",
            "extended_hours_quote": "418.1",
            "extended_hours_change": "-0.06",
            "extended_hours_change_percent": "-0.01435"
        });
        let quote = bulk_quote_from(&row).unwrap();
        assert_eq!(quote.price, Some(418.16));
        assert_eq!(quote.latest_trading_day.as_deref(), Some("2024-10-18"));
        assert_eq!(quote.previous_close, Some(416.72));

        let price = bulk_quote_to_canonical(&quote).price.unwrap();
        assert_eq!(price.regular_market_price.and_then(|v| v.raw), Some(418.16));
        assert_eq!(
            price.regular_market_change_percent.and_then(|v| v.raw),
            Some(0.3456)
        );
    }

    #[test]
    fn market_status_maps_region_and_type_into_name() {
        let dto = MarketStatusDTO {
            market_type: "Equity".to_string(),
            region: "United States".to_string(),
            primary_exchanges: "NASDAQ, NYSE".to_string(),
            local_open: "09:30".to_string(),
            local_close: "16:00".to_string(),
            current_status: "open".to_string(),
            notes: String::new(),
        };
        let entry = market_status_to_canonical(dto);
        assert!(entry.symbol.is_none());
        assert!(entry.date.is_none());
        match entry.detail {
            CalendarDetail::MarketHoliday {
                name,
                exchange,
                status,
                market_state,
                open,
                close,
                ..
            } => {
                assert_eq!(name.as_deref(), Some("United States (Equity)"));
                assert_eq!(exchange.as_deref(), Some("NASDAQ, NYSE"));
                assert_eq!(status, None);
                assert_eq!(market_state, Some(MarketState::Regular));
                assert_eq!(open.as_deref(), Some("09:30"));
                assert_eq!(close.as_deref(), Some("16:00"));
            }
            _ => panic!("expected MarketHoliday detail"),
        }
    }

    #[test]
    fn market_status_empty_open_close_become_none() {
        let dto = MarketStatusDTO {
            market_type: "Forex".to_string(),
            region: "Global".to_string(),
            primary_exchanges: String::new(),
            local_open: String::new(),
            local_close: String::new(),
            current_status: "closed".to_string(),
            notes: String::new(),
        };
        let entry = market_status_to_canonical(dto);
        match entry.detail {
            CalendarDetail::MarketHoliday {
                exchange,
                open,
                close,
                ..
            } => {
                assert!(exchange.is_none());
                assert!(open.is_none());
                assert!(close.is_none());
            }
            _ => panic!("expected MarketHoliday detail"),
        }
    }

    #[tokio::test]
    async fn test_global_quote_mock() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "GLOBAL_QUOTE".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Global Quote": {
                        "01. symbol": "AAPL",
                        "02. open": "185.0900",
                        "03. high": "187.0100",
                        "04. low": "184.3500",
                        "05. price": "186.1900",
                        "06. volume": "65076600",
                        "07. latest trading day": "2024-01-15",
                        "08. previous close": "185.5900",
                        "09. change": "0.6000",
                        "10. change percent": "0.3233%"
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get("GLOBAL_QUOTE", &[("symbol", "AAPL")])
            .await
            .unwrap();

        let q = json.get("Global Quote").unwrap();
        assert_eq!(q.get("01. symbol").unwrap().as_str().unwrap(), "AAPL");
        assert_eq!(q.get("05. price").unwrap().as_str().unwrap(), "186.1900");
        mock.assert_async().await;
    }

    async fn global_quote_mock(server: &mut mockito::Server, body: &str) -> mockito::Mock {
        server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "GLOBAL_QUOTE".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create_async()
            .await
    }

    #[tokio::test]
    async fn quote_maps_the_global_quote_fields() {
        let mut server = mockito::Server::new_async().await;
        let _mock = global_quote_mock(
            &mut server,
            r#"{
                "Global Quote": {
                    "01. symbol": "IBM",
                    "02. open": "275.0000",
                    "03. high": "276.6700",
                    "04. low": "270.0100",
                    "05. price": "270.7500",
                    "06. volume": "4958708",
                    "07. latest trading day": "2026-12-14",
                    "08. previous close": "275.3000",
                    "09. change": "-4.5500",
                    "10. change percent": "-1.6527%"
                }
            }"#,
        )
        .await;

        let quote = super::super::with_mock_server(&server.url(), fetch_quote_response("IBM"))
            .await
            .unwrap();
        let price = quote.price.unwrap();
        assert_eq!(price.regular_market_price.unwrap().raw, Some(270.75));
        assert_eq!(
            price.regular_market_change_percent.unwrap().raw,
            Some(-1.6527)
        );
    }

    #[tokio::test]
    async fn quote_fields_the_response_lacks_stay_unset() {
        let mut server = mockito::Server::new_async().await;
        let _mock = global_quote_mock(
            &mut server,
            r#"{"Global Quote": {"01. symbol": "IBM", "05. price": "270.7500"}}"#,
        )
        .await;

        let quote = super::super::with_mock_server(&server.url(), fetch_quote_response("IBM"))
            .await
            .unwrap();
        let price = quote.price.unwrap();
        assert_eq!(price.regular_market_price.unwrap().raw, Some(270.75));
        assert!(price.regular_market_open.is_none());
        assert!(price.regular_market_volume.is_none());
        assert!(price.regular_market_change_percent.is_none());
    }

    #[tokio::test]
    async fn an_empty_global_quote_is_symbol_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _mock = global_quote_mock(&mut server, r#"{"Global Quote": {}}"#).await;

        let err = super::super::with_mock_server(&server.url(), fetch_quote_response("NOPE"))
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::SymbolNotFound { .. }), "{err}");
    }

    #[tokio::test]
    async fn test_symbol_search_mock() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "SYMBOL_SEARCH".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "bestMatches": [{
                        "1. symbol": "AAPL",
                        "2. name": "Apple Inc",
                        "3. type": "Equity",
                        "4. region": "United States",
                        "5. marketOpen": "09:30",
                        "6. marketClose": "16:00",
                        "7. timezone": "UTC-04",
                        "8. currency": "USD",
                        "9. matchScore": "1.0000"
                    }]
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get("SYMBOL_SEARCH", &[("keywords", "apple")])
            .await
            .unwrap();

        let matches = json.get("bestMatches").unwrap().as_array().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(
            matches[0].get("1. symbol").unwrap().as_str().unwrap(),
            "AAPL"
        );
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn test_rate_limit_json_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Note": "Thank you for using Alpha Vantage! Our standard API call frequency is 25 calls per day."
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get("GLOBAL_QUOTE", &[("symbol", "AAPL")]).await;
        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::RateLimited { .. })
        ));
    }

    #[tokio::test]
    async fn test_error_message_response() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Error Message": "Invalid API call. Please retry or visit the documentation."
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get("INVALID_FUNC", &[]).await;
        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::InvalidParameter { .. })
        ));
    }

    #[tokio::test]
    async fn test_http_401_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(401)
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get("GLOBAL_QUOTE", &[("symbol", "AAPL")]).await;
        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::AuthenticationFailed { .. })
        ));
    }

    #[tokio::test]
    async fn test_information_field_premium_endpoint_includes_message() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"Information": "Thank you for using Alpha Vantage! This is a premium endpoint."}"#)
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get("OVERVIEW", &[("symbol", "AAPL")]).await;

        let err = result
            .expect_err("expected an error from a 200 OK with non-rate-limit Information field");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("premium endpoint"),
            "expected error to include AV info text, got: {msg}"
        );
    }

    #[tokio::test]
    async fn a_batch_over_100_symbols_quotes_every_symbol() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "REALTIME_BULK_QUOTES".into(),
            ))
            .with_status(200)
            .with_body_from_request(|req| {
                let query = req
                    .path_and_query()
                    .split_once('?')
                    .map(|(_, q)| q.to_string())
                    .unwrap_or_default();
                let symbols = query
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("symbol="))
                    .unwrap_or("")
                    .replace("%2C", ",");
                let data: Vec<_> = symbols
                    .split(',')
                    .take(100)
                    .map(|s| serde_json::json!({ "symbol": s, "close": "1.0" }))
                    .collect();
                serde_json::json!({ "endpoint": "Realtime Bulk Quotes", "data": data })
                    .to_string()
                    .into()
            })
            .create_async()
            .await;
        let symbols: Vec<String> = (0..150).map(|i| format!("S{i}")).collect();
        let refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
        let quotes =
            super::super::with_mock_server(&server.url(), fetch_quotes_batch_response(&refs))
                .await
                .unwrap();
        assert_eq!(quotes.len(), 150);
    }
}
