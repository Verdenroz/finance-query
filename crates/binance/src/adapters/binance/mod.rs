//! Binance public market data: keyless exchange-grade crypto.
//!
//! Requires the `binance` feature flag.
//!
//! Talks to `data-api.binance.vision`, the market-data-only host: same public
//! endpoints as `api.binance.com`, but no account or trading routes exist
//! there, so there is no key to configure and none to leak.
//!
//! Serves two capabilities:
//! - `CRYPTO`: rolling 24-hour quote per spot market.
//! - `CHART`: arbitrary-interval OHLCV klines, which CoinGecko cannot give
//!   and the keyed providers charge for.
//!
//! # Regional availability
//!
//! Binance geo-blocks some regions (notably US retail) with HTTP 451. That is
//! why Kraken exists as a sibling route; a `Fetch::Sequential` chain of the
//! two covers both.

pub(crate) mod chart;
pub(crate) mod client;
pub(crate) mod crypto;
pub(crate) mod models;
pub(crate) mod symbols;

use std::time::Duration;

use client::BinanceClient;
use finance_query_base::error::Result;
use finance_query_base::support::singleton::keyless_limiter;

/// Self-imposed pacing. Binance meters by request weight (6000/minute per IP);
/// the endpoints used here are weight 1 to 2, so this stays far inside the quota.
const BINANCE_RATE_PER_SEC: f64 = 10.0;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

keyless_limiter!(rate = BINANCE_RATE_PER_SEC);

/// Build a client against the live API, reusing the shared token bucket.
fn client() -> Result<BinanceClient> {
    BinanceClient::new(DEFAULT_TIMEOUT, shared_limiter(), client::BINANCE_BASE)
}

pub(crate) use chart::{fetch_chart_range_response, fetch_chart_response};
pub(crate) use crypto::fetch_crypto_quote_response;

#[cfg(test)]
mod tests {
    use super::chart::{
        MAX_CANDLES, build_chart, capped_start, collect_klines, interval_code, to_candles,
    };
    use super::crypto::to_quote;
    use super::models::Kline;
    use super::*;
    use finance_query_base::Interval;
    use finance_query_base::error::FinanceError;
    use finance_query_base::support::rate_limiter::RateLimiter;
    use std::sync::Arc;

