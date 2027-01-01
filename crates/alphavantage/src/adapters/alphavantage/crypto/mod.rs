//! Cryptocurrency endpoints: exchange rates and crypto time series.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;

use super::build_client;
use super::models::*;

/// Helper to parse crypto time series responses.
fn parse_crypto_series(
    json: &serde_json::Value,
    symbol: &str,
    market: &str,
) -> Result<CryptoTimeSeriesDTO> {
    let meta = json.get("Meta Data");
    let last_refreshed = meta
        .and_then(|m| {
            m.get("6. Last Refreshed")
                .or_else(|| m.get("5. Last Refreshed"))
        })
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let series = json
        .as_object()
        .and_then(|obj| {
            obj.iter()
                .find(|(k, _)| k.starts_with("Time Series"))
                .map(|(_, v)| v)
        })
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            FinanceError::response_structure(
                "Time Series Crypto",
                "Missing crypto time series data",
            )
        })?;

    let market_lower = market.to_lowercase();
    let open_key = format!("1a. open ({market_lower})");
    let high_key = format!("2a. high ({market_lower})");
    let low_key = format!("3a. low ({market_lower})");
    let close_key = format!("4a. close ({market_lower})");

    let mut entries: Vec<CryptoEntryDTO> = series
        .iter()
        .filter_map(|(timestamp, values)| {
            // Try market-specific keys first, fall back to generic numbered keys
            let open = values
                .get(&open_key)
                .or_else(|| values.get("1. open"))
                .and_then(|v| v.as_str()?.parse().ok())?;
            let high = values
                .get(&high_key)
                .or_else(|| values.get("2. high"))
                .and_then(|v| v.as_str()?.parse().ok())?;
            let low = values
                .get(&low_key)
                .or_else(|| values.get("3. low"))
                .and_then(|v| v.as_str()?.parse().ok())?;
            let close = values
                .get(&close_key)
                .or_else(|| values.get("4. close"))
                .and_then(|v| v.as_str()?.parse().ok())?;
            let volume = values
                .get("5. volume")
                .and_then(|v| v.as_str()?.parse().ok());

            Some(CryptoEntryDTO {
                timestamp: timestamp.clone(),
                open,
                high,
                low,
                close,
                volume,
            })
        })
        .collect();

    entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));

    Ok(CryptoTimeSeriesDTO {
        symbol: symbol.to_string(),
        market: market.to_string(),
        last_refreshed,
        entries,
    })
}

