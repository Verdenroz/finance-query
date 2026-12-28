//! Kraken public market data: keyless crypto, reachable from the US.
//!
//! Requires the `kraken` feature flag.
//!
//! The US-accessible complement to the Binance adapter: `api.kraken.com`'s
//! public endpoints need no key and impose no geo-block, so a
//! `Fetch::Sequential` chain of the two gives `CRYPTO` a fallback that works
//! everywhere.
//!
//! Serves `CRYPTO` (24-hour ticker) and `CHART` (OHLC candles).
//!
//! # Kraken's own conventions
//!
//! Bitcoin is `XBT`, Dogecoin is `XDG`, and older pairs carry `X`/`Z` asset
//! class prefixes (`XXBTZUSD`). All of that is translated in
//! [`symbols`], so callers pass normal tickers.

pub(crate) mod chart;
pub(crate) mod client;
pub(crate) mod crypto;
pub(crate) mod models;
pub(crate) mod symbols;

use std::time::Duration;

use client::KrakenClient;
use finance_query_base::error::Result;
use finance_query_base::support::singleton::keyless_limiter;

/// Self-imposed pacing. Kraken's public counter allows roughly one call per
/// second sustained for unauthenticated clients.
const KRAKEN_RATE_PER_SEC: f64 = 1.0;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

keyless_limiter!(rate = KRAKEN_RATE_PER_SEC);

/// Build a client against the live API, reusing the shared token bucket.
fn client() -> Result<KrakenClient> {
    KrakenClient::new(DEFAULT_TIMEOUT, shared_limiter(), client::KRAKEN_BASE)
}

pub(crate) use chart::{fetch_chart_range_response, fetch_chart_response};
pub(crate) use crypto::fetch_crypto_quote_response;

#[cfg(test)]
mod tests {
    use super::chart::{exceeds_cap, interval_minutes, to_candles};
    use super::crypto::to_quote;
    use super::models::KrakenCandle;
    use super::*;
    use finance_query_base::Interval;
    use finance_query_base::error::FinanceError;
    use finance_query_base::support::rate_limiter::RateLimiter;
    use std::sync::Arc;

