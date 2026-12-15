//! Core stock time series endpoints: intraday, daily, weekly, monthly, quotes, search, market status.

use chrono::{Datelike, TimeZone};
use chrono_tz::Tz;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::calendar::market::{CalendarDetail, MarketCalendarEntry};
use finance_query_base::models::chart::{Candle, Chart};
use finance_query_base::models::quote::{FormattedValue, MarketState, Price, QuoteSummaryResponse};
use finance_query_base::providers::Operation;
use finance_query_base::support::common::dates::{epoch_day_of, midnight_epoch, parse_date};
use finance_query_base::support::common::percent::strip_percent;
use finance_query_base::{Interval, TimeRange};

use super::build_client;
use super::models::*;

/// Helper to parse OHLCV entries from an AV time series JSON response.
fn parse_time_series(
    json: &serde_json::Value,
    series_key: &str,
) -> Result<Vec<TimeSeriesEntryDTO>> {
    let series = json
        .as_object()
        .and_then(|obj| {
            obj.iter()
                .find(|(k, _)| k.contains(series_key) || k.starts_with("Time Series"))
                .map(|(_, v)| v)
        })
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            FinanceError::response_structure("Time Series", "Missing time series data in response")
        })?;

    let mut entries: Vec<TimeSeriesEntryDTO> = series
        .iter()
        .filter_map(|(timestamp, values)| {
            Some(TimeSeriesEntryDTO {
                timestamp: timestamp.clone(),
                open: values.get("1. open")?.as_str()?.parse().ok()?,
                high: values.get("2. high")?.as_str()?.parse().ok()?,
                low: values.get("3. low")?.as_str()?.parse().ok()?,
                close: values.get("4. close")?.as_str()?.parse().ok()?,
                volume: values.get("5. volume")?.as_str()?.parse().ok()?,
            })
        })
        .collect();

    entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    Ok(entries)
}

/// Helper to parse adjusted OHLCV entries.
fn parse_adjusted_time_series(
    json: &serde_json::Value,
    series_key: &str,
) -> Result<Vec<AdjustedTimeSeriesEntryDTO>> {
    let series = json
        .as_object()
        .and_then(|obj| {
            obj.iter()
                .find(|(k, _)| k.contains(series_key) || k.starts_with("Time Series"))
                .map(|(_, v)| v)
        })
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            FinanceError::response_structure(
                "Time Series",
                "Missing adjusted time series data in response",
            )
        })?;

    let mut entries: Vec<AdjustedTimeSeriesEntryDTO> = series
        .iter()
        .filter_map(|(timestamp, values)| {
            Some(AdjustedTimeSeriesEntryDTO {
                timestamp: timestamp.clone(),
                open: values.get("1. open")?.as_str()?.parse().ok()?,
                high: values.get("2. high")?.as_str()?.parse().ok()?,
                low: values.get("3. low")?.as_str()?.parse().ok()?,
                close: values.get("4. close")?.as_str()?.parse().ok()?,
                adjusted_close: values.get("5. adjusted close")?.as_str()?.parse().ok()?,
                volume: values.get("6. volume")?.as_str()?.parse().ok()?,
                dividend_amount: values
                    .get("7. dividend amount")
                    .and_then(|v| v.as_str()?.parse().ok())
                    .unwrap_or(0.0),
                split_coefficient: values
                    .get("8. split coefficient")
                    .and_then(|v| v.as_str()?.parse().ok()),
            })
        })
        .collect();

    entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    Ok(entries)
}

