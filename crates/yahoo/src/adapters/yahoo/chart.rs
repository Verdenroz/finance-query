use super::endpoints::api;
/// Chart data endpoint
///
/// Fetches historical price and volume data for a symbol.
use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_types::constants::{Interval, TimeRange};
use futures::stream::StreamExt;
use tracing::{debug, info};

const CHART_EVENTS: &str = "div|split|capitalGain";

/// 3650 days (~10 years; ignores leap years for simplicity).
/// Yahoo Finance truncates max-range daily/weekly responses, so we walk
/// the full history in chunks of this size. Drift across multi-decade
/// histories may add 1 extra request; correctness is preserved by the
/// dedup pass at the end of `fetch_max_chunked`.
const CHUNK_SIZE_SECONDS: i64 = 3650 * 24 * 60 * 60;

/// Yahoo rate-limits aggressively and chunk counts are typically 2-5, so a
/// higher cap buys nothing and risks 429s.
const MAX_CHUNK_CONCURRENCY: usize = 4;

/// Ceiling on Max-range chunk requests in flight across the whole process.
///
/// `buffer_unordered(MAX_CHUNK_CONCURRENCY)` bounds one chart's fan-out, but a
/// batch call already runs up to `Tickers::max_concurrency` charts at once, and
/// the two would multiply. This keeps the product bounded.
fn chunk_permits() -> &'static tokio::sync::Semaphore {
    static PERMITS: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    PERMITS.get_or_init(|| tokio::sync::Semaphore::new(MAX_CHUNK_CONCURRENCY * 2))
}

/// Days back Yahoo serves an intraday interval over, and the fixed ranges
/// within it, or `None` when it serves every range.
///
/// Yahoo keeps 1m bars for 30 days and serves 7 days of them per request,
/// other sub-hour bars for 60 days, and hourly bars for 730 days. A `range=`
/// outside those windows comes back 422.
fn intraday_window(interval: Interval) -> Option<(u32, &'static [TimeRange])> {
    match interval {
        Interval::OneMinute => Some((7, &[TimeRange::OneDay, TimeRange::FiveDays])),
        Interval::TwoMinutes
        | Interval::FiveMinutes
        | Interval::FifteenMinutes
        | Interval::ThirtyMinutes
        | Interval::NinetyMinutes => Some((
            60,
            &[TimeRange::OneDay, TimeRange::FiveDays, TimeRange::OneMonth],
        )),
        Interval::OneHour => Some((
            730,
            &[
                TimeRange::OneDay,
                TimeRange::FiveDays,
                TimeRange::OneMonth,
                TimeRange::ThreeMonths,
                TimeRange::SixMonths,
                TimeRange::OneYear,
                TimeRange::TwoYears,
            ],
        )),
        _ => None,
    }
}

/// `InvalidParameter` naming `range` for a pair Yahoo does not serve at `now`.
pub(crate) fn check_served(
    interval: Interval,
    range: TimeRange,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    use chrono::Datelike;
    let today = finance_query_base::support::calendar::new_york_date(now);
    let served = match intraday_window(interval) {
        None => true,
        Some((days, _)) if range == TimeRange::YearToDate => today.ordinal() <= days,
        Some((_, ranges)) => ranges.contains(&range),
    };
    if served {
        return Ok(());
    }
    Err(FinanceError::invalid_parameter(
        "range",
        format!("Yahoo does not serve {interval} bars over {range}"),
    ))
}

/// Days back from now Yahoo keeps an intraday interval's bars, or `None`
/// when it keeps the full history.
fn intraday_lookback(interval: Interval) -> Option<i64> {
    match interval {
        Interval::OneMinute => Some(30),
        Interval::TwoMinutes
        | Interval::FiveMinutes
        | Interval::FifteenMinutes
        | Interval::ThirtyMinutes
        | Interval::NinetyMinutes => Some(60),
        Interval::OneHour => Some(730),
        _ => None,
    }
}

/// `InvalidParameter` naming `start` when it falls before the bars Yahoo
/// keeps for `interval`, counted back from `now` in Unix seconds.
pub(crate) fn check_start_served(interval: Interval, start: i64, now: i64) -> Result<()> {
    let Some(days) = intraday_lookback(interval) else {
        return Ok(());
    };
    if start >= now - days * 86_400 {
        return Ok(());
    }
    Err(FinanceError::invalid_parameter(
        "start",
        format!("Yahoo keeps {interval} bars for the last {days} days only"),
    ))
}

/// Longest `period1` to `period2` span Yahoo serves 1m bars over in one request.
const ONE_MINUTE_MAX_SPAN_SECONDS: i64 = 8 * 86_400;

