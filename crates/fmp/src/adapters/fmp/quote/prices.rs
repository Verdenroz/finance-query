//! FMP price and historical data endpoints.

use chrono::{Duration, NaiveDate};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;

use crate::adapters::fmp::client::FmpClient;

use crate::adapters::fmp::models::{FmpQuoteDTO, HistoricalPriceDTO, IntradayPriceDTO};

// ============================================================================
// Additional response types
// ============================================================================

/// Optional parameters for historical price queries.
#[derive(Debug, Clone, Default)]
pub struct HistoricalPriceParams {
    /// Start date (YYYY-MM-DD).
    pub from: Option<String>,
    /// End date (YYYY-MM-DD).
    pub to: Option<String>,
}

// ============================================================================
// Query functions
// ============================================================================

/// Convert an FMP quote row into a canonical QuoteSummaryResponse.
pub(crate) fn quote_to_canonical(
    symbol: &str,
    q: FmpQuoteDTO,
) -> finance_query_base::models::quote::QuoteSummaryResponse {
    use finance_query_base::models::quote::{
        FormattedValue, Price, QuoteSummaryResponse, SummaryDetail,
    };
    let summary_detail = init!(SummaryDetail {
        fifty_two_week_high: q.year_high.map(FormattedValue::new),
        fifty_two_week_low: q.year_low.map(FormattedValue::new),
        ..Default::default()
    });
    let price = init!(Price {
        regular_market_price: q.price.map(FormattedValue::new),
        regular_market_change: q.change.map(FormattedValue::new),
        regular_market_change_percent: q.changes_percentage.map(FormattedValue::new),
        regular_market_open: q.open.map(FormattedValue::new),
        regular_market_previous_close: q.previous_close.map(FormattedValue::new),
        regular_market_volume: q.volume.map(FormattedValue::new),
        regular_market_day_high: q.day_high.map(FormattedValue::new),
        regular_market_day_low: q.day_low.map(FormattedValue::new),
        market_cap: q.market_cap.map(|v| FormattedValue::new(v as i64)),
        regular_market_time: q.timestamp,
        short_name: q.name.clone(),
        long_name: q.name,
        exchange: q.exchange,
        ..Default::default()
    });
    let symbol = if q.symbol == symbol {
        q.symbol
    } else {
        symbol.to_string()
    };
    init!(QuoteSummaryResponse {
        symbol,
        price: Some(Box::new(price)),
        summary_detail: Some(Box::new(summary_detail)),
        ..Default::default()
    })
}

/// Fetch a canonical quote summary for a symbol.
pub async fn fetch_canonical_quote(
    symbol: &str,
) -> Result<finance_query_base::models::quote::QuoteSummaryResponse> {
    let q = crate::adapters::fmp::first_quote(quote(symbol).await?, symbol)?;
    Ok(quote_to_canonical(symbol, q))
}

/// Fetch canonical quote summaries for many symbols in one request.
///
/// FMP's `/stable/batch-quote` accepts a comma-separated symbol list, so an N-symbol
/// batch costs one request instead of N against the 250 req/day tier.
pub async fn fetch_canonical_quotes_batch(
    symbols: &[&str],
) -> Result<
    Vec<(
        String,
        finance_query_base::models::quote::QuoteSummaryResponse,
    )>,
> {
    let quotes = batch_quote(symbols).await?;
    Ok(quotes
        .into_iter()
        .map(|q| {
            let symbol = q.symbol.clone();
            let canonical = quote_to_canonical(&symbol, q);
            (symbol, canonical)
        })
        .collect())
}

