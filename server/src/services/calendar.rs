use crate::cache::{self, Cache};
use finance_query::{BatchCalendarResponse, CalendarEvent, Tickers, TimeRange};
use tracing::info;

use super::{ServiceError, ServiceResult};

/// Aggregate upcoming financial events (earnings, dividends, options
/// expirations, and, when `FRED_API_KEY` is set, economic releases) across
/// the given symbols into a single time-sorted list.
pub async fn get_calendar(
    cache: &Cache,
    symbols: Vec<&str>,
    range: TimeRange,
    range_str: &str,
) -> ServiceResult {
    let mut symbols = symbols;
    symbols.sort();
    let symbols_key = Cache::symbols_key(&symbols);
    let cache_key = Cache::key("calendar", &[&symbols_key, range_str]);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::HISTORICAL,
            cache::is_market_open(),
            || async move {
                let now = chrono::Utc::now();
                let horizon = chrono::TimeDelta::seconds(range.approx_duration_secs());
                let tickers = Tickers::new(symbols).await?;
                let calendar = tickers.calendar((now + horizon).date_naive()).await?;
                let events = events_between(calendar, now.timestamp(), (now + horizon).timestamp());
                info!("Calendar fetch complete: {} events", events.len());
                serde_json::to_value(&events).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

/// Every event in `calendar` timestamped in `[start, end]`, sorted by timestamp.
fn events_between(calendar: BatchCalendarResponse, start: i64, end: i64) -> Vec<CalendarEvent> {
    let mut events: Vec<_> = calendar
        .events
        .into_iter()
        .flat_map(|(_, events)| events)
        .chain(calendar.economic)
        .filter(|e| (start..=end).contains(&e.timestamp))
        .collect();
    events.sort_by_key(|e| e.timestamp);
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(timestamp: i64, symbol: Option<&str>) -> serde_json::Value {
        json!({
            "timestamp": timestamp,
            "date": "2026-01-01",
            "symbol": symbol,
            "event": {"type": "options_expiration", "contractCount": null},
        })
    }

    #[test]
    fn events_outside_the_range_window_are_dropped() {
        let calendar: BatchCalendarResponse = serde_json::from_value(json!({
            "events": {"AAPL": [event(99, Some("AAPL")), event(150, Some("AAPL"))]},
            "economic": [event(120, None), event(201, None)],
            "errors": {},
        }))
        .unwrap();

        let timestamps: Vec<i64> = events_between(calendar, 100, 200)
            .iter()
            .map(|e| e.timestamp)
            .collect();

        assert_eq!(timestamps, [120, 150]);
    }
}