    fn test_client(base_url: &str) -> KrakenClient {
        KrakenClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    fn ticker_payload() -> String {
        // Verbatim shape from api.kraken.com, including the legacy pair key.
        serde_json::json!({
            "error": [],
            "result": {
                "XXBTZUSD": {
                    "a": ["63243.80000", "1", "1.000"],
                    "b": ["63243.70000", "1", "1.000"],
                    "c": ["63243.80000", "0.00092800"],
                    "v": ["55.74378179", "810.57235439"],
                    "p": ["63264.56913", "63240.68062"],
                    "t": [2105, 37019],
                    "l": ["63150.00000", "62759.30000"],
                    "h": ["63513.40000", "63712.10000"],
                    "o": "63500.00000"
                }
            }
        })
        .to_string()
    }

    fn ohlc_payload() -> String {
        serde_json::json!({
            "error": [],
            "result": {
                "XXBTZUSD": [
                    [1723507200, "59359.5", "61555.0", "58441.2", "60600.0", "60028.1",
                     "2442.99193825", 32890],
                    [1723593600, "60600.1", "61773.4", "58500.0", "58693.6", "60047.6",
                     "2297.26406239", 28085]
                ],
                "last": 1723593600_i64
            }
        })
        .to_string()
    }

    #[test]
    fn intervals_map_to_kraken_minutes() {
        assert_eq!(interval_minutes(Interval::OneMinute), Some(1));
        assert_eq!(interval_minutes(Interval::ThirtyMinutes), Some(30));
        assert_eq!(interval_minutes(Interval::OneHour), Some(60));
        assert_eq!(interval_minutes(Interval::OneDay), Some(1_440));
        assert_eq!(interval_minutes(Interval::OneWeek), Some(10_080));
    }

    #[test]
    fn kraken_rejects_intervals_outside_its_fixed_bucket_set() {
        assert_eq!(interval_minutes(Interval::TwoMinutes), None);
        assert_eq!(interval_minutes(Interval::NinetyMinutes), None);
        assert_eq!(interval_minutes(Interval::FiveDays), None);
        assert_eq!(interval_minutes(Interval::OneMonth), None);
        assert_eq!(interval_minutes(Interval::ThreeMonths), None);
    }

    #[test]
    fn a_range_past_the_candle_cap_is_flagged() {
        let day = 86_400;
        assert!(!exceeds_cap(365 * day, Interval::OneDay));
        assert!(!exceeds_cap(30 * day, Interval::OneHour));
        assert!(exceeds_cap(365 * day, Interval::OneHour));
        assert!(exceeds_cap(5 * day, Interval::FiveMinutes));
    }

    #[test]
    fn candles_keep_kraken_second_timestamps() {
        let candles = to_candles(vec![KrakenCandle {
            time: 1_723_507_200,
            open: 59359.5,
            high: 61555.0,
            low: 58441.2,
            close: 60600.0,
            volume: 2442.99,
        }]);
        assert_eq!(candles[0].timestamp, 1_723_507_200);
        assert_eq!(candles[0].close, 60600.0);
        assert_eq!(candles[0].adj_close, Some(60600.0));
        assert_eq!(
            candles[0].provider_id,
            Some(finance_query_base::Provider::Kraken)
        );
    }

    #[tokio::test]
    async fn ticker_maps_to_a_canonical_quote_using_rolling_24h_fields() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/Ticker")
            .match_query(mockito::Matcher::UrlEncoded("pair".into(), "XBTUSD".into()))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(ticker_payload())
            .create_async()
            .await;

        let raw = test_client(&server.url()).ticker("XBTUSD").await.unwrap();
        let quote = to_quote("bitcoin", "BTC", &raw);

        assert_eq!(quote.id, "bitcoin");
        assert_eq!(quote.symbol, "BTC");
        assert_eq!(quote.name.as_deref(), Some("Bitcoin"));
        assert_eq!(quote.price, Some(63243.8));
        // Index 1 of each packed array is the rolling 24-hour figure, not today's.
        assert_eq!(quote.volume_24h, Some(810.57235439 * 63240.68062));
        assert_eq!(quote.high_24h, Some(63712.1));
        assert_eq!(quote.low_24h, Some(62759.3));
        // Change is against today's open, the only reference Kraken publishes.
        assert_eq!(quote.change, Some(63243.8 - 63500.0));
        assert_eq!(quote.market_cap, None);
    }

    #[test]
    fn volume_is_converted_to_the_quote_currency_with_the_24h_vwap() {
        let envelope: super::models::KrakenEnvelope<super::models::TickerResult> =
            serde_json::from_str(include_str!(
                "../../../tests/fixtures/kraken/ticker_xbtusd.json"
            ))
            .unwrap();
        let raw = envelope.result.unwrap().into_values().next().unwrap();
        let quote = to_quote("bitcoin", "BTC", &raw);
        let volume = quote.volume_24h.unwrap();
        assert!(
            (volume - 5701.46442003 * 46387.86093).abs() < 1e-3,
            "{volume}"
        );
    }

    #[tokio::test]
    async fn a_hyphenated_coin_id_quotes_its_pair() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/Ticker")
            .match_query(mockito::Matcher::UrlEncoded(
                "pair".into(),
                "AVAXUSD".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(include_str!(
                "../../../tests/fixtures/kraken/ticker_avaxusd.json"
            ))
            .create_async()
            .await;

        let pair = symbols::pair("avalanche-2", "usd").unwrap();
        let raw = test_client(&server.url()).ticker(&pair).await.unwrap();
        let quote = to_quote("avalanche-2", "AVAX", &raw);
        assert_eq!(quote.name.as_deref(), Some("Avalanche"));
        assert_eq!(quote.price, Some(5.509));
    }

    #[tokio::test]
    async fn an_unmappable_coin_id_is_not_supported() {
        let err = fetch_crypto_quote_response("usd-coin", "usd")
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err:?}");
    }

