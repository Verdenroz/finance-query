//! `CHART` capability for Binance public market data.

use finance_query_base::error::Result;
use finance_query_base::models::chart::{Candle, Chart};
use finance_query_base::providers::{Operation, Provider};
use finance_query_base::support::common::crypto_chart::{
    CryptoExchange, crypto_chart, range_start,
};
use finance_query_base::{Interval, TimeRange};

use super::client::{BinanceClient, MAX_KLINES};
use super::models::Kline;
use super::symbols;

/// How Binance identifies itself in canonical chart metadata.
const EXCHANGE: CryptoExchange = CryptoExchange {
    provider: Provider::Binance,
    code: "BINANCE",
    name: "Binance",
};

/// Requests one chart may spend walking forward through Binance's 1000-candle
/// page cap. Enough for five years of daily or a year of hourly candles.
const MAX_PAGES: u32 = 10;

/// Most candles one chart returns: [`MAX_PAGES`] full pages.
pub(super) const MAX_CANDLES: i64 = MAX_PAGES as i64 * MAX_KLINES as i64;

/// Map a library interval to Binance's kline interval code.
///
/// `TwoMinutes`, `NinetyMinutes`, `FiveDays`, and `ThreeMonths` have no
/// Binance equivalent and return `None`, so the caller reports `NotSupported`
/// and dispatch falls through to the next routed provider.
pub(super) fn interval_code(interval: Interval) -> Option<&'static str> {
    Some(match interval {
        Interval::OneMinute => "1m",
        Interval::TwoMinutes => return None,
        Interval::FiveMinutes => "5m",
        Interval::FifteenMinutes => "15m",
        Interval::ThirtyMinutes => "30m",
        Interval::OneHour => "1h",
        Interval::NinetyMinutes => return None,
        Interval::OneDay => "1d",
        Interval::FiveDays => return None,
        Interval::OneWeek => "1w",
        Interval::OneMonth => "1M",
        Interval::ThreeMonths => return None,
        _ => return None,
    })
}

/// Turn Binance klines into canonical candles.
///
/// Binance timestamps candles in milliseconds; the canonical model uses
/// seconds. Volume is the base-asset amount, fractional part kept.
pub(super) fn to_candles(klines: Vec<Kline>) -> Vec<Candle> {
    klines
        .into_iter()
        .map(|k| {
            // Crypto has no corporate actions, so close is already adjusted.
            Candle::__new(
                k.open_time / 1_000,
                k.open,
                k.high,
                k.low,
                k.close,
                k.volume,
                Some(k.close),
                Some(Provider::Binance),
            )
        })
        .collect()
}

/// Assemble a [`Chart`] around a candle series.
pub(super) fn build_chart(
    symbol: &str,
    market: &str,
    candles: Vec<Candle>,
    interval: Option<Interval>,
    range: Option<TimeRange>,
) -> Chart {
    let quote_currency = symbols::split_pair(market)
        .map(|(_, quote)| quote.to_string())
        .or_else(|| {
            let (_, quote) = symbol.rsplit_once(['-', '/', '_'])?;
            Some(symbols::quote_asset(quote))
        });
    crypto_chart(&EXCHANGE, symbol, quote_currency, candles, interval, range)
}

/// Resolve the requested symbol to a Binance market, or explain why it can't
/// be: an unmappable symbol is an equity/index ticker that another provider
/// should serve, so it reports `NotSupported` rather than a hard failure.
fn market_for(symbol: &str, operation: Operation) -> Result<String> {
    symbols::parse_market(symbol).ok_or_else(|| operation.not_supported(Provider::Binance))
}

/// The start of the newest [`MAX_CANDLES`]-bar window ending at `end_ms`, or
/// `start_ms` when the whole window fits.
pub(super) fn capped_start(start_ms: i64, end_ms: i64, step_ms: i64) -> i64 {
    start_ms.max(end_ms - MAX_CANDLES * step_ms + 1)
}

/// Walk Binance's paginated kline endpoint forward from `start_ms` to `end_ms`.
pub(super) async fn collect_klines(
    client: &BinanceClient,
    market: &str,
    code: &str,
    step_ms: i64,
    start_ms: i64,
    end_ms: i64,
) -> Result<Vec<Kline>> {
    let mut cursor = start_ms;
    let mut out: Vec<Kline> = Vec::new();

    for _ in 0..MAX_PAGES {
        let page = client
            .klines(market, code, cursor, end_ms, MAX_KLINES)
            .await?;
        let Some(last) = page.last() else { break };
        // Binance's window is inclusive at both ends, so resume one step past
        // the last candle or the same page would repeat forever.
        cursor = last.open_time + step_ms;
        let full_page = page.len() as u32 == MAX_KLINES;
        out.extend(page);
        if !full_page || cursor > end_ms {
            break;
        }
    }
    Ok(out)
}

/// Fetch candles for `symbol` over `range` at `interval`, oldest first.
///
/// Returns at most 10,000 candles. A range that needs more keeps the newest
/// 10,000 and reports `range: None`, since the window served is shorter than
/// the one asked for.
pub(crate) async fn fetch_chart_response(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<Chart> {
    let market = market_for(symbol, Operation::Chart)?;
    let code =
        interval_code(interval).ok_or_else(|| Operation::Chart.not_supported(Provider::Binance))?;

    let end_ms = chrono::Utc::now().timestamp_millis();
    let start_ms = range_start(range, end_ms / 1_000) * 1_000;
    let step_ms = interval.duration_secs() * 1_000;
    let from_ms = capped_start(start_ms, end_ms, step_ms);
    let klines = collect_klines(&super::client()?, &market, code, step_ms, from_ms, end_ms).await?;

    Ok(build_chart(
        symbol,
        &market,
        to_candles(klines),
        Some(interval),
        (from_ms == start_ms).then_some(range),
    ))
}

/// Fetch candles for `symbol` between two unix-second timestamps, oldest
/// first.
///
/// Returns at most 10,000 candles. A window that needs more keeps the newest
/// 10,000, ending at `end`.
pub(crate) async fn fetch_chart_range_response(
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Chart> {
    let market = market_for(symbol, Operation::ChartRange)?;
    let code = interval_code(interval)
        .ok_or_else(|| Operation::ChartRange.not_supported(Provider::Binance))?;

    let step_ms = interval.duration_secs() * 1_000;
    let (start_ms, end_ms) = (start * 1_000, end * 1_000);
    let from_ms = capped_start(start_ms, end_ms, step_ms);
    let klines = collect_klines(&super::client()?, &market, code, step_ms, from_ms, end_ms).await?;
    Ok(build_chart(
        symbol,
        &market,
        to_candles(klines),
        Some(interval),
        None,
    ))
}