/// `InvalidParameter` naming `range` when `start` to `end` spans more 1m bars
/// than Yahoo serves per request.
pub(crate) fn check_span_served(interval: Interval, start: i64, end: i64) -> Result<()> {
    if interval != Interval::OneMinute || end - start <= ONE_MINUTE_MAX_SPAN_SECONDS {
        return Ok(());
    }
    Err(FinanceError::invalid_parameter(
        "range",
        format!("Yahoo serves at most 8 days of {interval} bars per request"),
    ))
}

/// Fetch chart data for a symbol
///
/// # Arguments
///
/// * `client` - The Yahoo Finance client
/// * `symbol` - Stock symbol (e.g., "AAPL")
/// * `interval` - Time interval between data points
/// * `range` - Time range to fetch data for
pub async fn fetch(
    client: &YahooClient,
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<serde_json::Value> {
    let symbol: &str = &super::common::validate_symbol(symbol)?;

    // Max range with daily/weekly intervals requires chunking into 10-year periods
    // because Yahoo Finance truncates the response for these combinations.
    if matches!(range, TimeRange::Max) && matches!(interval, Interval::OneDay) {
        return fetch_max_chunked(client, symbol, Interval::OneDay).await;
    }
    if matches!(range, TimeRange::Max) && matches!(interval, Interval::OneWeek) {
        return fetch_max_chunked(client, symbol, Interval::OneWeek).await;
    }

    fetch_direct(client, symbol, interval, range).await
}

/// Direct fetch without chunking (used for non-max ranges and as building block for chunking).
async fn fetch_direct(
    client: &YahooClient,
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<serde_json::Value> {
    info!(target: log_target!(),
        "Fetching chart for {} ({}, {})",
        symbol,
        interval.as_str(),
        range.as_str()
    );

    let url = api::chart(symbol);
    let params = [
        ("interval", interval.as_str()),
        ("range", range.as_str()),
        ("events", CHART_EVENTS),
    ];
    let response = client
        .request_with_params(&url, &params)
        .await
        .map_err(|e| e.with_symbol(symbol))?;

    YahooClient::json(response).await
}

/// Fetch entire history by chunking into 10-year periods.
///
/// Yahoo Finance truncates max-range responses for daily and weekly intervals.
/// This function first detects the stock's earliest date using monthly data,
/// then fetches daily/weekly data in 10-year chunks and merges them.
async fn fetch_max_chunked(
    client: &YahooClient,
    symbol: &str,
    interval: Interval,
) -> Result<serde_json::Value> {
    // Step 1: Detect earliest available date using monthly interval (always works with max)
    let earliest_data = fetch_direct(client, symbol, Interval::OneMonth, TimeRange::Max).await?;
    let earliest_timestamp = extract_earliest_timestamp(&earliest_data)?;

    debug!(target: log_target!(),
        "Detected earliest timestamp for {}: {} ({})",
        symbol,
        earliest_timestamp,
        chrono::DateTime::from_timestamp(earliest_timestamp, 0)
            .map(|dt| dt.to_rfc3339())
            .unwrap_or_else(|| "unknown".to_string())
    );

    // Step 2: Chunk into ~10-year periods
    let now = chrono::Utc::now().timestamp();
    let bounds = max_chunk_bounds(earliest_timestamp, now);

    let mut chunks: Vec<(i64, Result<serde_json::Value>)> =
        futures::stream::iter(bounds.into_iter().map(|(p1, p2)| async move {
            let _permit = chunk_permits().acquire().await;
            (p1, fetch_with_dates(client, symbol, interval, p1, p2).await)
        }))
        .buffer_unordered(MAX_CHUNK_CONCURRENCY)
        .collect()
        .await;

    // `buffer_unordered` completes out of order; the merge appends blindly and
    // the dedup only collapses *consecutive* duplicates, so restore chronology.
    chunks.sort_by_key(|(p1, _)| *p1);

    let mut merged_result = init_chart_response();
    for (_, chunk_data) in chunks {
        merge_chart_data(&mut merged_result, chunk_data?)?;
    }

    dedup_timestamps_in_place(&mut merged_result, interval == Interval::OneWeek)?;
    Ok(merged_result)
}

/// Materialize the `(period1, period2)` boundaries for a Max-range chunked fetch.
fn max_chunk_bounds(earliest: i64, now: i64) -> Vec<(i64, i64)> {
    let mut bounds = Vec::new();
    let mut period1 = earliest;

    loop {
        let period2 = (period1 + CHUNK_SIZE_SECONDS).min(now);
        bounds.push((period1, period2));

        if period2 >= now {
            break;
        }

        period1 = period2 + 1;
    }

    bounds
}

/// Extract the earliest timestamp from a chart response.
fn extract_earliest_timestamp(data: &serde_json::Value) -> Result<i64> {
    let timestamps = data
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(|r| r.as_array())
        .and_then(|arr| arr.first())
        .and_then(|result| result.get("timestamp"))
        .and_then(|t| t.as_array())
        .ok_or_else(|| {
            FinanceError::response_structure(
                "chart.result[0].timestamp",
                "Missing timestamp array in chart response",
            )
        })?;

    timestamps
        .iter()
        .filter_map(|v| v.as_i64())
        .min()
        .ok_or_else(|| {
            FinanceError::response_structure(
                "timestamp",
                "No valid timestamps found in chart response",
            )
        })
}

/// Initialize an empty chart response structure for merging chunks into.
fn init_chart_response() -> serde_json::Value {
    serde_json::json!({
        "chart": {
            "result": [{
                "meta": {},
                "timestamp": [],
                "indicators": {
                    "quote": [{
                        "open": [],
                        "high": [],
                        "low": [],
                        "close": [],
                        "volume": []
                    }],
                    "adjclose": [{
                        "adjclose": []
                    }]
                },
                "events": {}
            }],
            "error": null
        }
    })
}

/// Merge a chunk of chart data into the accumulated result.
fn merge_chart_data(merged: &mut serde_json::Value, chunk: serde_json::Value) -> Result<()> {
    let chunk_result = chunk
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(|r| r.as_array())
        .and_then(|arr| arr.first())
        .ok_or_else(|| {
            FinanceError::response_structure("chart.result", "Missing chart result in chunk")
        })?;

    let merged_result = merged
        .get_mut("chart")
        .and_then(|c| c.get_mut("result"))
        .and_then(|r| r.as_array_mut())
        .and_then(|arr| arr.first_mut())
        .ok_or_else(|| {
            FinanceError::response_structure("chart.result", "Invalid merged result structure")
        })?;

    // Copy meta from first chunk
    if merged_result
        .get("meta")
        .and_then(|m| m.as_object())
        .map(|o| o.is_empty())
        .unwrap_or(true)
        && let Some(meta) = chunk_result.get("meta")
    {
        merged_result["meta"] = meta.clone();
    }

    // Merge timestamps
    if let Some(chunk_timestamps) = chunk_result.get("timestamp").and_then(|t| t.as_array()) {
        let merged_timestamps = merged_result["timestamp"].as_array_mut().ok_or_else(|| {
            FinanceError::response_structure("timestamp", "Invalid timestamp array")
        })?;
        merged_timestamps.extend_from_slice(chunk_timestamps);
    }

    // Merge quote data (open, high, low, close, volume)
    if let Some(chunk_quote) = chunk_result
        .get("indicators")
        .and_then(|i| i.get("quote"))
        .and_then(|q| q.as_array())
        .and_then(|arr| arr.first())
    {
        let merged_quote = merged_result
            .get_mut("indicators")
            .and_then(|i| i.get_mut("quote"))
            .and_then(|q| q.as_array_mut())
            .and_then(|arr| arr.first_mut())
            .ok_or_else(|| {
                FinanceError::response_structure("indicators.quote", "Invalid quote structure")
            })?;

        for field in &["open", "high", "low", "close", "volume"] {
            if let Some(chunk_values) = chunk_quote.get(field).and_then(|v| v.as_array()) {
                let merged_values = merged_quote[field].as_array_mut().ok_or_else(|| {
                    FinanceError::response_structure(field.to_string(), "Invalid field array")
                })?;
                merged_values.extend_from_slice(chunk_values);
            }
        }
    }

    // Merge adjclose data
    if let Some(chunk_adjclose) = chunk_result
        .get("indicators")
        .and_then(|i| i.get("adjclose"))
        .and_then(|a| a.as_array())
        .and_then(|arr| arr.first())
        .and_then(|ac| ac.get("adjclose"))
        .and_then(|v| v.as_array())
    {
        let merged_adjclose = merged_result
            .get_mut("indicators")
            .and_then(|i| i.get_mut("adjclose"))
            .and_then(|a| a.as_array_mut())
            .and_then(|arr| arr.first_mut())
            .and_then(|ac| ac.get_mut("adjclose"))
            .and_then(|v| v.as_array_mut())
            .ok_or_else(|| {
                FinanceError::response_structure(
                    "indicators.adjclose",
                    "Invalid adjclose structure",
                )
            })?;
        merged_adjclose.extend_from_slice(chunk_adjclose);
    }

    // Merge events (dividends, splits, capitalGains)
    if let Some(chunk_events) = chunk_result.get("events") {
        let merged_events = merged_result.get_mut("events").ok_or_else(|| {
            FinanceError::response_structure("events", "Invalid events structure")
        })?;

        if let Some(chunk_events_obj) = chunk_events.as_object() {
            let merged_events_obj = merged_events.as_object_mut().ok_or_else(|| {
                FinanceError::response_structure("events", "Events is not an object")
            })?;

            for (event_type, event_data) in chunk_events_obj {
                if let Some(event_map) = event_data.as_object() {
                    let merged_event_map = merged_events_obj
                        .entry(event_type)
                        .or_insert_with(|| serde_json::json!({}))
                        .as_object_mut()
                        .ok_or_else(|| {
                            FinanceError::response_structure(
                                format!("events.{}", event_type),
                                "Event type is not an object",
                            )
                        })?;

                    for (key, value) in event_map {
                        merged_event_map.insert(key.clone(), value.clone());
                    }
                }
            }
        }
    }

    Ok(())
}

/// Collapse consecutive-duplicate timestamps (and the matching entries in all
/// parallel arrays) after merging chunked responses. Yahoo's daily/weekly
/// bars are monotonically non-decreasing per chunk, so duplicates only ever
/// arise at chunk boundaries. A single forward scan is sufficient.
///
/// With `combine`, copies of one bar are folded into a single OHLCV bar. Weekly
/// chunk cuts fall mid-week, so each copy holds only the days on its side of
/// the cut. Otherwise the copies are identical and the first is kept.
fn dedup_timestamps_in_place(merged: &mut serde_json::Value, combine: bool) -> Result<()> {
    let result = merged
        .get_mut("chart")
        .and_then(|c| c.get_mut("result"))
        .and_then(|r| r.as_array_mut())
        .and_then(|arr| arr.first_mut())
        .ok_or_else(|| {
            FinanceError::response_structure(
                "chart.result[0]",
                "merged structure missing chart.result[0]",
            )
        })?;

    let timestamps_owned: Vec<i64> = result
        .get("timestamp")
        .and_then(|t| t.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_i64()).collect())
        .unwrap_or_default();

    let mut groups: Vec<Vec<usize>> = Vec::with_capacity(timestamps_owned.len());
    let mut last: Option<i64> = None;
    for (i, &ts) in timestamps_owned.iter().enumerate() {
        match groups.last_mut() {
            Some(group) if Some(ts) == last => group.push(i),
            _ => groups.push(vec![i]),
        }
        last = Some(ts);
    }

    if groups.len() == timestamps_owned.len() {
        return Ok(());
    }

    let arrays_to_filter: &[(&[&str], Fold)] = &[
        (&["timestamp"], Fold::First),
        (&["indicators", "quote", "0", "open"], Fold::First),
        (&["indicators", "quote", "0", "high"], Fold::Max),
        (&["indicators", "quote", "0", "low"], Fold::Min),
        (&["indicators", "quote", "0", "close"], Fold::Last),
        (&["indicators", "quote", "0", "volume"], Fold::Sum),
        (&["indicators", "adjclose", "0", "adjclose"], Fold::Last),
    ];

    for (path, fold) in arrays_to_filter {
        if let Some(arr) = walk_to_array_mut(result, path) {
            let folded: Vec<serde_json::Value> = groups
                .iter()
                .filter_map(|group| {
                    let values: Vec<&serde_json::Value> =
                        group.iter().filter_map(|&i| arr.get(i)).collect();
                    if combine {
                        fold.apply(&values)
                    } else {
                        values.first().map(|v| (*v).clone())
                    }
                })
                .collect();
            *arr = folded;
        }
    }

    Ok(())
}

/// How the copies of one split bar combine into a single array entry.
#[derive(Clone, Copy)]
enum Fold {
    First,
    Max,
    Min,
    Last,
    Sum,
}

impl Fold {
    fn apply(self, values: &[&serde_json::Value]) -> Option<serde_json::Value> {
        let numbers = || values.iter().filter_map(|v| v.as_f64());
        let folded = match self {
            Fold::First => return values.first().map(|v| (*v).clone()),
            Fold::Last => {
                return values
                    .iter()
                    .rev()
                    .find(|v| !v.is_null())
                    .or(values.last())
                    .map(|v| (*v).clone());
            }
            Fold::Max => numbers().reduce(f64::max).map(serde_json::Value::from),
            Fold::Min => numbers().reduce(f64::min).map(serde_json::Value::from),
            Fold::Sum => values
                .iter()
                .filter_map(|v| v.as_i64())
                .reduce(|a, b| a + b)
                .map(serde_json::Value::from),
        };
        Some(folded.unwrap_or(serde_json::Value::Null))
    }
}

fn walk_to_array_mut<'a>(
    root: &'a mut serde_json::Value,
    path: &[&str],
) -> Option<&'a mut Vec<serde_json::Value>> {
    let mut cur: &mut serde_json::Value = root;
    for seg in path {
        cur = if let Ok(idx) = seg.parse::<usize>() {
            cur.get_mut(idx)?
        } else {
            cur.get_mut(*seg)?
        };
    }
    cur.as_array_mut()
}