    #[tokio::test]
    async fn a_range_older_than_the_candle_cap_is_not_supported() {
        let now = chrono::Utc::now().timestamp();
        let two_years_ago = now - 2 * 365 * 86_400;
        let err = fetch_chart_range_response("BTC-USD", Interval::OneDay, two_years_ago, now)
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err}");
    }

    #[test]
    fn an_unrecognised_coin_has_no_name() {
        let envelope: super::models::KrakenEnvelope<super::models::TickerResult> =
            serde_json::from_str(&ticker_payload()).unwrap();
        let raw = envelope.result.unwrap().into_values().next().unwrap();
        let quote = to_quote("wif", "WIF", &raw);
        assert_eq!(quote.symbol, "WIF");
        assert_eq!(quote.name, None);
    }

    #[tokio::test]
    async fn ohlc_candles_are_read_past_the_last_cursor() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/OHLC")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(ohlc_payload())
            .create_async()
            .await;

        // The result map holds the candles *and* an integer "last" cursor;
        // typing it as one map of candle arrays would fail to parse.
        let candles = test_client(&server.url())
            .ohlc("XBTUSD", 1440, 0)
            .await
            .unwrap();
        assert_eq!(candles.len(), 2);
        assert_eq!(candles[0].time, 1_723_507_200);
        assert_eq!(candles[1].close, 58693.6);
    }

    #[tokio::test]
    async fn unknown_pair_maps_to_symbol_not_found_despite_http_200() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/Ticker")
            .match_query(mockito::Matcher::Any)
            // Kraken reports errors with a 200 and a populated `error` array.
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "error": ["EQuery:Unknown asset pair"] }).to_string())
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ticker("NOTAPAIR")
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::SymbolNotFound { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn other_api_errors_carry_krakens_own_text() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/Ticker")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "error": ["EGeneral:Invalid arguments"] }).to_string())
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ticker("XBTUSD")
            .await
            .unwrap_err();
        match err {
            FinanceError::Provider { context: msg, .. } => {
                assert!(msg.contains("EGeneral:Invalid arguments"), "got {msg}")
            }
            other => panic!("expected Provider, got {other:?}"),
        }
    }

    async fn error_for(kraken_error: &str) -> FinanceError {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/Ticker")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "error": [kraken_error] }).to_string())
            .create_async()
            .await;
        test_client(&server.url())
            .ticker("XBTUSD")
            .await
            .unwrap_err()
    }

    #[tokio::test]
    async fn throttling_errors_are_rate_limited() {
        for text in ["EService:Throttled", "EGeneral:Too many requests"] {
            let err = error_for(text).await;
            assert!(
                matches!(err, FinanceError::RateLimited { .. }),
                "{text}: {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn an_unavailable_or_busy_service_is_a_retriable_server_error() {
        for text in ["EService:Unavailable", "EService:Busy"] {
            let err = error_for(text).await;
            assert!(
                matches!(err, FinanceError::Server { .. }),
                "{text}: {err:?}"
            );
            assert!(err.is_retriable(), "{text}");
            assert!(err.to_string().contains(text), "{err}");
        }
    }

    #[tokio::test]
    async fn http_error_maps_to_external_api_error() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/Ticker")
            .match_query(mockito::Matcher::Any)
            .with_status(520)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ticker("XBTUSD")
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::ExternalApi { status: 520, .. }),
            "{err:?}"
        );
    }

    #[test]
    fn a_repeated_open_candle_keeps_its_latest_values() {
        let raw: Vec<KrakenCandle> = serde_json::from_value(serde_json::json!([
            [
                1798326000, "49100.0", "49300.0", "49050.0", "49298.1", "49200.0", "31.5", 1500
            ],
            [
                1798329600,
                "49298.1",
                "49419.7",
                "49261.3",
                "49401.0",
                "49333.3",
                "26.22082190",
                1700
            ],
            [
                1798329600,
                "49298.1",
                "49450.2",
                "49261.3",
                "49440.5",
                "49350.1",
                "27.90000000",
                1760
            ]
        ]))
        .unwrap();

        let candles = to_candles(raw);

        assert_eq!(candles.len(), 2);
        assert_eq!(candles[1].close, 49440.5);
    }
}
