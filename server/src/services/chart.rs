use crate::cache::{self, Cache};
use finance_query::ticker_key;
use finance_query::{Interval, Ticker, Tickers, TimeRange};
use tracing::info;

use super::{ServiceError, ServiceResult};

/// Keep the events whose timestamp falls within `[start, end]`.
fn retain_within<T>(events: &mut Vec<T>, timestamp: impl Fn(&T) -> i64, start: i64, end: i64) {
    events.retain(|event| (start..=end).contains(&timestamp(event)));
}

fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Whether `chart` carries every event list the request asked for.
fn has_requested_events(chart: &serde_json::Value, events: bool) -> bool {
    !events
        || ["dividends", "splits", "capitalGains"]
            .iter()
            .all(|key| chart.get(key).is_some())
}

/// Fetch chart data, optionally with absolute date boundaries.
///
/// When `start` is `Some`, uses `chart_range` with absolute timestamps (not cached).
/// When `start` is `None`, uses the named `range` with Redis caching.
#[allow(clippy::too_many_arguments)]
pub async fn get_chart(
    cache: &Cache,
    symbol: &str,
    interval: Interval,
    range: TimeRange,
    start: Option<i64>,
    end: Option<i64>,
    events: bool,
    patterns: bool,
) -> ServiceResult {
    // Absolute date range path: not cached (unbounded key space)
    if let Some(start) = start {
        let end = end.unwrap_or_else(now_unix_secs);
        let symbol = symbol.to_string();
        let ticker = Ticker::new(&symbol).await?;
        let chart = ticker.chart_range(interval, start, end).await?;
        let mut json = serde_json::to_value(&chart).map_err(|e| Box::new(e) as ServiceError)?;

        if patterns && let serde_json::Value::Object(ref mut map) = json {
            let signals = finance_query::indicators::patterns(&chart.candles);
            map.insert(
                "patterns".to_string(),
                serde_json::to_value(signals).unwrap_or_default(),
            );
        }

        if events && let serde_json::Value::Object(ref mut map) = json {
            // Named ranges count back from today, so fetch every event and keep
            // the ones inside the requested window.
            let (div_res, splits_res, cg_res) = tokio::join!(
                ticker.dividends(TimeRange::Max),
                ticker.splits(TimeRange::Max),
                ticker.capital_gains(TimeRange::Max),
            );
            if let Ok(mut dividends) = div_res {
                retain_within(&mut dividends, |d| d.timestamp, start, end);
                map.insert(
                    "dividends".to_string(),
                    serde_json::to_value(dividends).unwrap_or_default(),
                );
            }
            if let Ok(mut splits) = splits_res {
                retain_within(&mut splits, |s| s.timestamp, start, end);
                map.insert(
                    "splits".to_string(),
                    serde_json::to_value(splits).unwrap_or_default(),
                );
            }
            if let Ok(mut capital_gains) = cg_res {
                retain_within(&mut capital_gains, |g| g.timestamp, start, end);
                map.insert(
                    "capitalGains".to_string(),
                    serde_json::to_value(capital_gains).unwrap_or_default(),
                );
            }
        }

        return Ok(json);
    }

    // Named range path: cached
    let events_str = if events { "1" } else { "0" };
    let patterns_str = if patterns { "1" } else { "0" };
    let cache_key = Cache::key(
        "chart",
        &[
            &*ticker_key(symbol),
            interval.as_str(),
            range.as_str(),
            events_str,
            patterns_str,
        ],
    );
    let symbol = symbol.to_string();

    cache
        .get_or_fetch_complete(
            &cache_key,
            cache::ttl::CHART,
            cache::is_market_open(),
            |chart| has_requested_events(chart, events),
            || async move {
                let ticker = Ticker::new(&symbol).await?;
                let chart = ticker.chart(interval, range).await?;
                let mut json =
                    serde_json::to_value(&chart).map_err(|e| Box::new(e) as ServiceError)?;

                if patterns && let serde_json::Value::Object(ref mut map) = json {
                    let signals = finance_query::indicators::patterns(&chart.candles);
                    map.insert(
                        "patterns".to_string(),
                        serde_json::to_value(signals).unwrap_or_default(),
                    );
                }

                if events && let serde_json::Value::Object(ref mut map) = json {
                    if let Ok(dividends) = ticker.dividends(range).await {
                        map.insert(
                            "dividends".to_string(),
                            serde_json::to_value(dividends).unwrap_or_default(),
                        );
                    }
                    if let Ok(splits) = ticker.splits(range).await {
                        map.insert(
                            "splits".to_string(),
                            serde_json::to_value(splits).unwrap_or_default(),
                        );
                    }
                    if let Ok(capital_gains) = ticker.capital_gains(range).await {
                        map.insert(
                            "capitalGains".to_string(),
                            serde_json::to_value(capital_gains).unwrap_or_default(),
                        );
                    }
                }
                Ok(json)
            },
        )
        .await
}