/// Fetch chart data for a symbol using absolute date boundaries.
///
/// Uses Yahoo's `period1`/`period2` parameters instead of a relative range.
///
/// # Arguments
///
/// * `client` - The Yahoo Finance client
/// * `symbol` - Stock symbol (e.g., "AAPL")
/// * `interval` - Time interval between data points
/// * `start` - Start date as Unix timestamp (seconds)
/// * `end` - End date as Unix timestamp (seconds)
pub async fn fetch_with_dates(
    client: &YahooClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<serde_json::Value> {
    let symbol: &str = &super::common::validate_symbol(symbol)?;

    info!(target: log_target!(),
        "Fetching chart for {} ({}, period1={}, period2={})",
        symbol,
        interval.as_str(),
        start,
        end
    );

    let url = api::chart(symbol);
    let start_str = start.to_string();
    let end_str = end.to_string();
    let params = [
        ("interval", interval.as_str()),
        ("period1", start_str.as_str()),
        ("period2", end_str.as_str()),
        ("events", CHART_EVENTS),
    ];
    let response = client
        .request_with_params(&url, &params)
        .await
        .map_err(|e| e.with_symbol(symbol))?;

    YahooClient::json(response).await
}

/// Convert raw chart JSON into a canonical `Chart` model.
///
/// Parses the JSON response, extracts meta, candles, and constructs
/// a fully typed `Chart` struct with provider_id set.
pub(crate) fn parse_chart_data(
    json: serde_json::Value,
    symbol: &str,
) -> Result<finance_query_base::models::chart::Chart> {
    use finance_query_base::Provider;

    let chart_response =
        crate::adapters::yahoo::wire::ChartResponse::from_json(json).map_err(FinanceError::from)?;
    let results = chart_response
        .chart
        .result
        .ok_or_else(|| FinanceError::symbol_not_found(symbol, "no chart result"))?;
    let result = results
        .first()
        .ok_or_else(|| FinanceError::symbol_not_found(symbol, "empty chart results"))?;

    let meta = &result.meta;
    let candles: Vec<finance_query_base::models::chart::Candle> = result
        .to_candles()
        .into_iter()
        .map(|c| {
            finance_query_base::models::chart::Candle::__new(
                c.timestamp,
                c.open,
                c.high,
                c.low,
                c.close,
                c.volume,
                c.adj_close,
                Some(Provider::Yahoo),
            )
        })
        .collect();

    let chart_meta = init!(finance_query_base::models::chart::ChartMeta {
        provider_id: Some(Provider::Yahoo),
        ..meta.clone()
    });

    Ok(init!(finance_query_base::models::chart::Chart {
        symbol: symbol.to_string(),
        meta: chart_meta,
        candles,
        interval: None,
        range: None,
        provider_id: Some(Provider::Yahoo),
    }))
}

/// Fetch chart data and return a canonical `Chart` model.
///
/// Delegates to [`YahooClient::get_chart`] for non-max ranges. For max-range
/// daily/weekly requests, falls back to chunked fetching since Yahoo truncates
/// those responses.
pub async fn fetch_chart(
    client: &YahooClient,
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<finance_query_base::models::chart::Chart> {
    // Max range with daily/weekly intervals requires chunking
    if matches!(range, TimeRange::Max) && matches!(interval, Interval::OneDay | Interval::OneWeek) {
        let json = fetch(client, symbol, interval, range).await?;
        let mut chart = parse_chart_data(json, symbol)?;
        chart.interval = Some(interval);
        chart.range = Some(range);
        return Ok(chart);
    }
    client.get_chart(symbol, interval, range).await
}

/// Fetch chart data with absolute date boundaries and return a canonical `Chart` model.
pub async fn fetch_chart_with_dates(
    client: &YahooClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<finance_query_base::models::chart::Chart> {
    client.get_chart_range(symbol, interval, start, end).await
}

/// Fetch chart events (dividends, splits, capital gains) for a symbol.
///
/// Returns the canonical `ChartEvents` model extracted from the chart data.
pub async fn fetch_events(
    client: &YahooClient,
    symbol: &str,
) -> Result<finance_query_base::models::chart::events::ChartEvents> {
    use crate::adapters::yahoo::wire::ChartResponse;

    let json = fetch(client, symbol, Interval::OneDay, TimeRange::Max).await?;
    let chart_response = ChartResponse::from_json(json).map_err(FinanceError::from)?;
    let events = chart_response
        .chart
        .result
        .and_then(|mut r| r.pop())
        .and_then(|r| r.events)
        .unwrap_or_default();
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::config::ClientConfig;

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_chart() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let result = fetch(&client, "AAPL", Interval::OneDay, TimeRange::OneMonth).await;
        assert!(result.is_ok());
        let json = result.unwrap();
        assert!(json.get("chart").is_some());
    }

    fn day(s: &str) -> chrono::DateTime<chrono::Utc> {
        format!("{s}T12:00:00Z").parse().unwrap()
    }

    #[test]
    fn year_to_date_is_served_while_the_elapsed_days_fit_the_lookback() {
        assert!(
            check_served(
                Interval::FiveMinutes,
                TimeRange::YearToDate,
                day("2027-01-15")
            )
            .is_ok()
        );
        assert!(
            check_served(
                Interval::FiveMinutes,
                TimeRange::YearToDate,
                day("2027-03-15")
            )
            .is_err()
        );
        assert!(
            check_served(
                Interval::OneMinute,
                TimeRange::YearToDate,
                day("2027-01-05")
            )
            .is_ok()
        );
        assert!(
            check_served(
                Interval::OneMinute,
                TimeRange::YearToDate,
                day("2027-01-10")
            )
            .is_err()
        );
        assert!(check_served(Interval::OneHour, TimeRange::YearToDate, day("2026-12-31")).is_ok());
    }

    #[test]
    fn year_to_date_counts_the_new_york_days() {
        let evening = "2027-01-08T01:00:00Z".parse().unwrap();
        assert!(check_served(Interval::OneMinute, TimeRange::YearToDate, evening).is_ok());
    }

    #[test]
    fn served_pairs_pass_and_longer_intraday_ranges_fail() {
        assert!(check_served(Interval::OneMinute, TimeRange::FiveDays, day("2026-12-17")).is_ok());
        assert!(
            check_served(
                Interval::FifteenMinutes,
                TimeRange::OneMonth,
                day("2026-12-17")
            )
            .is_ok()
        );
        assert!(check_served(Interval::OneHour, TimeRange::TwoYears, day("2026-12-17")).is_ok());
        assert!(check_served(Interval::OneDay, TimeRange::Max, day("2026-12-17")).is_ok());
        assert!(check_served(Interval::OneMinute, TimeRange::OneMonth, day("2026-12-17")).is_err());
        assert!(
            check_served(
                Interval::ThirtyMinutes,
                TimeRange::ThreeMonths,
                day("2026-12-17")
            )
            .is_err()
        );
        assert!(check_served(Interval::OneHour, TimeRange::FiveYears, day("2026-12-17")).is_err());
    }

    fn epoch(s: &str) -> i64 {
        day(s)
            .date_naive()
            .and_time(chrono::NaiveTime::MIN)
            .and_utc()
            .timestamp()
    }

    #[test]
    fn start_dates_inside_the_intraday_lookback_pass_and_older_ones_fail() {
        let now = epoch("2026-12-17");
        let served = |interval, start| check_start_served(interval, epoch(start), now);
        assert!(served(Interval::OneMinute, "2026-11-17").is_ok());
        assert!(served(Interval::OneMinute, "2026-11-16").is_err());
        assert!(served(Interval::FiveMinutes, "2026-10-18").is_ok());
        assert!(served(Interval::NinetyMinutes, "2026-10-17").is_err());
        assert!(served(Interval::OneHour, "2024-12-17").is_ok());
        assert!(served(Interval::OneHour, "2024-12-16").is_err());
        assert!(served(Interval::OneDay, "1990-01-01").is_ok());
    }

    #[test]
    fn the_lookback_counts_back_from_the_current_instant() {
        let now = epoch("2026-12-17") + 12 * 3_600;
        let earliest = now - 30 * 86_400;
        assert!(check_start_served(Interval::OneMinute, earliest, now).is_ok());
        assert!(check_start_served(Interval::OneMinute, earliest - 3_600, now).is_err());
    }

    #[test]
    fn an_unserved_start_names_the_start_parameter() {
        let err = check_start_served(
            Interval::OneMinute,
            epoch("2026-10-01"),
            epoch("2026-12-17"),
        )
        .unwrap_err();
        assert!(
            matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "start"),
            "{err}"
        );
    }

    #[test]
    fn one_minute_spans_up_to_eight_days_pass_and_longer_ones_fail() {
        let start = epoch("2026-12-01");
        let eight_days = 8 * 86_400;
        assert!(check_span_served(Interval::OneMinute, start, start + eight_days).is_ok());
        assert!(check_span_served(Interval::OneMinute, start, start + eight_days + 60).is_err());
        assert!(check_span_served(Interval::FiveMinutes, start, start + 30 * 86_400).is_ok());
    }

    #[test]
    fn an_unserved_span_names_the_range_parameter() {
        let start = epoch("2026-12-01");
        let err = check_span_served(Interval::OneMinute, start, start + 9 * 86_400).unwrap_err();
        assert!(
            matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "range"),
            "{err}"
        );
    }

    #[test]
    fn test_extract_earliest_timestamp() {
        let data = serde_json::json!({
            "chart": {
                "result": [{
                    "timestamp": [1609459200, 1609545600, 1609632000]
                }]
            }
        });
        assert_eq!(extract_earliest_timestamp(&data).unwrap(), 1609459200);
    }

    #[test]
    fn test_extract_earliest_timestamp_missing() {
        let data = serde_json::json!({"chart": {"result": [{}]}});
        assert!(extract_earliest_timestamp(&data).is_err());
    }

    #[test]
    fn test_merge_chart_data() {
        let mut merged = init_chart_response();
        let chunk = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": {"symbol": "AAPL", "currency": "USD"},
                    "timestamp": [1609459200, 1609545600],
                    "indicators": {
                        "quote": [{
                            "open": [130.0, 131.0],
                            "high": [133.0, 134.0],
                            "low": [129.0, 130.0],
                            "close": [132.0, 133.0],
                            "volume": [100000000, 90000000]
                        }],
                        "adjclose": [{
                            "adjclose": [131.5, 132.5]
                        }]
                    },
                    "events": {
                        "dividends": {"1609459200": {"amount": 0.205}}
                    }
                }]
            }
        });

        merge_chart_data(&mut merged, chunk).unwrap();

        let result = &merged["chart"]["result"][0];
        assert_eq!(result["timestamp"].as_array().unwrap().len(), 2);
        assert_eq!(
            result["indicators"]["quote"][0]["open"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            result["indicators"]["adjclose"][0]["adjclose"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(result["meta"]["symbol"].as_str().unwrap(), "AAPL");
        assert!(result["events"]["dividends"]["1609459200"].is_object());

        // Merge a second chunk
        let chunk2 = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": {"symbol": "AAPL"},
                    "timestamp": [1609718400],
                    "indicators": {
                        "quote": [{
                            "open": [134.0],
                            "high": [136.0],
                            "low": [133.0],
                            "close": [135.0],
                            "volume": [80000000]
                        }],
                        "adjclose": [{
                            "adjclose": [134.5]
                        }]
                    },
                    "events": {}
                }]
            }
        });

        merge_chart_data(&mut merged, chunk2).unwrap();

        let result = &merged["chart"]["result"][0];
        assert_eq!(result["timestamp"].as_array().unwrap().len(), 3);
        assert_eq!(
            result["indicators"]["quote"][0]["close"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            result["indicators"]["adjclose"][0]["adjclose"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn chunk_bounds_cover_the_range_without_gaps() {
        // Reference implementation: the original sequential `loop` in
        // `fetch_max_chunked`, reproduced to pin the iteration count.
        fn reference_iteration_count(earliest: i64, now: i64) -> usize {
            let mut period1 = earliest;
            let mut count = 0usize;
            loop {
                let period2 = (period1 + CHUNK_SIZE_SECONDS).min(now);
                count += 1;
                if period2 >= now {
                    break;
                }
                period1 = period2 + 1;
            }
            count
        }

        let day = 24 * 60 * 60i64;
        let cases: [(i64, i64); 6] = [
            // Shorter than one chunk (~1 year).
            (1_000_000_000, 1_000_000_000 + 365 * day),
            // Exactly one chunk.
            (1_000_000_000, 1_000_000_000 + CHUNK_SIZE_SECONDS),
            // One chunk plus a one-second remainder.
            (1_000_000_000, 1_000_000_000 + CHUNK_SIZE_SECONDS + 1),
            // Several chunks plus a remainder (~34 years, AAPL-like history).
            (
                345_479_400,
                345_479_400 + 3 * CHUNK_SIZE_SECONDS + 500 * day,
            ),
            // Exactly several chunks (boundary arithmetic includes the +1 gaps).
            (0, 4 * CHUNK_SIZE_SECONDS),
            // Degenerate: earliest == now.
            (1_700_000_000, 1_700_000_000),
        ];

        for (earliest, now) in cases {
            let bounds = max_chunk_bounds(earliest, now);

            assert!(!bounds.is_empty(), "no bounds for ({earliest}, {now})");
            assert_eq!(
                bounds.len(),
                reference_iteration_count(earliest, now),
                "chunk count drifted for ({earliest}, {now})"
            );
            assert_eq!(
                bounds[0].0, earliest,
                "first bound must start at earliest for ({earliest}, {now})"
            );
            assert_eq!(
                bounds[bounds.len() - 1].1,
                now,
                "last bound must end at now for ({earliest}, {now})"
            );

            for w in bounds.windows(2) {
                let (prev_start, prev_end) = w[0];
                let (start, end) = w[1];
                assert!(prev_end > prev_start, "empty chunk in ({earliest}, {now})");
                assert!(end >= start, "inverted chunk in ({earliest}, {now})");
                // Successive chunks abut exactly: no gap in coverage (period2 is
                // inclusive, so the next chunk starts one second later) and no overlap.
                assert_eq!(
                    start,
                    prev_end + 1,
                    "gap or overlap between chunks for ({earliest}, {now})"
                );
                assert_eq!(
                    prev_end - prev_start,
                    CHUNK_SIZE_SECONDS,
                    "non-final chunk must be a full chunk for ({earliest}, {now})"
                );
            }

            let last = bounds[bounds.len() - 1];
            assert!(
                last.1 - last.0 <= CHUNK_SIZE_SECONDS,
                "final chunk exceeds chunk size for ({earliest}, {now})"
            );
        }
    }

    #[test]
    fn test_parse_chart_data_preserves_adj_close() {
        let json = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": {"symbol": "AAPL", "currency": "USD"},
                    "timestamp": [1609459200, 1609545600],
                    "indicators": {
                        "quote": [{
                            "open": [130.0, 131.0],
                            "high": [133.0, 134.0],
                            "low": [129.0, 130.0],
                            "close": [132.0, 133.0],
                            "volume": [100000000, 90000000]
                        }],
                        "adjclose": [{
                            "adjclose": [131.5, 132.5]
                        }]
                    }
                }]
            }
        });

        let chart = parse_chart_data(json, "AAPL").unwrap();
        assert_eq!(chart.candles[0].adj_close, Some(131.5));
        assert_eq!(chart.candles[1].adj_close, Some(132.5));
    }

    #[test]
    fn test_dedup_timestamps_in_place_removes_overlapping_entries() {
        let mut acc = init_chart_response();
        let chunk1 = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": {},
                    "timestamp": [100, 200, 300],
                    "indicators": {
                        "quote": [{
                            "open": [1.0, 2.0, 3.0],
                            "high": [1.0, 2.0, 3.0],
                            "low": [1.0, 2.0, 3.0],
                            "close": [1.0, 2.0, 3.0],
                            "volume": [10, 20, 30]
                        }],
                        "adjclose": [{ "adjclose": [1.0, 2.0, 3.0] }]
                    }
                }]
            }
        });
        let chunk2 = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": {},
                    "timestamp": [300, 400],
                    "indicators": {
                        "quote": [{
                            "open": [3.0, 4.0],
                            "high": [3.0, 4.0],
                            "low": [3.0, 4.0],
                            "close": [3.0, 4.0],
                            "volume": [30, 40]
                        }],
                        "adjclose": [{ "adjclose": [3.0, 4.0] }]
                    }
                }]
            }
        });

        merge_chart_data(&mut acc, chunk1).unwrap();
        merge_chart_data(&mut acc, chunk2).unwrap();
        dedup_timestamps_in_place(&mut acc, false).unwrap();

        let timestamps = acc["chart"]["result"][0]["timestamp"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect::<Vec<_>>();

        assert_eq!(timestamps, vec![100, 200, 300, 400]);

        // Parallel arrays should be the same length.
        let opens = acc["chart"]["result"][0]["indicators"]["quote"][0]["open"]
            .as_array()
            .unwrap()
            .len();
        let closes = acc["chart"]["result"][0]["indicators"]["quote"][0]["close"]
            .as_array()
            .unwrap()
            .len();
        let adjcloses = acc["chart"]["result"][0]["indicators"]["adjclose"][0]["adjclose"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(opens, 4);
        assert_eq!(closes, 4);
        assert_eq!(adjcloses, 4);
    }

    #[test]
    fn test_dedup_merges_split_weekly_bar_across_chunks() {
        let mut acc = init_chart_response();
        let chunk = |ts: serde_json::Value, o, h, l, c, v, a| {
            serde_json::json!({
                "chart": { "result": [{
                    "meta": {},
                    "timestamp": ts,
                    "indicators": {
                        "quote": [{ "open": o, "high": h, "low": l, "close": c, "volume": v }],
                        "adjclose": [{ "adjclose": a }]
                    }
                }]}
            })
        };
        merge_chart_data(
            &mut acc,
            chunk(
                serde_json::json!([100, 200]),
                serde_json::json!([1.0, 2.0]),
                serde_json::json!([1.5, 3.0]),
                serde_json::json!([0.5, 1.8]),
                serde_json::json!([1.2, 2.5]),
                serde_json::json!([10, 20]),
                serde_json::json!([1.1, 2.4]),
            ),
        )
        .unwrap();
        merge_chart_data(
            &mut acc,
            chunk(
                serde_json::json!([200, 300]),
                serde_json::json!([2.6, 4.0]),
                serde_json::json!([3.5, 4.5]),
                serde_json::json!([2.2, 3.9]),
                serde_json::json!([3.2, 4.2]),
                serde_json::json!([50, 60]),
                serde_json::json!([3.1, 4.1]),
            ),
        )
        .unwrap();
        dedup_timestamps_in_place(&mut acc, true).unwrap();

        let result = &acc["chart"]["result"][0];
        let quote = &result["indicators"]["quote"][0];
        assert_eq!(result["timestamp"], serde_json::json!([100, 200, 300]));
        assert_eq!(quote["open"], serde_json::json!([1.0, 2.0, 4.0]));
        assert_eq!(quote["high"], serde_json::json!([1.5, 3.5, 4.5]));
        assert_eq!(quote["low"], serde_json::json!([0.5, 1.8, 3.9]));
        assert_eq!(quote["close"], serde_json::json!([1.2, 3.2, 4.2]));
        assert_eq!(quote["volume"], serde_json::json!([10, 70, 60]));
        assert_eq!(
            result["indicators"]["adjclose"][0]["adjclose"],
            serde_json::json!([1.1, 3.1, 4.1])
        );
    }
}