/// Convert historical daily price DTOs into canonical Chart candles.
///
/// FMP serves newest-first; candles are returned ascending by timestamp, which
/// is what the backtesting engine and every consumer of `Chart` expect. Each
/// day is stamped at midnight New York time, as the daily stock bars are.
pub(crate) fn historical_to_candles(
    historical: Vec<HistoricalPriceDTO>,
) -> Vec<finance_query_base::models::chart::Candle> {
    let mut candles: Vec<finance_query_base::models::chart::Candle> = historical
        .into_iter()
        .filter_map(|r| {
            let midnight = chrono::NaiveDate::parse_from_str(r.date.as_deref()?, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)?;
            let ts = super::bars::new_york_seconds(midnight)?;
            Some(finance_query_base::models::chart::Candle::__new(
                ts,
                r.open?,
                r.high?,
                r.low?,
                r.close?,
                r.volume.unwrap_or(0.0),
                None,
                Some(finance_query_base::providers::Provider::Fmp),
            ))
        })
        .collect();
    candles.sort_unstable_by_key(|c| c.timestamp);
    candles
}

/// Convert intraday price DTOs into canonical Chart candles.
///
/// As with the daily series, FMP serves newest-first and callers expect ascending.
/// FMP reports intraday times in New York local time.
pub(crate) fn intraday_to_candles(
    intraday: Vec<IntradayPriceDTO>,
) -> Vec<finance_query_base::models::chart::Candle> {
    let mut candles: Vec<finance_query_base::models::chart::Candle> = intraday
        .into_iter()
        .filter_map(|r| {
            let local =
                chrono::NaiveDateTime::parse_from_str(r.date.as_deref()?, "%Y-%m-%d %H:%M:%S")
                    .ok()?;
            let ts = chrono::TimeZone::from_local_datetime(&chrono_tz::America::New_York, &local)
                .earliest()?
                .timestamp();
            Some(finance_query_base::models::chart::Candle::__new(
                ts,
                r.open?,
                r.high?,
                r.low?,
                r.close?,
                r.volume.unwrap_or(0.0),
                None,
                Some(finance_query_base::providers::Provider::Fmp),
            ))
        })
        .collect();
    candles.sort_unstable_by_key(|c| c.timestamp);
    candles
}

