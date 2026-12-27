//! `CHART` capability for Kraken public market data.

use finance_query_base::error::Result;
use finance_query_base::models::chart::{Candle, Chart};
use finance_query_base::providers::{Operation, Provider};
use finance_query_base::support::common::crypto_chart::{
    CryptoExchange, crypto_chart, range_start,
};
use finance_query_base::{Interval, TimeRange};

use super::models::KrakenCandle;
use super::symbols;

/// How Kraken identifies itself in canonical chart metadata.
const EXCHANGE: CryptoExchange = CryptoExchange {
    provider: Provider::Kraken,
    code: "KRAKEN",
    name: "Kraken",
};

/// Most candles one `/OHLC` response returns, ending at the present.
const MAX_OHLC_CANDLES: i64 = 720;

/// Map a library interval to Kraken's OHLC interval, in minutes.
///
/// Kraken offers 1/5/15/30/60/240/1440/10080/21600. `TwoMinutes`,
/// `NinetyMinutes`, `FiveDays`, `OneMonth` and `ThreeMonths` have no
/// equivalent (Kraken's longest bucket is 15 days) and return `None`, so the
/// caller reports `NotSupported` and dispatch falls through.
pub(super) fn interval_minutes(interval: Interval) -> Option<u32> {
    match interval {
        Interval::TwoMinutes
        | Interval::NinetyMinutes
        | Interval::FiveDays
        | Interval::OneMonth
        | Interval::ThreeMonths => None,
        other => Some((other.duration_secs() / 60) as u32),
    }
}

/// Whether a window starting `span` seconds ago holds more `interval` candles
/// than one `/OHLC` response returns.
pub(super) fn exceeds_cap(span: i64, interval: Interval) -> bool {
    span / interval.duration_secs() > MAX_OHLC_CANDLES
}

/// Turn Kraken candles into canonical candles.
///
/// Kraken already timestamps in seconds. Volume is base-asset, fractional part kept.
/// Kraken can list the open candle twice; the later row is kept.
pub(super) fn to_candles(raw: Vec<KrakenCandle>) -> Vec<Candle> {
    let mut candles: Vec<Candle> = raw
        .into_iter()
        .map(|c| {
            // Crypto has no corporate actions, so close is already adjusted.
            Candle::__new(
                c.time,
                c.open,
                c.high,
                c.low,
                c.close,
                c.volume,
                Some(c.close),
                Some(Provider::Kraken),
            )
        })
        .collect();
    candles.dedup_by(|later, earlier| {
        let repeated = later.timestamp == earlier.timestamp;
        if repeated {
            std::mem::swap(later, earlier);
        }
        repeated
    });
    candles
}

/// Assemble a [`Chart`] around a candle series.
pub(super) fn build_chart(
    symbol: &str,
    pair: &str,
    candles: Vec<Candle>,
    interval: Option<Interval>,
    range: Option<TimeRange>,
) -> Chart {
    let quote_currency =
        symbols::split_pair(pair).map(|(_, quote)| symbols::from_kraken_asset(quote));
    crypto_chart(&EXCHANGE, symbol, quote_currency, candles, interval, range)
}

/// Resolve the requested symbol to a Kraken pair, or report `NotSupported`:
/// an unmappable symbol is an equity/index ticker another provider should
/// serve, not a hard failure.
fn pair_for(symbol: &str, operation: Operation) -> Result<String> {
    symbols::parse_market(symbol).ok_or_else(|| operation.not_supported(Provider::Kraken))
}

/// Fetch candles for `symbol` over `range` at `interval`.
///
/// Kraken caps `/OHLC` at 720 candles ending at now, and `since` only moves
/// the window's start forward, so there is no way to page further back. A range
/// wider than 720 candles therefore returns the most recent 720 and reports
/// `range: None`, since it covers less than the range asked for.
pub(crate) async fn fetch_chart_response(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<Chart> {
    let pair = pair_for(symbol, Operation::Chart)?;
    let minutes = interval_minutes(interval)
        .ok_or_else(|| Operation::Chart.not_supported(Provider::Kraken))?;

    let now = chrono::Utc::now().timestamp();
    let since = range_start(range, now);
    let raw = super::client()?.ohlc(&pair, minutes, since).await?;

    Ok(build_chart(
        symbol,
        &pair,
        to_candles(raw),
        Some(interval),
        (!exceeds_cap(now - since, interval)).then_some(range),
    ))
}

/// Fetch candles for `symbol` between two unix-second timestamps.
///
/// Kraken has no window end parameter, so candles after `end` are filtered out
/// locally. `/OHLC` only reaches the latest 720 candles, so a window starting
/// before them is `NotSupported` (dispatch tries the next provider) rather than
/// an empty or partial chart.
pub(crate) async fn fetch_chart_range_response(
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Chart> {
    let pair = pair_for(symbol, Operation::ChartRange)?;
    let minutes = interval_minutes(interval)
        .ok_or_else(|| Operation::ChartRange.not_supported(Provider::Kraken))?;

    if exceeds_cap(chrono::Utc::now().timestamp() - start, interval) {
        return Err(Operation::ChartRange.not_supported(Provider::Kraken));
    }
    let raw = super::client()?.ohlc(&pair, minutes, start).await?;
    let candles = to_candles(raw)
        .into_iter()
        .filter(|c| c.timestamp <= end)
        .collect();

    Ok(build_chart(symbol, &pair, candles, Some(interval), None))
}