/// Extract symbol from AV Meta Data.
fn extract_symbol(json: &serde_json::Value) -> String {
    json.get("Meta Data")
        .and_then(|m| m.get("2. Symbol"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string()
}

/// Extract last refreshed from AV Meta Data.
fn extract_last_refreshed(json: &serde_json::Value) -> String {
    json.get("Meta Data")
        .and_then(|m| m.get("3. Last Refreshed"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// The "Time Zone" entry of AV Meta Data, whose numbered key differs per series.
fn extract_time_zone(json: &serde_json::Value) -> Option<String> {
    json.get("Meta Data")?
        .as_object()?
        .iter()
        .find(|(k, _)| k.ends_with("Time Zone"))?
        .1
        .as_str()
        .map(String::from)
}

/// Fetch intraday time series data.
///
/// Returns OHLCV data at the specified interval (1min, 5min, 15min, 30min, 60min).
///
/// # Arguments
///
/// * `symbol` - Ticker symbol (e.g., `"AAPL"`)
/// * `interval` - Time interval
/// * `output_size` - `None` for compact (100 points), or specify `OutputSize::Full`
pub async fn time_series_intraday(
    symbol: &str,
    interval: AvInterval,
    output_size: Option<OutputSize>,
) -> Result<TimeSeriesDTO> {
    let client = build_client()?;
    let mut params = vec![("symbol", symbol), ("interval", interval.as_str())];
    let os_str;
    if let Some(os) = output_size {
        os_str = os.as_str().to_string();
        params.push(("outputsize", &os_str));
    }
    let json = client.get("TIME_SERIES_INTRADAY", &params).await?;
    let entries = parse_time_series(&json, "Intraday")?;

    Ok(TimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

/// Fetch daily time series (raw, unadjusted).
pub async fn time_series_daily(
    symbol: &str,
    output_size: Option<OutputSize>,
) -> Result<TimeSeriesDTO> {
    let client = build_client()?;
    let mut params = vec![("symbol", symbol)];
    let os_str;
    if let Some(os) = output_size {
        os_str = os.as_str().to_string();
        params.push(("outputsize", &os_str));
    }
    let json = client.get("TIME_SERIES_DAILY", &params).await?;
    let entries = parse_time_series(&json, "Daily")?;

    Ok(TimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

/// Fetch weekly adjusted time series.
pub async fn time_series_weekly_adjusted(symbol: &str) -> Result<AdjustedTimeSeriesDTO> {
    let client = build_client()?;
    let json = client
        .get("TIME_SERIES_WEEKLY_ADJUSTED", &[("symbol", symbol)])
        .await?;
    let entries = parse_adjusted_time_series(&json, "Weekly")?;

    Ok(AdjustedTimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

/// Fetch monthly adjusted time series.
pub async fn time_series_monthly_adjusted(symbol: &str) -> Result<AdjustedTimeSeriesDTO> {
    let client = build_client()?;
    let json = client
        .get("TIME_SERIES_MONTHLY_ADJUSTED", &[("symbol", symbol)])
        .await?;
    let entries = parse_adjusted_time_series(&json, "Monthly")?;

    Ok(AdjustedTimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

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

    Ok(data
        .iter()
        .filter_map(|item| {
            Some(BulkQuoteDTO {
                symbol: item.get("symbol")?.as_str()?.to_string(),
                open: item.get("open").and_then(|v| v.as_str()?.parse().ok()),
                high: item.get("high").and_then(|v| v.as_str()?.parse().ok()),
                low: item.get("low").and_then(|v| v.as_str()?.parse().ok()),
                price: item.get("price").and_then(|v| v.as_str()?.parse().ok()),
                volume: item.get("volume").and_then(|v| v.as_str()?.parse().ok()),
                latest_trading_day: item
                    .get("latest_trading_day")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                previous_close: item
                    .get("previous_close")
                    .and_then(|v| v.as_str()?.parse().ok()),
                change: item.get("change").and_then(|v| v.as_str()?.parse().ok()),
                change_percent: item
                    .get("change_percent")
                    .and_then(|v| v.as_str())
                    .map(String::from),
            })
        })
        .collect())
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

/// Fetch canonical quote summaries for many symbols in one request.
///
/// Alpha Vantage's `REALTIME_BULK_QUOTES` takes up to 100 comma-separated
/// symbols, so an N-symbol batch costs one request instead of N, which matters on
/// the 25 req/day free tier. Note this endpoint is premium-only; on a free key
/// it errors and `ProviderSet` falls back to per-symbol fetches.
pub async fn fetch_quotes_batch_response(
    symbols: &[&str],
) -> Result<Vec<(String, QuoteSummaryResponse)>> {
    let joined = symbols.join(",");
    let quotes = realtime_bulk_quotes(&joined).await?;
    Ok(quotes
        .iter()
        .map(|q| (q.symbol.clone(), bulk_quote_to_canonical(q)))
        .collect())
}

/// The Alpha Vantage series that serves one chart interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Series {
    Intraday(AvInterval),
    Daily,
    Weekly,
    Monthly,
}

impl Series {
    fn for_interval(interval: Interval) -> Option<Self> {
        Some(match interval {
            Interval::OneMinute => Self::Intraday(AvInterval::OneMin),
            Interval::FiveMinutes => Self::Intraday(AvInterval::FiveMin),
            Interval::FifteenMinutes => Self::Intraday(AvInterval::FifteenMin),
            Interval::ThirtyMinutes => Self::Intraday(AvInterval::ThirtyMin),
            Interval::OneHour => Self::Intraday(AvInterval::SixtyMin),
            Interval::OneDay => Self::Daily,
            Interval::OneWeek => Self::Weekly,
            Interval::OneMonth => Self::Monthly,
            _ => return None,
        })
    }

    /// Whether the default compact output (the latest 100 bars) spans `secs`.
    /// Weekly and monthly series have no compact form.
    fn compact_spans(self, secs: i64) -> bool {
        let bar_secs = match self {
            Self::Intraday(AvInterval::OneMin) => 60,
            Self::Intraday(AvInterval::FiveMin) => 300,
            Self::Intraday(AvInterval::FifteenMin) => 900,
            Self::Intraday(AvInterval::ThirtyMin) => 1_800,
            Self::Intraday(AvInterval::SixtyMin) => 3_600,
            Self::Daily => 86_400,
            Self::Weekly | Self::Monthly => return true,
        };
        secs <= 100 * bar_secs
    }
}

async fn fetch_candles(symbol: &str, series: Series, full: bool) -> Result<Vec<Candle>> {
    let output_size = full.then_some(OutputSize::Full);
    Ok(match series {
        Series::Intraday(interval) => {
            let ts = time_series_intraday(symbol, interval, output_size).await?;
            entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
        // TIME_SERIES_DAILY_ADJUSTED is premium-only, and the free tier is the
        // expected configuration here, so daily bars carry no adj_close.
        Series::Daily => {
            let ts = time_series_daily(symbol, output_size).await?;
            entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
        Series::Weekly => {
            let ts = time_series_weekly_adjusted(symbol).await?;
            adjusted_entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
        Series::Monthly => {
            let ts = time_series_monthly_adjusted(symbol).await?;
            adjusted_entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
    })
}

/// Earliest timestamp `range` keeps, counted back from the newest bar so a range
/// requested outside trading hours still covers the latest session.
fn range_cutoff(range: TimeRange, newest: i64) -> Option<i64> {
    match range {
        TimeRange::Max => None,
        TimeRange::YearToDate => epoch_day_of(newest)
            .and_then(|day| day.with_ordinal(1))
            .map(midnight_epoch),
        _ => Some(newest - range.approx_duration_secs() + 1),
    }
}

fn trim_to_range(candles: Vec<Candle>, range: TimeRange) -> Vec<Candle> {
    let Some(cutoff) = candles
        .last()
        .and_then(|c| range_cutoff(range, c.timestamp))
    else {
        return candles;
    };
    candles
        .into_iter()
        .filter(|c| c.timestamp >= cutoff)
        .collect()
}

fn chart(
    symbol: &str,
    interval: Interval,
    range: Option<TimeRange>,
    candles: Vec<Candle>,
) -> Chart {
    init!(Chart {
        symbol: symbol.to_string(),
        meta: Default::default(),
        candles,
        interval: Some(interval),
        range,
        provider_id: Some(finance_query_base::Provider::AlphaVantage),
    })
}

/// Fetch canonical Chart from a symbol with interval/range.
pub async fn fetch_chart_response(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<Chart> {
    let series = Series::for_interval(interval).ok_or_else(|| {
        Operation::Chart.not_supported(finance_query_base::Provider::AlphaVantage)
    })?;
    let full = !series.compact_spans(range.approx_duration_secs());
    let candles = fetch_candles(symbol, series, full).await?;
    Ok(chart(
        symbol,
        interval,
        Some(range),
        trim_to_range(candles, range),
    ))
}

/// Fetch canonical Chart from a symbol with explicit date range.
pub async fn fetch_chart_range_response(
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Chart> {
    let series = Series::for_interval(interval).ok_or_else(|| {
        Operation::ChartRange.not_supported(finance_query_base::Provider::AlphaVantage)
    })?;
    let candles = fetch_candles(symbol, series, true)
        .await?
        .into_iter()
        .filter(|c| (start..=end).contains(&c.timestamp))
        .collect();
    Ok(chart(symbol, interval, None, candles))
}

fn adjusted_entries_to_candles(entries: Vec<AdjustedTimeSeriesEntryDTO>, zone: Tz) -> Vec<Candle> {
    let mut candles: Vec<Candle> = entries
        .into_iter()
        .filter_map(|bar| {
            Some(Candle::__new(
                parse_entry_timestamp(&bar.timestamp, zone)?,
                bar.open,
                bar.high,
                bar.low,
                bar.close,
                bar.volume,
                Some(bar.adjusted_close),
                Some(finance_query_base::Provider::AlphaVantage),
            ))
        })
        .collect();
    candles.sort_unstable_by_key(|c| c.timestamp);
    candles
}

/// Convert time series entries into canonical candles, ascending by timestamp.
///
/// The DTO layer sorts entries newest-first, but `BacktestEngine::run` rejects
/// candles that are not ascending, so the chart bridge normalises here.
fn entries_to_candles(entries: Vec<TimeSeriesEntryDTO>, zone: Tz) -> Vec<Candle> {
    let mut candles: Vec<Candle> = entries
        .into_iter()
        .filter_map(|bar| {
            Some(Candle::__new(
                parse_entry_timestamp(&bar.timestamp, zone)?,
                bar.open,
                bar.high,
                bar.low,
                bar.close,
                bar.volume,
                None,
                Some(finance_query_base::Provider::AlphaVantage),
            ))
        })
        .collect();
    candles.sort_unstable_by_key(|c| c.timestamp);
    candles
}

/// The zone a series' timestamps are written in; Alpha Vantage equity series are US/Eastern.
fn series_zone(time_zone: Option<&str>) -> Tz {
    time_zone
        .and_then(|z| z.parse().ok())
        .unwrap_or(chrono_tz::America::New_York)
}

/// Parse an Alpha Vantage time series key into a Unix timestamp.
///
/// Daily series are keyed `YYYY-MM-DD` and map to UTC midnight; intraday keys
/// carry a wall-clock time in `zone`.
fn parse_entry_timestamp(key: &str, zone: Tz) -> Option<i64> {
    match chrono::NaiveDateTime::parse_from_str(key, "%Y-%m-%d %H:%M:%S") {
        Ok(local) => zone
            .from_local_datetime(&local)
            .earliest()
            .map(|t| t.timestamp()),
        Err(_) => parse_date(key).map(midnight_epoch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn entry(timestamp: &str, close: f64) -> TimeSeriesEntryDTO {
        TimeSeriesEntryDTO {
            timestamp: timestamp.to_string(),
            open: close,
            high: close,
            low: close,
            close,
            volume: 1.0,
        }
    }

    #[test]
    fn entries_to_candles_sorts_newest_first_entries_ascending() {
        let candles = entries_to_candles(
            vec![
                entry("2024-01-04", 3.0),
                entry("2024-01-03", 2.0),
                entry("2024-01-02", 1.0),
            ],
            chrono_tz::America::New_York,
        );
        assert!(
            candles.windows(2).all(|w| w[0].timestamp <= w[1].timestamp),
            "candles must be ascending"
        );
        assert_eq!(candles[0].close, 1.0);
        assert_eq!(candles[2].close, 3.0);
    }

    #[test]
    fn intraday_keys_are_eastern_wall_clock_in_winter_and_summer() {
        let zone = series_zone(Some("US/Eastern"));
        let candles = entries_to_candles(
            vec![
                entry("2026-07-14 09:35:00", 2.0),
                entry("2026-01-02 09:30:00", 1.0),
            ],
            zone,
        );
        // 2026-01-02T14:30:00Z (EST, UTC-5) and 2026-07-14T13:35:00Z (EDT, UTC-4).
        assert_eq!(candles[0].timestamp, 1_767_364_200);
        assert_eq!(candles[1].timestamp, 1_784_036_100);
    }

    #[test]
    fn a_series_without_a_time_zone_is_read_as_new_york() {
        assert_eq!(series_zone(None), chrono_tz::America::New_York);
    }

    #[test]
    fn unparseable_keys_drop_the_bar() {
        let zone = chrono_tz::America::New_York;
        assert_eq!(parse_entry_timestamp("not-a-date", zone), None);
        assert_eq!(
            parse_entry_timestamp("2024-01-02", zone),
            Some(1_704_153_600)
        );
        assert!(entries_to_candles(vec![entry("not-a-date", 1.0)], zone).is_empty());
    }

    const DAILY_IBM: &str = r#"{
        "Meta Data": {
            "1. Information": "Daily Prices (open, high, low, close) and Volumes",
            "2. Symbol": "IBM",
            "3. Last Refreshed": "2026-12-14",
            "4. Output Size": "Compact",
            "5. Time Zone": "US/Eastern"
        },
        "Time Series (Daily)": {
            "2026-12-14": {"1. open": "275.0000", "2. high": "276.6700", "3. low": "270.0100", "4. close": "270.7500", "5. volume": "4958708"},
            "2026-12-11": {"1. open": "280.3100", "2. high": "282.7350", "3. low": "272.3800", "4. close": "275.3000", "5. volume": "8828517"},
            "2026-11-13": {"1. open": "250.1000", "2. high": "252.0000", "3. low": "248.5000", "4. close": "251.2000", "5. volume": "5120000"},
            "2026-10-01": {"1. open": "240.0000", "2. high": "243.0000", "3. low": "239.1000", "4. close": "242.5000", "5. volume": "4100000"}
        }
    }"#;

    async fn daily_mock(server: &mut mockito::Server, full: bool) -> mockito::Mock {
        let mut query = vec![mockito::Matcher::UrlEncoded(
            "function".into(),
            "TIME_SERIES_DAILY".into(),
        )];
        if full {
            query.push(mockito::Matcher::UrlEncoded(
                "outputsize".into(),
                "full".into(),
            ));
        }
        server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::AllOf(query))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(DAILY_IBM)
            .expect(1)
            .create_async()
            .await
    }

    #[tokio::test]
    async fn chart_trims_to_the_range_and_reports_interval_and_range() {
        let mut server = mockito::Server::new_async().await;
        let mock = daily_mock(&mut server, false).await;

        let chart = super::super::with_mock_server(
            &server.url(),
            fetch_chart_response("IBM", Interval::OneDay, TimeRange::OneMonth),
        )
        .await
        .unwrap();

        let days: Vec<i64> = chart.candles.iter().map(|c| c.timestamp).collect();
        // 2026-12-11 and 2026-12-14; the November and October bars fall outside one month.
        assert_eq!(days, vec![1_796_947_200, 1_797_206_400]);
        assert_eq!(chart.interval, Some(Interval::OneDay));
        assert_eq!(chart.range, Some(TimeRange::OneMonth));
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn chart_beyond_the_compact_window_requests_full_output() {
        let mut server = mockito::Server::new_async().await;
        let mock = daily_mock(&mut server, true).await;

        let chart = super::super::with_mock_server(
            &server.url(),
            fetch_chart_response("IBM", Interval::OneDay, TimeRange::OneYear),
        )
        .await
        .unwrap();

        assert_eq!(chart.candles.len(), 4);
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn chart_range_filters_by_timestamp_and_keeps_the_interval() {
        let mut server = mockito::Server::new_async().await;
        let mock = daily_mock(&mut server, true).await;

        let chart = super::super::with_mock_server(
            &server.url(),
            fetch_chart_range_response("IBM", Interval::OneDay, 1_794_528_000, 1_796_947_200),
        )
        .await
        .unwrap();

        assert_eq!(chart.candles.len(), 2);
        assert_eq!(chart.interval, Some(Interval::OneDay));
        assert_eq!(chart.range, None);
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn an_interval_without_a_series_is_not_supported() {
        for interval in [
            Interval::TwoMinutes,
            Interval::NinetyMinutes,
            Interval::FiveDays,
            Interval::ThreeMonths,
        ] {
            let err = fetch_chart_response("IBM", interval, TimeRange::OneMonth)
                .await
                .unwrap_err();
            assert!(
                matches!(err, FinanceError::NotSupported { .. }),
                "{interval:?}: {err}"
            );
        }
    }

    #[test]
    fn compact_output_spans_100_bars() {
        let five_min = Series::Intraday(AvInterval::FiveMin);
        assert!(five_min.compact_spans(TimeRange::OneDay.approx_duration_secs() / 3));
        assert!(!five_min.compact_spans(TimeRange::OneDay.approx_duration_secs()));
        assert!(Series::Daily.compact_spans(TimeRange::ThreeMonths.approx_duration_secs()));
        assert!(!Series::Daily.compact_spans(TimeRange::SixMonths.approx_duration_secs()));
        assert!(Series::Monthly.compact_spans(TimeRange::Max.approx_duration_secs()));
    }

    #[test]
    fn year_to_date_starts_on_january_first_of_the_newest_bar() {
        // 2026-12-14 00:00 UTC.
        assert_eq!(
            range_cutoff(TimeRange::YearToDate, 1_797_206_400),
            Some(1_767_225_600)
        );
        assert_eq!(range_cutoff(TimeRange::Max, 1_797_206_400), None);
    }

    #[tokio::test]
    async fn intraday_series_reads_the_meta_time_zone() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_INTRADAY".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{
                    "Meta Data": {
                        "1. Information": "Intraday (5min) open, high, low, close prices and volume",
                        "2. Symbol": "IBM",
                        "3. Last Refreshed": "2026-12-14 19:55:00",
                        "4. Interval": "5min",
                        "5. Output Size": "Compact",
                        "6. Time Zone": "US/Eastern"
                    },
                    "Time Series (5min)": {
                        "2026-12-14 19:55:00": {
                            "1. open": "271.2500",
                            "2. high": "271.2500",
                            "3. low": "271.2500",
                            "4. close": "271.2500",
                            "5. volume": "6"
                        }
                    }
                }"#,
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get(
                "TIME_SERIES_INTRADAY",
                &[("symbol", "IBM"), ("interval", "5min")],
            )
            .await
            .unwrap();
        let zone = series_zone(extract_time_zone(&json).as_deref());
        let candles = entries_to_candles(parse_time_series(&json, "5min").unwrap(), zone);
        // 19:55 EST is 2026-12-15T00:55:00Z.
        assert_eq!(candles[0].timestamp, 1_797_296_100);
    }

    #[test]
    fn test_parse_time_series_daily() {
        let json: serde_json::Value = serde_json::json!({
            "Meta Data": {
                "1. Information": "Daily Prices",
                "2. Symbol": "AAPL",
                "3. Last Refreshed": "2024-01-15"
            },
            "Time Series (Daily)": {
                "2024-01-15": {
                    "1. open": "185.0900",
                    "2. high": "187.0100",
                    "3. low": "184.3500",
                    "4. close": "186.1900",
                    "5. volume": "65076600"
                },
                "2024-01-12": {
                    "1. open": "186.0600",
                    "2. high": "186.7400",
                    "3. low": "185.1900",
                    "4. close": "185.5900",
                    "5. volume": "40434100"
                }
            }
        });

        let entries = parse_time_series(&json, "Daily").unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].timestamp, "2024-01-15");
        assert!((entries[0].open - 185.09).abs() < 0.01);
        assert!((entries[0].close - 186.19).abs() < 0.01);
        assert!((entries[0].volume - 65076600.0).abs() < 1.0);
    }

    #[test]
    fn test_parse_adjusted_time_series() {
        let json: serde_json::Value = serde_json::json!({
            "Meta Data": {
                "2. Symbol": "AAPL",
                "3. Last Refreshed": "2024-01-15"
            },
            "Time Series (Daily)": {
                "2024-01-15": {
                    "1. open": "185.09",
                    "2. high": "187.01",
                    "3. low": "184.35",
                    "4. close": "186.19",
                    "5. adjusted close": "186.19",
                    "6. volume": "65076600",
                    "7. dividend amount": "0.24",
                    "8. split coefficient": "1.0"
                }
            }
        });

        let entries = parse_adjusted_time_series(&json, "Daily").unwrap();
        assert_eq!(entries.len(), 1);
        assert!((entries[0].adjusted_close - 186.19).abs() < 0.01);
        assert!((entries[0].dividend_amount - 0.24).abs() < 0.01);
        assert_eq!(entries[0].split_coefficient, Some(1.0));
    }

    #[test]
    fn test_extract_symbol() {
        let json = serde_json::json!({
            "Meta Data": { "2. Symbol": "MSFT" }
        });
        assert_eq!(extract_symbol(&json), "MSFT");
    }

    #[test]
    fn test_parse_time_series_missing_data() {
        let json = serde_json::json!({"Meta Data": {}});
        assert!(parse_time_series(&json, "Daily").is_err());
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
    async fn test_daily_time_series_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_DAILY".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Meta Data": {
                        "1. Information": "Daily Prices (open, high, low, close) for AAPL",
                        "2. Symbol": "AAPL",
                        "3. Last Refreshed": "2024-01-15",
                        "4. Output Size": "Compact",
                        "5. Time Zone": "US/Eastern"
                    },
                    "Time Series (Daily)": {
                        "2024-01-15": {
                            "1. open": "185.09",
                            "2. high": "187.01",
                            "3. low": "184.35",
                            "4. close": "186.19",
                            "5. volume": "65076600"
                        },
                        "2024-01-12": {
                            "1. open": "186.06",
                            "2. high": "186.74",
                            "3. low": "185.19",
                            "4. close": "185.59",
                            "5. volume": "40434100"
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get("TIME_SERIES_DAILY", &[("symbol", "AAPL")])
            .await
            .unwrap();

        let entries = parse_time_series(&json, "Daily").unwrap();
        assert_eq!(entries.len(), 2);

        let symbol = extract_symbol(&json);
        assert_eq!(symbol, "AAPL");
    }

    #[tokio::test]
    async fn test_weekly_time_series_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_WEEKLY".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Meta Data": {
                        "2. Symbol": "AAPL",
                        "3. Last Refreshed": "2024-01-12"
                    },
                    "Weekly Time Series": {
                        "2024-01-12": {
                            "1. open": "186.06",
                            "2. high": "187.01",
                            "3. low": "184.35",
                            "4. close": "185.59",
                            "5. volume": "180000000"
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get("TIME_SERIES_WEEKLY", &[("symbol", "AAPL")])
            .await
            .unwrap();

        let entries = parse_time_series(&json, "Weekly").unwrap();
        assert_eq!(entries.len(), 1);
        assert!((entries[0].close - 185.59).abs() < 1e-9);
    }

    #[tokio::test]
    async fn test_monthly_time_series_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_MONTHLY".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Meta Data": {
                        "2. Symbol": "AAPL",
                        "3. Last Refreshed": "2024-01-31"
                    },
                    "Monthly Time Series": {
                        "2024-01-31": {
                            "1. open": "185.09",
                            "2. high": "195.00",
                            "3. low": "180.00",
                            "4. close": "192.42",
                            "5. volume": "800000000"
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get("TIME_SERIES_MONTHLY", &[("symbol", "AAPL")])
            .await
            .unwrap();

        let entries = parse_time_series(&json, "Monthly").unwrap();
        assert_eq!(entries.len(), 1);
        assert!((entries[0].close - 192.42).abs() < 1e-9);
    }
}