pub async fn get_batch_charts(
    cache: &Cache,
    symbols: Vec<&str>,
    interval: Interval,
    range: TimeRange,
    patterns: bool,
) -> ServiceResult {
    let mut symbols = symbols;
    symbols.sort();
    let patterns_str = if patterns { "1" } else { "0" };
    let symbols_key = Cache::symbols_key(&symbols);
    let cache_key = Cache::key(
        "charts",
        &[
            &symbols_key,
            interval.as_str(),
            range.as_str(),
            patterns_str,
        ],
    );

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::CHART,
            cache::is_market_open(),
            || async move {
                let tickers = Tickers::new(symbols).await?;
                let batch_response = tickers.charts(interval, range).await?;
                info!(
                    "Charts fetch complete: {} success, {} errors",
                    batch_response.success_count(),
                    batch_response.error_count()
                );

                let mut json = serde_json::to_value(&batch_response)
                    .map_err(|e| Box::new(e) as ServiceError)?;

                if patterns
                    && let serde_json::Value::Object(ref mut top) = json
                    && let Some(charts_val) = top.get_mut("charts")
                    && let serde_json::Value::Object(charts_map) = charts_val
                {
                    for (symbol, chart) in &batch_response.charts {
                        if let Some(chart_val) = charts_map.get_mut(symbol)
                            && let serde_json::Value::Object(m) = chart_val
                        {
                            let signals = finance_query::indicators::patterns(&chart.candles);
                            m.insert(
                                "patterns".to_string(),
                                serde_json::to_value(signals).unwrap_or_default(),
                            );
                        }
                    }
                }

                Ok(json)
            },
        )
        .await
}

pub async fn get_spark(
    cache: &Cache,
    symbols: Vec<&str>,
    interval: Interval,
    range: TimeRange,
) -> ServiceResult {
    let mut symbols = symbols;
    symbols.sort();
    let symbols_key = Cache::symbols_key(&symbols);
    let cache_key = Cache::key("spark", &[&symbols_key, interval.as_str(), range.as_str()]);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::SPARK,
            cache::is_market_open(),
            || async move {
                let tickers = Tickers::new(symbols).await?;
                let batch_response = tickers.sparks(interval, range).await?;
                info!(
                    "Spark fetch complete: {} success, {} errors",
                    batch_response.success_count(),
                    batch_response.error_count()
                );
                serde_json::to_value(&batch_response).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retain_within_keeps_only_the_requested_window() {
        let mut timestamps = vec![100, 199, 200, 250, 300, 301];

        retain_within(&mut timestamps, |&t| t, 200, 300);

        assert_eq!(timestamps, [200, 250, 300]);
    }

    #[test]
    fn a_chart_missing_requested_events_is_incomplete() {
        let failed = serde_json::json!({ "symbol": "AAPL", "candles": [] });
        assert!(!has_requested_events(&failed, true));
        assert!(has_requested_events(&failed, false));

        let empty = serde_json::json!({ "dividends": [], "splits": [], "capitalGains": [] });
        assert!(has_requested_events(&empty, true));
    }
}
