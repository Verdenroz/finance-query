//! CoinGecko historical OHLC candles: the keyless `CHART` route for crypto.
//!
//! CoinGecko's public tier serves `/coins/{id}/ohlc` for a fixed set of day
//! spans and picks the bar size from the span: 30 minutes for 1 day, 4 hours
//! for 7 to 30 days, 4 days beyond that. Only two intervals line up with what
//! it serves: [`Interval::ThirtyMinutes`] over the last day, and
//! [`Interval::OneDay`] over the last 30 days, built from the 4-hour bars.
//! Every other interval or window reports `NotSupported`.
//!
//! The endpoint carries no volume, so candles report `volume: 0`.

use finance_query_base::init;
use serde::Deserialize;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::chart::{Candle, Chart};
use finance_query_base::providers::{Operation, Provider};
use finance_query_base::support::common::crypto_chart::range_start;
use finance_query_base::{Interval, TimeRange};

const DAY: i64 = 86_400;
const THIRTY_MINUTES: i64 = 1_800;
const FOUR_HOURS: i64 = 14_400;

/// Day spans whose `/ohlc` bars are four hours long.
const FOUR_HOUR_SPANS: &[(i64, &str)] = &[(7, "7"), (14, "14"), (30, "30")];

/// `/coins/{id}/ohlc` rows are `[close_time_ms, open, high, low, close]`.
#[derive(Debug, Clone, Deserialize)]
pub struct OhlcRowDTO(pub f64, pub f64, pub f64, pub f64, pub f64);

/// The `days` span to request and the bar length it returns, for `interval`
/// over a window starting `span` seconds ago. `None` when CoinGecko serves no
/// such bars.
pub(crate) fn plan(interval: Interval, span: i64) -> Option<(&'static str, i64)> {
    match interval {
        Interval::ThirtyMinutes if span <= DAY => Some(("1", THIRTY_MINUTES)),
        Interval::OneDay => FOUR_HOUR_SPANS
            .iter()
            .find(|(days, _)| span <= days * DAY)
            .map(|(_, days)| (*days, FOUR_HOURS)),
        _ => None,
    }
}

/// Split a chart symbol such as `"BTC-USD"` or `"USD-COIN-USD"` back into the
/// CoinGecko coin id and quote currency.
///
/// Splitting on the *last* hyphen matters: CoinGecko ids frequently contain
/// hyphens (`usd-coin`, `staked-ether`), and splitting on the first would
/// truncate them.
pub(crate) fn split_chart_symbol(symbol: &str) -> Result<(String, String)> {
    symbol
        .rsplit_once('-')
        .filter(|(id, vs)| !id.is_empty() && !vs.is_empty())
        .map(|(id, vs)| (id.to_ascii_lowercase(), vs.to_ascii_lowercase()))
        .ok_or_else(|| FinanceError::invalid_parameter("symbol", format!(
                "CoinGecko charts need a '{{id}}-{{vs_currency}}' symbol (e.g. 'bitcoin-usd'), got '{symbol}'"
            )))
}

fn candle(open_time: i64, open: f64, high: f64, low: f64, close: f64) -> Candle {
    Candle::__new(
        open_time,
        open,
        high,
        low,
        close,
        0.0,
        None,
        Some(Provider::CoinGecko),
    )
}

/// Convert rows into candles stamped with their open time, `bar` seconds
/// before the close time CoinGecko reports.
pub(crate) fn rows_to_candles(rows: &[OhlcRowDTO], bar: i64) -> Vec<Candle> {
    rows.iter()
        .map(|&OhlcRowDTO(close_ms, open, high, low, close)| {
            candle(close_ms as i64 / 1000 - bar, open, high, low, close)
        })
        .collect()
}

/// Merge 4-hour rows into UTC daily candles stamped at midnight.
///
/// A day missing any of its six bars is dropped, except today's, which is
/// returned partial: it closes at the latest 4-hour bar.
pub(crate) fn daily_candles(rows: &[OhlcRowDTO], now: i64) -> Vec<Candle> {
    let today = now.div_euclid(DAY) * DAY;
    rows_to_candles(rows, FOUR_HOURS)
        .chunk_by(|a, b| a.timestamp.div_euclid(DAY) == b.timestamp.div_euclid(DAY))
        .filter_map(|bars| {
            let day = bars[0].timestamp.div_euclid(DAY) * DAY;
            (bars.len() == 6 || day == today).then(|| {
                candle(
                    day,
                    bars[0].open,
                    bars.iter().map(|c| c.high).fold(f64::MIN, f64::max),
                    bars.iter().map(|c| c.low).fold(f64::MAX, f64::min),
                    bars[bars.len() - 1].close,
                )
            })
        })
        .collect()
}

/// Fetch `interval` candles for a `"{id}-{vs_currency}"` symbol opening
/// between `start` and `end` (unix seconds), or `NotSupported` when CoinGecko
/// serves no such bars for a window starting at `start`.
async fn fetch_candles(
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
    operation: Operation,
) -> Result<Vec<Candle>> {
    let now = chrono::Utc::now().timestamp();
    let (days, bar) =
        plan(interval, now - start).ok_or_else(|| operation.not_supported(Provider::CoinGecko))?;
    let (id, vs_currency) = split_chart_symbol(symbol)?;
    let rows = super::client()?.ohlc(&id, &vs_currency, days).await?;
    let candles = match bar {
        FOUR_HOURS => daily_candles(&rows, now),
        _ => rows_to_candles(&rows, bar),
    };
    Ok(candles
        .into_iter()
        .filter(|c| (start..=end).contains(&c.timestamp))
        .collect())
}