    fn test_client(base_url: &str) -> BinanceClient {
        BinanceClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    fn ticker_payload() -> String {
        serde_json::json!({
            "symbol": "BTCUSDT",
            "priceChange": "487.60000000",
            "priceChangePercent": "0.776",
            "weightedAvgPrice": "63363.45155704",
            "prevClosePrice": "62830.01000000",
            "lastPrice": "63317.60000000",
            "lastQty": "0.00050000",
            "bidPrice": "63317.60000000",
            "askPrice": "63317.61000000",
            "openPrice": "62830.00000000",
            "highPrice": "63796.33000000",
            "lowPrice": "62830.00000000",
            "volume": "8345.37574000",
            "quoteVolume": "528791811.42675440",
            "openTime": 1785632332001_i64,
            "closeTime": 1785718732001_i64,
            "count": 1349944
        })
        .to_string()
    }

    fn kline(open_time: i64, close: f64) -> Kline {
        Kline {
            open_time,
            open: close - 1.0,
            high: close + 2.0,
            low: close - 3.0,
            close,
            volume: 12.75,
        }
    }

    #[test]
    fn every_interval_but_three_months_maps_to_a_binance_code() {
        assert_eq!(interval_code(Interval::OneMinute), Some("1m"));
        assert_eq!(interval_code(Interval::OneHour), Some("1h"));
        assert_eq!(interval_code(Interval::OneDay), Some("1d"));
        assert_eq!(interval_code(Interval::OneWeek), Some("1w"));
        // Binance's month code is uppercase; "1m" is one minute.
        assert_eq!(interval_code(Interval::OneMonth), Some("1M"));
        assert_eq!(interval_code(Interval::ThreeMonths), None);
    }

    #[test]
    fn binance_rejects_intervals_it_has_no_kline_code_for() {
        assert_eq!(interval_code(Interval::TwoMinutes), None);
        assert_eq!(interval_code(Interval::NinetyMinutes), None);
        assert_eq!(interval_code(Interval::FiveDays), None);
    }

    #[test]
    fn candles_convert_milliseconds_to_seconds() {
        let candles = to_candles(vec![kline(1_785_628_800_000, 63570.0)]);
        assert_eq!(candles.len(), 1);
        assert_eq!(candles[0].timestamp, 1_785_628_800);
        assert_eq!(candles[0].close, 63570.0);
        // Crypto has no corporate actions, so adj_close mirrors close.
        assert_eq!(candles[0].adj_close, Some(63570.0));
        assert_eq!(
            candles[0].provider_id,
            Some(finance_query_base::Provider::Binance)
        );
    }

    #[tokio::test]
    async fn ticker_maps_to_a_canonical_crypto_quote() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/ticker/24hr")
            .match_query(mockito::Matcher::UrlEncoded(
                "symbol".into(),
                "BTCUSDT".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(ticker_payload())
            .create_async()
            .await;

        let raw = test_client(&server.url())
            .ticker_24hr("BTCUSDT")
            .await
            .unwrap();
        let quote = to_quote("bitcoin", "BTC", raw);

        assert_eq!(quote.id, "bitcoin");
        assert_eq!(quote.symbol, "BTC");
        assert_eq!(quote.name.as_deref(), Some("Bitcoin"));
        assert_eq!(quote.price, Some(63317.6));
        assert_eq!(quote.change, Some(487.6));
        assert_eq!(quote.change_percent, Some(0.776));
        assert_eq!(quote.high_24h, Some(63796.33));
        assert_eq!(quote.low_24h, Some(62830.0));
        // Quote-asset volume, the figure comparable to other providers.
        assert_eq!(quote.volume_24h, Some(528791811.4267544));
        // An exchange knows flow, not supply.
        assert_eq!(quote.market_cap, None);
        assert_eq!(quote.circulating_supply, None);
    }

    #[tokio::test]
    async fn a_hyphenated_coin_id_quotes_its_market() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/ticker/24hr")
            .match_query(mockito::Matcher::UrlEncoded(
                "symbol".into(),
                "AVAXUSDT".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(include_str!(
                "../../../tests/fixtures/binance/ticker_avaxusdt.json"
            ))
            .create_async()
            .await;

        let market = symbols::pair("avalanche-2", "usd").unwrap();
        let raw = test_client(&server.url())
            .ticker_24hr(&market)
            .await
            .unwrap();
        let quote = to_quote("avalanche-2", "AVAX", raw);
        assert_eq!(quote.symbol, "AVAX");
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

    #[test]
    fn the_base_does_not_depend_on_the_quote_asset() {
        let ticker: super::models::Ticker24hr =
            serde_json::from_str(&ticker_payload().replace("BTCUSDT", "BTCPLN")).unwrap();
        let quote = to_quote("bitcoin", "BTC", ticker);
        assert_eq!(quote.symbol, "BTC");
        assert_eq!(quote.name.as_deref(), Some("Bitcoin"));
    }

    #[test]
    fn a_chart_in_an_unlisted_quote_asset_names_its_currency() {
        let chart = build_chart("BTC-PLN", "BTCPLN", Vec::new(), None, None);
        assert_eq!(chart.meta.currency.as_deref(), Some("PLN"));
    }

    #[test]
    fn an_unrecognised_coin_has_no_name() {
        let ticker: super::models::Ticker24hr = serde_json::from_str(&ticker_payload()).unwrap();
        let quote = to_quote("wif", "WIF", ticker);
        assert_eq!(quote.symbol, "WIF");
        assert_eq!(quote.name, None);
    }

    #[tokio::test]
    async fn bad_parameter_maps_to_provider_error_with_binance_message() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/klines")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "code": -1120, "msg": "Invalid interval." }).to_string())
            .create_async()
            .await;

        let err = test_client(&server.url())
            .klines("BTCUSDT", "7x", 0, 1, 10)
            .await
            .unwrap_err();
        match err {
            FinanceError::Provider { context, .. } => {
                assert!(context.contains("Invalid interval"), "got {context}");
            }
            other => panic!("expected Provider, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn unlisted_market_maps_to_symbol_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/ticker/24hr")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "code": -1121, "msg": "Invalid symbol." }).to_string())
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ticker_24hr("NOTAMARKET")
            .await
            .unwrap_err();
        match err {
            FinanceError::SymbolNotFound { context, .. } => {
                assert!(context.contains("Invalid symbol"), "got {context}");
            }
            other => panic!("expected SymbolNotFound, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn illegal_symbol_characters_map_to_symbol_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/ticker/24hr")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "code": -1100,
                    "msg": "Illegal characters found in parameter 'symbol'; legal range is '^[A-Z0-9-_.]{1,20}$'."
                })
                .to_string(),
            )
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ticker_24hr("BTC/USDT")
            .await
            .unwrap_err();
        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "BTC/USDT"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn geo_block_explains_itself() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/ticker/24hr")
            .match_query(mockito::Matcher::Any)
            .with_status(451)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ticker_24hr("BTCUSDT")
            .await
            .unwrap_err();
        match err {
            FinanceError::Provider { context: msg, .. } => {
                assert!(
                    msg.contains("Kraken"),
                    "the error should name a way out: {msg}"
                );
            }
            other => panic!("expected Provider, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn ban_status_maps_to_rate_limited() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/ticker/24hr")
            .match_query(mockito::Matcher::Any)
            // 418: Binance's "you ignored a 429".
            .with_status(418)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ticker_24hr("BTCUSDT")
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::RateLimited { .. }), "{err:?}");
    }

    #[tokio::test]
    async fn ban_and_throttle_statuses_carry_retry_after() {
        for (status, secs) in [(418, 120), (429, 7)] {
            let mut server = mockito::Server::new_async().await;
            let _m = server
                .mock("GET", "/api/v3/ticker/24hr")
                .match_query(mockito::Matcher::Any)
                .with_status(status)
                .with_header("retry-after", &secs.to_string())
                .create_async()
                .await;

            let err = test_client(&server.url())
                .ticker_24hr("BTCUSDT")
                .await
                .unwrap_err();
            assert_eq!(
                err.retry_after(),
                Some(std::time::Duration::from_secs(secs)),
                "{status}: {err:?}"
            );
        }
    }

    #[test]
    fn a_window_within_the_cap_keeps_its_start() {
        let day = 86_400_000;
        assert_eq!(capped_start(0, 30 * day, day), 0);
    }

    #[test]
    fn a_window_past_the_cap_starts_at_the_newest_bars() {
        let day = 86_400_000;
        let end = 1_785_715_199_999;
        let from = capped_start(0, end, day);
        assert_eq!(from, end - MAX_CANDLES * day + 1);
        // Bars open on day boundaries, so exactly MAX_CANDLES of them fit.
        let first_open = (from + day - 1) / day * day;
        assert_eq!((end - first_open) / day + 1, MAX_CANDLES);
    }

    #[tokio::test]
    async fn paging_past_the_cap_requests_the_newest_window() {
        let day = 86_400_000;
        let end = 1_700_000_000_000;
        let from = capped_start(0, end, day);
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/klines")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("startTime".into(), from.to_string()),
                mockito::Matcher::UrlEncoded("endTime".into(), end.to_string()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(include_str!(
                "../../../tests/fixtures/binance/klines_btcusdt_1d.json"
            ))
            .create_async()
            .await;

        let klines = collect_klines(&test_client(&server.url()), "BTCUSDT", "1d", day, from, end)
            .await
            .unwrap();
        let opens: Vec<i64> = klines.iter().map(|k| k.open_time).collect();
        assert_eq!(opens, [1699747200000, 1699833600000, 1699920000000]);
    }

    #[tokio::test]
    async fn klines_parse_from_the_wire_shape() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/klines")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"[[1785628800000,"62823.65000000","63796.33000000","62806.58000000","63570.00000000","8387.01154000",1785715199999,"531238376.42127370",1286064,"4566.33112000","289282425.13673770","0"]]"#,
            )
            .create_async()
            .await;

        let klines = test_client(&server.url())
            .klines("BTCUSDT", "1d", 0, 1785715199999, 1000)
            .await
            .unwrap();
        assert_eq!(klines.len(), 1);
        assert_eq!(klines[0].close, 63570.0);
    }
}
