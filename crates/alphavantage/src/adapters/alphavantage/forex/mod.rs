//! Forex (foreign exchange) endpoints: exchange rates and FX time series.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;

use super::build_client;
use super::models::*;

/// Fetch the real-time exchange rate between two currencies.
pub async fn exchange_rate(from_currency: &str, to_currency: &str) -> Result<ExchangeRateDTO> {
    let client = build_client()?;
    let json = client
        .get(
            "CURRENCY_EXCHANGE_RATE",
            &[
                ("from_currency", from_currency),
                ("to_currency", to_currency),
            ],
        )
        .await
        .map_err(|error| super::unknown_symbol(&format!("{from_currency}{to_currency}"), error))?;
    parse_exchange_rate(&json, from_currency, to_currency)
}

/// Parse a `CURRENCY_EXCHANGE_RATE` response into an [`ExchangeRateDTO`].
fn parse_exchange_rate(
    json: &serde_json::Value,
    from_currency: &str,
    to_currency: &str,
) -> Result<ExchangeRateDTO> {
    let rate = json.get("Realtime Currency Exchange Rate").ok_or_else(|| {
        FinanceError::response_structure(
            "Realtime Currency Exchange Rate",
            "Missing exchange rate data in response",
        )
    })?;

    Ok(ExchangeRateDTO {
        from_currency_code: rate
            .get("1. From_Currency Code")
            .and_then(|v| v.as_str())
            .unwrap_or(from_currency)
            .to_string(),
        from_currency_name: rate
            .get("2. From_Currency Name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        to_currency_code: rate
            .get("3. To_Currency Code")
            .and_then(|v| v.as_str())
            .unwrap_or(to_currency)
            .to_string(),
        to_currency_name: rate
            .get("4. To_Currency Name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        exchange_rate: rate
            .get("5. Exchange Rate")
            .and_then(|v| v.as_str()?.parse().ok()),
        last_refreshed: rate
            .get("6. Last Refreshed")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        bid_price: rate
            .get("8. Bid Price")
            .and_then(|v| v.as_str()?.parse().ok()),
        ask_price: rate
            .get("9. Ask Price")
            .and_then(|v| v.as_str()?.parse().ok()),
    })
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical ForexQuote for a currency pair.
pub async fn fetch_forex_quote_response(
    from: &str,
    to: &str,
) -> Result<finance_query_base::models::forex::ForexQuote> {
    let rate = exchange_rate(from, to).await?;
    Ok(rate_to_canonical(rate))
}

/// Map an exchange-rate DTO to the canonical [`ForexQuote`](finance_query_base::models::forex::ForexQuote);
/// `price` is the bid-ask midpoint, or the exchange rate without both sides.
fn rate_to_canonical(rate: ExchangeRateDTO) -> finance_query_base::models::forex::ForexQuote {
    let timestamp = parse_av_datetime(&rate.last_refreshed);
    let symbol = format!(
        "{}{}",
        rate.from_currency_code.to_uppercase(),
        rate.to_currency_code.to_uppercase()
    );
    init!(finance_query_base::models::forex::ForexQuote {
        symbol,
        base_currency: Some(rate.from_currency_code),
        quote_currency: Some(rate.to_currency_code),
        bid: rate.bid_price,
        ask: rate.ask_price,
        price: match (rate.bid_price, rate.ask_price) {
            (Some(bid), Some(ask)) => Some((bid + ask) / 2.0),
            _ => rate.exchange_rate,
        },
        change: None,
        change_percent: None,
        timestamp,
    })
}

/// Parse an Alpha Vantage datetime string (e.g. "2024-01-15 14:30:00") to a Unix timestamp.
fn parse_av_datetime(dt_str: &str) -> Option<i64> {
    if dt_str.is_empty() {
        return None;
    }
    chrono::NaiveDateTime::parse_from_str(dt_str, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|dt| dt.and_utc().timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_unknown_currency_pair_is_symbol_not_found() {
        let (server, _mock) = super::super::invalid_api_call_server().await;
        let err =
            super::super::with_mock_server(&server.url(), fetch_forex_quote_response("XQZ", "JPY"))
                .await
                .unwrap_err();
        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "XQZJPY"),
            "{err:?}"
        );
    }

    #[test]
    fn rate_to_canonical_maps_bid_ask_and_uppercases_symbol() {
        let rate: ExchangeRateDTO = serde_json::from_value(serde_json::json!({
            "from_currency_code": "eur",
            "from_currency_name": "Euro",
            "to_currency_code": "usd",
            "to_currency_name": "United States Dollar",
            "exchange_rate": 1.1051,
            "last_refreshed": "2024-01-15 14:30:00",
            "bid_price": 1.1050,
            "ask_price": 1.1052
        }))
        .unwrap();

        let quote = rate_to_canonical(rate);
        assert_eq!(quote.symbol, "EURUSD");
        assert_eq!(quote.base_currency.as_deref(), Some("eur"));
        assert_eq!(quote.quote_currency.as_deref(), Some("usd"));
        assert_eq!(quote.bid, Some(1.1050));
        assert_eq!(quote.ask, Some(1.1052));
        assert!(
            (quote.price.unwrap() - 1.1051).abs() < 1e-12,
            "price is the midpoint"
        );
        // 2024-01-15T14:30:00Z.
        assert_eq!(quote.timestamp, Some(1_705_329_000));
    }

    #[test]
    fn rate_to_canonical_unparseable_datetime_yields_no_timestamp() {
        let rate: ExchangeRateDTO = serde_json::from_value(serde_json::json!({
            "from_currency_code": "EUR",
            "from_currency_name": "Euro",
            "to_currency_code": "USD",
            "to_currency_name": "United States Dollar",
            "exchange_rate": 1.1051,
            "last_refreshed": "not-a-datetime",
            "bid_price": 1.1050,
            "ask_price": 1.1052
        }))
        .unwrap();
        assert_eq!(rate_to_canonical(rate).timestamp, None);
    }

    #[test]
    fn parse_av_datetime_handles_valid_empty_and_garbage() {
        assert_eq!(
            parse_av_datetime("2024-01-15 14:30:00"),
            Some(1_705_329_000)
        );
        assert_eq!(parse_av_datetime(""), None);
        assert_eq!(parse_av_datetime("2024-01-15"), None);
    }

    #[test]
    fn missing_bid_and_ask_stay_none() {
        let json = serde_json::json!({
            "Realtime Currency Exchange Rate": {
                "1. From_Currency Code": "USD",
                "2. From_Currency Name": "United States Dollar",
                "3. To_Currency Code": "JPY",
                "4. To_Currency Name": "Japanese Yen",
                "5. Exchange Rate": "161.80913959",
                "6. Last Refreshed": "2026-12-15 01:52:37",
                "7. Time Zone": "UTC"
            }
        });
        let quote = rate_to_canonical(parse_exchange_rate(&json, "USD", "JPY").unwrap());
        assert_eq!(quote.bid, None);
        assert_eq!(quote.ask, None);
        assert_eq!(quote.price, Some(161.80913959));
    }

    #[test]
    fn parse_exchange_rate_missing_block_errors() {
        let err = parse_exchange_rate(&serde_json::json!({}), "EUR", "USD").unwrap_err();
        assert!(matches!(
            err,
            finance_query_base::error::FinanceError::ResponseStructure { .. }
        ));
    }

    #[tokio::test]
    async fn an_unknown_currency_is_symbol_not_found_for_the_pair() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"Error Message": "Invalid API call. Please retry or visit the documentation (https://www.alphavantage.co/documentation/) for CURRENCY_EXCHANGE_RATE."}"#)
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let err = client
            .get(
                "CURRENCY_EXCHANGE_RATE",
                &[("from_currency", "ABC"), ("to_currency", "USD")],
            )
            .await
            .unwrap_err();

        assert!(
            matches!(&err, finance_query_base::error::FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "ABCUSD"),
            "{err:?}"
        );
    }

    /// Mocked HTTP → `parse_exchange_rate` → `rate_to_canonical`, covering the
    /// full `fetch_forex_quote_response` pipeline without a network call.
    #[tokio::test]
    async fn test_exchange_rate_to_canonical_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "CURRENCY_EXCHANGE_RATE".into()),
                mockito::Matcher::UrlEncoded("from_currency".into(), "EUR".into()),
                mockito::Matcher::UrlEncoded("to_currency".into(), "USD".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Realtime Currency Exchange Rate": {
                        "1. From_Currency Code": "EUR",
                        "2. From_Currency Name": "Euro",
                        "3. To_Currency Code": "USD",
                        "4. To_Currency Name": "United States Dollar",
                        "5. Exchange Rate": "1.10510000",
                        "6. Last Refreshed": "2024-01-15 14:30:00",
                        "7. Time Zone": "UTC",
                        "8. Bid Price": "1.10500000",
                        "9. Ask Price": "1.10520000"
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get(
                "CURRENCY_EXCHANGE_RATE",
                &[("from_currency", "EUR"), ("to_currency", "USD")],
            )
            .await
            .unwrap();

        let rate = parse_exchange_rate(&json, "EUR", "USD").unwrap();
        assert_eq!(rate.from_currency_code, "EUR");
        assert_eq!(rate.exchange_rate, Some(1.1051));

        let quote = rate_to_canonical(rate);
        assert_eq!(quote.symbol, "EURUSD");
        assert_eq!(quote.bid, Some(1.1050));
        assert_eq!(quote.ask, Some(1.1052));
        assert!((quote.price.unwrap() - 1.1051).abs() < 1e-12);
        assert_eq!(quote.timestamp, Some(1_705_329_000));
    }
}