/// Fetch daily candles for `[from, to]`, ascending.
///
/// FMP returns at most 5,000 daily rows per request, so the range is read in
/// 4,900-day windows, newest first, until a window comes back empty (the
/// symbol's history has started) or the range is covered.
pub async fn fetch_daily_chart_candles(
    symbol: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<finance_query_base::models::chart::Candle>> {
    let client = crate::adapters::fmp::build_client()?;
    let rows = daily_history(&client, symbol, from, to).await?;
    let mut candles = historical_to_candles(rows);
    candles.dedup_by_key(|c| c.timestamp);
    Ok(candles)
}

/// Calendar days per daily-history request: under 5,000 rows even for a
/// market that trades every day.
pub(crate) const DAILY_CHART_WINDOW_DAYS: i64 = 4_900;

async fn daily_history(
    client: &FmpClient,
    symbol: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<HistoricalPriceDTO>> {
    let mut rows = Vec::new();
    let mut last = to;
    while last >= from {
        let first = (last - Duration::days(DAILY_CHART_WINDOW_DAYS - 1)).max(from);
        let (first_str, last_str) = (first.to_string(), last.to_string());
        let window: Vec<HistoricalPriceDTO> = client
            .get(
                "/stable/historical-price-eod/full",
                &[
                    ("from", first_str.as_str()),
                    ("to", last_str.as_str()),
                    ("symbol", symbol),
                ],
            )
            .await?;
        if window.len() >= super::bars::DAILY_ROW_CAP {
            return Err(FinanceError::response_structure(
                "historical",
                "FMP truncated a daily history window",
            ));
        }
        if window.is_empty() {
            break;
        }
        rows.extend(window);
        last = first - Duration::days(1);
    }
    Ok(rows)
}

/// Fetch canonical chart candles from intraday price data.
pub async fn fetch_intraday_chart_candles(
    symbol: &str,
    interval: &str,
    params: Option<HistoricalPriceParams>,
) -> Result<Vec<finance_query_base::models::chart::Candle>> {
    let points = historical_price_intraday(symbol, interval, params).await?;
    Ok(intraday_to_candles(points))
}

/// Fetch real-time quote for a symbol.
pub async fn quote(symbol: &str) -> Result<Vec<FmpQuoteDTO>> {
    let client = crate::adapters::fmp::build_client()?;
    client.get("/stable/quote", &[("symbol", symbol)]).await
}

/// Fetch real-time quotes for multiple symbols (comma-separated).
pub async fn batch_quote(symbols: &[&str]) -> Result<Vec<FmpQuoteDTO>> {
    let client = crate::adapters::fmp::build_client()?;
    let joined = symbols.join(",");
    client
        .get("/stable/batch-quote", &[("symbols", &joined)])
        .await
}

/// Fetch intraday historical prices for a symbol.
///
/// Valid intervals: "1min", "5min", "15min", "30min", "1hour", "4hour".
pub async fn historical_price_intraday(
    symbol: &str,
    interval: &str,
    params: Option<HistoricalPriceParams>,
) -> Result<Vec<IntradayPriceDTO>> {
    let client = crate::adapters::fmp::build_client()?;
    let p = params.unwrap_or_default();
    let mut query_params: Vec<(&str, &str)> = Vec::new();
    if let Some(ref from) = p.from {
        query_params.push(("from", from));
    }
    if let Some(ref to) = p.to {
        query_params.push(("to", to));
    }
    query_params.push(("symbol", symbol));
    client
        .get(
            &format!("/stable/historical-chart/{interval}"),
            &query_params,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::fmp::models::HistoricalPriceResponseDTO;

    #[test]
    fn quote_carries_name_time_and_52_week_range() {
        let q: FmpQuoteDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "name": "Apple Inc.",
            "price": 178.72,
            "yearHigh": 199.62,
            "yearLow": 124.17,
            "exchange": "NASDAQ",
            "timestamp": 1701460800
        }))
        .unwrap();

        let response = quote_to_canonical("AAPL", q);
        let quote = finance_query_base::models::quote::Quote::from_response(&response, None, None);
        assert_eq!(quote.long_name.as_deref(), Some("Apple Inc."));
        assert_eq!(quote.short_name.as_deref(), Some("Apple Inc."));
        assert_eq!(quote.regular_market_time, Some(1701460800));
        assert_eq!(quote.fifty_two_week_high.and_then(|v| v.raw), Some(199.62));
        assert_eq!(quote.fifty_two_week_low.and_then(|v| v.raw), Some(124.17));
    }

    #[tokio::test]
    async fn test_quote_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/quote")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apikey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_body(
                r#"[{
                    "symbol": "AAPL",
                    "name": "Apple Inc.",
                    "price": 178.72,
                    "changePercentage": 1.22,
                    "change": 2.15,
                    "volume": 58405568,
                    "dayLow": 176.21,
                    "dayHigh": 179.63,
                    "yearHigh": 199.62,
                    "yearLow": 124.17,
                    "marketCap": 2794000000000,
                    "priceAvg50": 172.40,
                    "priceAvg200": 165.03,
                    "exchange": "NASDAQ",
                    "open": 177.09,
                    "previousClose": 176.57,
                    "timestamp": 1701460800
                }]"#,
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let result: Vec<FmpQuoteDTO> = client.get("/stable/quote", &[]).await.unwrap();

        let quote = &result[0];
        assert_eq!(quote.symbol, "AAPL");
        assert_eq!(quote.name.as_deref(), Some("Apple Inc."));
        assert_eq!(quote.price, Some(178.72));
        assert_eq!(quote.changes_percentage, Some(1.22));
        assert_eq!(quote.market_cap, Some(2_794_000_000_000.0));
        assert_eq!(quote.exchange.as_deref(), Some("NASDAQ"));

        let canonical = quote_to_canonical("AAPL", result.into_iter().next().unwrap());
        let price = canonical.price.unwrap();
        assert_eq!(price.regular_market_price.and_then(|v| v.raw), Some(178.72));
        assert_eq!(
            price.market_cap.and_then(|v| v.raw),
            Some(2_794_000_000_000)
        );
        assert_eq!(
            price.regular_market_change_percent.and_then(|v| v.raw),
            Some(1.22)
        );
    }

    #[tokio::test]
    async fn test_historical_price_daily_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/historical-price-eod/full")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apikey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_body(
                serde_json::json!([
                        {
                            "date": "2024-01-02",
                            "open": 187.15,
                            "high": 188.44,
                            "low": 183.89,
                            "close": 185.64,
                            "adjClose": 184.96,
                            "volume": 82488700,
                            "unadjustedVolume": 82488700,
                            "change": -1.51,
                            "changePercent": -0.8068,
                            "vwap": 185.99,
                            "label": "January 02, 2024",
                            "changeOverTime": -0.008068
                        },
                        {
                            "date": "2024-01-03",
                            "open": 184.22,
                            "high": 185.88,
                            "low": 183.43,
                            "close": 184.25,
                            "adjClose": 183.57,
                            "volume": 58414500,
                            "unadjustedVolume": 58414500,
                            "change": 0.03,
                            "changePercent": 0.0163,
                            "vwap": 184.52,
                            "label": "January 03, 2024",
                            "changeOverTime": 0.000163
                        }
                ])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let result: Vec<HistoricalPriceDTO> = client
            .get("/stable/historical-price-eod/full", &[])
            .await
            .unwrap();

        assert_eq!(result.len(), 2);
        assert_eq!(result[0].date.as_deref(), Some("2024-01-02"));
        assert_eq!(result[0].close, Some(185.64));
    }

    #[tokio::test]
    async fn test_intraday_price_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/historical-chart/5min")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apikey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_body(
                serde_json::json!([
                    {
                        "date": "2024-01-02 09:30:00",
                        "open": 187.15,
                        "high": 187.44,
                        "low": 186.89,
                        "close": 187.20,
                        "volume": 1234567
                    },
                    {
                        "date": "2024-01-02 09:35:00",
                        "open": 187.20,
                        "high": 187.50,
                        "low": 187.10,
                        "close": 187.35,
                        "volume": 987654
                    }
                ])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let result: Vec<IntradayPriceDTO> = client
            .get("/stable/historical-chart/5min", &[])
            .await
            .unwrap();

        assert_eq!(result.len(), 2);
        assert_eq!(result[0].date.as_deref(), Some("2024-01-02 09:30:00"));
        assert_eq!(result[0].close, Some(187.20));
    }

    // ── Canonical mapping (DTO → public model) ─────────────────────────────
    // These cover the pure transform layer that keyless CI never exercises
    // (it runs only when an FMP_API_KEY routes a request through this provider).

    #[test]
    fn quote_to_canonical_maps_price_fields() {
        let quotes: Vec<FmpQuoteDTO> = serde_json::from_value(serde_json::json!([{
            "symbol": "AAPL",
            "price": 178.72,
            "change": 2.15,
            "changesPercentage": 1.22,
            "open": 177.09,
            "previousClose": 176.57,
            "dayLow": 176.21,
            "dayHigh": 179.63,
            "marketCap": 2794000000000_f64,
            "volume": 58405568,
            "exchange": "NASDAQ"
        }]))
        .unwrap();

        let resp = quote_to_canonical("AAPL", quotes.into_iter().next().unwrap());
        assert_eq!(resp.symbol, "AAPL");
        let price = resp.price.expect("price block present");
        assert_eq!(price.regular_market_price.and_then(|v| v.raw), Some(178.72));
        assert_eq!(
            price.regular_market_change_percent.and_then(|v| v.raw),
            Some(1.22)
        );
        assert_eq!(price.regular_market_change.and_then(|v| v.raw), Some(2.15));
        assert_eq!(price.regular_market_open.and_then(|v| v.raw), Some(177.09));
        assert_eq!(
            price.regular_market_previous_close.and_then(|v| v.raw),
            Some(176.57)
        );
        // market_cap is narrowed f64 → i64 in the mapping.
        assert_eq!(
            price.regular_market_volume.and_then(|v| v.raw),
            Some(58405568.0)
        );
        assert_eq!(
            price.market_cap.and_then(|v| v.raw),
            Some(2_794_000_000_000)
        );
        assert_eq!(price.exchange.as_deref(), Some("NASDAQ"));
    }

    #[test]
    fn an_empty_quote_reply_is_symbol_not_found() {
        assert!(matches!(
            crate::adapters::fmp::first_quote(Vec::new(), "NOPE"),
            Err(finance_query_base::error::FinanceError::SymbolNotFound { .. })
        ));
    }

    #[test]
    fn historical_to_candles_parses_dates_and_tags_provider() {
        let resp: HistoricalPriceResponseDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "historical": [
                {"date": "2024-01-02", "open": 187.15, "high": 188.44, "low": 183.89, "close": 185.64, "volume": 82488700},
                {"date": "2024-01-03", "open": 184.22, "high": 185.88, "low": 183.43, "close": 184.25, "volume": 58414500}
            ]
        }))
        .unwrap();

        let candles = historical_to_candles(resp.historical);
        assert_eq!(candles.len(), 2);
        assert_eq!(
            candles[0].timestamp, 1_704_171_600,
            "2024-01-02 00:00 New York"
        );
        assert_eq!(candles[0].close, 185.64);
        assert_eq!(candles[0].volume, 82_488_700.0);
        assert_eq!(
            candles[0].provider_id,
            Some(finance_query_base::providers::Provider::Fmp)
        );
    }

    #[test]
    fn candle_conversion_sorts_fmp_newest_first_payloads_ascending() {
        // FMP serves newest-first. BacktestEngine::run rejects unsorted candles,
        // so the bridge has to normalise rather than pass the payload order through.
        let resp: HistoricalPriceResponseDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "historical": [
                {"date": "2024-01-04", "open": 1.0, "high": 1.0, "low": 1.0, "close": 3.0, "volume": 3},
                {"date": "2024-01-03", "open": 1.0, "high": 1.0, "low": 1.0, "close": 2.0, "volume": 2},
                {"date": "2024-01-02", "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1}
            ]
        }))
        .unwrap();

        let candles = historical_to_candles(resp.historical);
        assert!(
            candles.windows(2).all(|w| w[0].timestamp <= w[1].timestamp),
            "daily candles must be ascending"
        );
        assert_eq!(candles[0].close, 1.0);

        let points: Vec<IntradayPriceDTO> = serde_json::from_value(serde_json::json!([
            {"date": "2024-01-02 09:35:00", "open": 1.0, "high": 1.0, "low": 1.0, "close": 2.0},
            {"date": "2024-01-02 09:30:00", "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0}
        ]))
        .unwrap();

        let candles = intraday_to_candles(points);
        assert!(
            candles.windows(2).all(|w| w[0].timestamp <= w[1].timestamp),
            "intraday candles must be ascending"
        );
        assert_eq!(candles[0].close, 1.0);
    }

    #[tokio::test]
    async fn daily_history_pages_back_until_an_empty_window() {
        let mut server = mockito::Server::new_async().await;
        let window = |from: &str, to: &str| {
            mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("from".into(), from.into()),
                mockito::Matcher::UrlEncoded("to".into(), to.into()),
            ])
        };
        let bar = |date: &str, close: f64| serde_json::json!({"date": date, "open": 1.0, "high": 1.0, "low": 1.0, "close": close});
        let to = NaiveDate::from_ymd_opt(2024, 1, 3).unwrap();
        let seam = to - Duration::days(DAILY_CHART_WINDOW_DAYS);
        let newest = server
            .mock("GET", "/stable/historical-price-eod/full")
            .match_query(window(
                &(seam + Duration::days(1)).to_string(),
                "2024-01-03",
            ))
            .with_body(
                serde_json::json!([bar("2024-01-03", 3.0), bar("2024-01-02", 2.0)]).to_string(),
            )
            .create_async()
            .await;
        let older = server
            .mock("GET", "/stable/historical-price-eod/full")
            .match_query(window(
                &(seam - Duration::days(DAILY_CHART_WINDOW_DAYS - 1)).to_string(),
                &seam.to_string(),
            ))
            .with_body(serde_json::json!([bar(&seam.to_string(), 1.0)]).to_string())
            .create_async()
            .await;
        let empty = server
            .mock("GET", "/stable/historical-price-eod/full")
            .match_query(mockito::Matcher::UrlEncoded(
                "to".into(),
                (seam - Duration::days(DAILY_CHART_WINDOW_DAYS)).to_string(),
            ))
            .with_body("[]")
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let from = NaiveDate::from_ymd_opt(1980, 1, 1).unwrap();
        let rows = daily_history(&client, "AAPL", from, to).await.unwrap();
        let candles = historical_to_candles(rows);

        newest.assert_async().await;
        older.assert_async().await;
        empty.assert_async().await;
        let closes: Vec<f64> = candles.iter().map(|c| c.close).collect();
        assert_eq!(closes, [1.0, 2.0, 3.0]);
    }

    #[tokio::test]
    async fn daily_history_stops_at_the_start_of_the_range() {
        let mut server = mockito::Server::new_async().await;
        let only = server
            .mock("GET", "/stable/historical-price-eod/full")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("from".into(), "2024-01-01".into()),
                mockito::Matcher::UrlEncoded("to".into(), "2024-01-31".into()),
            ]))
            .with_body(
                serde_json::json!([{"date": "2024-01-02", "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0}])
                    .to_string(),
            )
            .expect(1)
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let day = |d: u32| NaiveDate::from_ymd_opt(2024, 1, d).unwrap();
        let rows = daily_history(&client, "AAPL", day(1), day(31))
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        only.assert_async().await;
    }

    #[test]
    fn historical_to_candles_skips_rows_missing_required_fields() {
        // A row with no close (or unparseable date) is dropped, not defaulted.
        let resp: HistoricalPriceResponseDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "historical": [
                {"date": "2024-01-02", "open": 187.15, "high": 188.44, "low": 183.89, "close": 185.64, "volume": 82488700},
                {"date": "not-a-date", "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1},
                {"date": "2024-01-04", "open": 1.0, "high": 1.0, "low": 1.0, "volume": 1}
            ]
        }))
        .unwrap();

        let candles = historical_to_candles(resp.historical);
        assert_eq!(candles.len(), 1, "bad-date and missing-close rows dropped");
        assert_eq!(candles[0].timestamp, 1_704_171_600);
    }

    #[test]
    fn intraday_to_candles_parses_datetime_and_defaults_missing_volume() {
        let points: Vec<IntradayPriceDTO> = serde_json::from_value(serde_json::json!([
            {"date": "2024-01-02 09:30:00", "open": 187.15, "high": 187.44, "low": 186.89, "close": 187.20, "volume": 1234567},
            {"date": "2024-01-02 09:35:00", "open": 187.20, "high": 187.50, "low": 187.10, "close": 187.35}
        ]))
        .unwrap();

        let candles = intraday_to_candles(points);
        assert_eq!(candles.len(), 2);
        assert_eq!(
            candles[0].timestamp, 1_704_205_800,
            "09:30 New York is 14:30 UTC"
        );
        assert_eq!(candles[0].volume, 1_234_567.0);
        // Missing volume → 0 (not dropped, since volume is not a required field).
        assert_eq!(candles[1].volume, 0.0);
        assert_eq!(candles[1].close, 187.35);
    }
}