fn chart(
    symbol: &str,
    candles: Vec<Candle>,
    interval: Interval,
    range: Option<TimeRange>,
) -> Chart {
    init!(Chart {
        symbol: symbol.to_string(),
        meta: Default::default(),
        candles,
        interval: Some(interval),
        range,
        provider_id: Some(Provider::CoinGecko),
    })
}

/// Fetch OHLC candles for a `"{id}-{vs_currency}"` chart symbol over `range`.
///
/// Serves [`Interval::ThirtyMinutes`] over [`TimeRange::OneDay`] and
/// [`Interval::OneDay`] over ranges up to 30 days. Today's daily candle is
/// partial. Anything else returns `NotSupported`.
pub async fn fetch_chart_response(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<Chart> {
    let end = chrono::Utc::now().timestamp();
    let start = range_start(range, end);
    let candles = fetch_candles(symbol, interval, start, end, Operation::Chart).await?;
    Ok(chart(symbol, candles, interval, Some(range)))
}

/// Fetch OHLC candles for a `"{id}-{vs_currency}"` chart symbol opening
/// between `start` and `end` (unix seconds).
///
/// Serves the same intervals as [`fetch_chart_response`]; `start` must fall
/// within the last day for [`Interval::ThirtyMinutes`] and the last 30 days
/// for [`Interval::OneDay`].
pub async fn fetch_chart_range_response(
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Chart> {
    let candles = fetch_candles(symbol, interval, start, end, Operation::ChartRange).await?;
    Ok(chart(symbol, candles, interval, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<OhlcRowDTO> {
        let path = format!(
            "{}/tests/fixtures/coingecko/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    // 2026-12-15T02:48:20Z, when the fixtures were fetched.
    const FETCHED_AT: i64 = 1_797_302_900;

    #[test]
    fn splits_on_the_last_hyphen_so_hyphenated_ids_survive() {
        assert_eq!(
            split_chart_symbol("BTC-USD").unwrap(),
            ("btc".to_string(), "usd".to_string())
        );
        assert_eq!(
            split_chart_symbol("USD-COIN-USD").unwrap(),
            ("usd-coin".to_string(), "usd".to_string())
        );
        assert_eq!(
            split_chart_symbol("staked-ether-eur").unwrap(),
            ("staked-ether".to_string(), "eur".to_string())
        );
    }

    #[test]
    fn rejects_symbols_without_a_quote_currency() {
        for bad in ["BTC", "", "-USD", "BTC-"] {
            assert!(
                split_chart_symbol(bad).is_err(),
                "{bad} should not parse as a CoinGecko chart symbol"
            );
        }
    }

    #[test]
    fn plans_only_the_bars_coingecko_serves() {
        assert_eq!(
            plan(Interval::ThirtyMinutes, DAY),
            Some(("1", THIRTY_MINUTES))
        );
        assert_eq!(plan(Interval::OneDay, 5 * DAY), Some(("7", FOUR_HOURS)));
        assert_eq!(plan(Interval::OneDay, 10 * DAY), Some(("14", FOUR_HOURS)));
        assert_eq!(plan(Interval::OneDay, 30 * DAY), Some(("30", FOUR_HOURS)));
        assert_eq!(plan(Interval::ThirtyMinutes, 5 * DAY), None);
        assert_eq!(plan(Interval::OneDay, 90 * DAY), None);
        assert_eq!(plan(Interval::OneHour, DAY), None);
        assert_eq!(plan(Interval::OneWeek, 365 * DAY), None);
    }

    #[test]
    fn thirty_minute_rows_are_stamped_at_their_open() {
        let rows = fixture("ohlc_bitcoin_1d.json");
        let candles = rows_to_candles(&rows, THIRTY_MINUTES);
        assert_eq!(candles.len(), rows.len());
        assert_eq!(
            candles[0].timestamp,
            rows[0].0 as i64 / 1000 - THIRTY_MINUTES
        );
        assert_eq!(candles[1].timestamp - candles[0].timestamp, THIRTY_MINUTES);
        assert_eq!(candles[0].volume, 0.0);
        assert_eq!(candles[0].provider_id, Some(Provider::CoinGecko));
    }

    #[test]
    fn four_hour_rows_merge_into_utc_days() {
        let candles = daily_candles(&fixture("ohlc_bitcoin_7d.json"), FETCHED_AT);
        let days: Vec<i64> = candles.iter().map(|c| c.timestamp).collect();
        // 2026-12-08 through 2026-12-14; today has no closed 4-hour bar yet.
        assert_eq!(
            days,
            (0..7).map(|d| 1_796_688_000 + d * DAY).collect::<Vec<_>>()
        );

        let dec_9 = &candles[1];
        assert_eq!(dec_9.timestamp, 1_796_774_400);
        assert_eq!(dec_9.open, 47300.0);
        assert_eq!(dec_9.high, 50990.0);
        assert_eq!(dec_9.low, 46850.0);
        assert_eq!(dec_9.close, 50425.0);
        assert_eq!(dec_9.volume, 0.0);
    }

    #[test]
    fn a_partial_day_is_kept_only_when_it_is_today() {
        let rows = fixture("ohlc_bitcoin_7d.json");
        let tail = &rows[rows.len() - 3..];
        // The last three bars close at 16:00, 20:00 and 24:00 on 2026-12-14.
        assert!(daily_candles(tail, FETCHED_AT).is_empty());
        let same_day = daily_candles(tail, 1_797_206_400 + 23 * 3_600);
        assert_eq!(same_day.len(), 1);
        assert_eq!(same_day[0].close, tail[2].4);
    }
}