/// Fetch daily cryptocurrency time series.
pub async fn crypto_daily(symbol: &str, market: &str) -> Result<CryptoTimeSeriesDTO> {
    let client = build_client()?;
    let json = client
        .get(
            "DIGITAL_CURRENCY_DAILY",
            &[("symbol", symbol), ("market", market)],
        )
        .await
        .map_err(|error| super::unknown_symbol(symbol, error))?;
    parse_crypto_series(&json, symbol, market)
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical CryptoQuote for a symbol/market pair.
pub async fn fetch_crypto_quote_response(
    symbol: &str,
    market: &str,
) -> Result<finance_query_base::models::crypto::CryptoQuote> {
    let series = crypto_daily(symbol, market).await?;
    Ok(series_to_quote(series))
}

/// Map a daily time series to the canonical [`CryptoQuote`](finance_query_base::models::crypto::CryptoQuote),
/// deriving 24h change from the two most recent entries.
///
/// `volume_24h` is `None`: the daily series reports volume only in the base asset.
fn series_to_quote(series: CryptoTimeSeriesDTO) -> finance_query_base::models::crypto::CryptoQuote {
    let (price, change, change_percent, high_24h, low_24h) = if series.entries.len() >= 2 {
        let latest = &series.entries[0];
        let prev = &series.entries[1];
        let chg = latest.close - prev.close;
        let pct = (prev.close != 0.0).then_some((chg / prev.close) * 100.0);
        (
            Some(latest.close),
            Some(chg),
            pct,
            Some(latest.high),
            Some(latest.low),
        )
    } else if series.entries.len() == 1 {
        let latest = &series.entries[0];
        (
            Some(latest.close),
            None,
            None,
            Some(latest.high),
            Some(latest.low),
        )
    } else {
        (None, None, None, None, None)
    };

    init!(finance_query_base::models::crypto::CryptoQuote {
        id: series.symbol.clone(),
        symbol: series.symbol.to_uppercase(),
        name: None,
        price,
        market_cap: None,
        volume_24h: None,
        change,
        change_percent,
        high_24h,
        low_24h,
        circulating_supply: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_unknown_crypto_symbol_is_symbol_not_found() {
        let (server, _mock) = super::super::invalid_api_call_server().await;
        let err = super::super::with_mock_server(
            &server.url(),
            fetch_crypto_quote_response("XQZQ", "USD"),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "XQZQ"),
            "{err:?}"
        );
    }

    fn series(entries: serde_json::Value) -> CryptoTimeSeriesDTO {
        serde_json::from_value(serde_json::json!({
            "symbol": "BTC",
            "market": "USD",
            "last_refreshed": "2024-01-15 00:00:00",
            "entries": entries
        }))
        .unwrap()
    }

    #[test]
    fn series_to_quote_derives_change_from_two_latest_entries() {
        let quote = series_to_quote(series(serde_json::json!([
            {"timestamp": "2024-01-15", "open": 42500.0, "high": 43500.0, "low": 41800.0, "close": 43200.0, "volume": 12345.67},
            {"timestamp": "2024-01-14", "open": 41800.0, "high": 42600.0, "low": 41500.0, "close": 42000.0, "volume": 11000.0}
        ])));

        assert_eq!(quote.id, "BTC");
        assert_eq!(quote.symbol, "BTC");
        assert_eq!(quote.price, Some(43200.0));
        assert_eq!(quote.change, Some(1200.0));
        let pct = quote.change_percent.unwrap();
        assert!((pct - (1200.0 / 42000.0 * 100.0)).abs() < 1e-9);
        assert_eq!(quote.high_24h, Some(43500.0));
        assert_eq!(quote.low_24h, Some(41800.0));
    }

    #[test]
    fn series_to_quote_uppercases_the_base_ticker() {
        let json = serde_json::json!({
            "Time Series (Digital Currency Daily)": {
                "2026-12-18": {
                    "1. open": "1.0", "2. high": "1.0", "3. low": "1.0", "4. close": "1.0"
                }
            }
        });
        let quote = series_to_quote(parse_crypto_series(&json, "btc", "usd").unwrap());
        assert_eq!(quote.id, "btc");
        assert_eq!(quote.symbol, "BTC");
    }

    #[test]
    fn series_to_quote_zero_prev_close_yields_no_percent() {
        let quote = series_to_quote(series(serde_json::json!([
            {"timestamp": "2024-01-15", "open": 1.0, "high": 1.0, "low": 1.0, "close": 5.0, "volume": 1.0},
            {"timestamp": "2024-01-14", "open": 0.0, "high": 0.0, "low": 0.0, "close": 0.0, "volume": 1.0}
        ])));
        assert_eq!(quote.change, Some(5.0));
        assert_eq!(quote.change_percent, None);
    }

    #[test]
    fn series_to_quote_single_entry_has_price_but_no_change() {
        let quote = series_to_quote(series(serde_json::json!([
            {"timestamp": "2024-01-15", "open": 42500.0, "high": 43500.0, "low": 41800.0, "close": 43200.0, "volume": 12345.67}
        ])));
        assert_eq!(quote.price, Some(43200.0));
        assert!(quote.change.is_none());
        assert!(quote.change_percent.is_none());
    }

    #[test]
    fn series_to_quote_empty_series_yields_no_values() {
        let quote = series_to_quote(series(serde_json::json!([])));
        assert_eq!(quote.id, "BTC");
        assert!(quote.price.is_none());
        assert!(quote.change.is_none());
        assert!(quote.volume_24h.is_none());
    }

    /// Mocked HTTP → `parse_crypto_series` → `series_to_quote`, covering the
    /// full `fetch_crypto_quote_response` pipeline without a network call.
    #[tokio::test]
    async fn test_crypto_daily_to_canonical_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "DIGITAL_CURRENCY_DAILY".into()),
                mockito::Matcher::UrlEncoded("symbol".into(), "BTC".into()),
                mockito::Matcher::UrlEncoded("market".into(), "EUR".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Meta Data": {
                        "1. Information": "Daily Prices and Volumes for Digital Currency",
                        "2. Digital Currency Code": "BTC",
                        "3. Digital Currency Name": "Bitcoin",
                        "4. Market Code": "EUR",
                        "5. Market Name": "Euro",
                        "6. Last Refreshed": "2026-12-18 00:00:00",
                        "7. Time Zone": "UTC"
                    },
                    "Time Series (Digital Currency Daily)": {
                        "2026-12-18": {
                            "1. open": "41732.23000000", "2. high": "42331.04000000",
                            "3. low": "41713.61000000", "4. close": "42253.84000000",
                            "5. volume": "10.61840395"
                        },
                        "2026-12-17": {
                            "1. open": "41226.38000000", "2. high": "43369.99000000",
                            "3. low": "41065.54000000", "4. close": "41735.69000000",
                            "5. volume": "367.47130537"
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get(
                "DIGITAL_CURRENCY_DAILY",
                &[("symbol", "BTC"), ("market", "EUR")],
            )
            .await
            .unwrap();

        let series = parse_crypto_series(&json, "BTC", "EUR").unwrap();
        assert_eq!(series.entries.len(), 2);
        assert_eq!(
            series.entries[0].timestamp, "2026-12-18",
            "sorted newest first"
        );

        let quote = series_to_quote(series);
        assert_eq!(quote.symbol, "BTC");
        assert_eq!(quote.price, Some(42253.84));
        assert_eq!(quote.high_24h, Some(42331.04));
        assert_eq!(
            quote.volume_24h, None,
            "the series volume is in BTC, not EUR"
        );
    }
}
