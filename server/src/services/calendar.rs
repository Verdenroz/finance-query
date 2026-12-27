use crate::cache::{self, Cache};
use finance_query::{BatchCalendarResponse, CalendarEvent, Tickers, TimeRange};
use tracing::info;

use super::ServiceResult;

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
    let cache_key = Cache::batch_key("calendar", &symbols, &[range_str]);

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
                calendar_response(calendar, window_start(now), (now + horizon).timestamp())
            },
        )
        .await
}

/// Midnight UTC of today's New York date, the stamp an event dated today carries.
fn window_start(now: chrono::DateTime<chrono::Utc>) -> i64 {
    now.with_timezone(&chrono_tz::America::New_York)
        .date_naive()
        .and_time(chrono::NaiveTime::MIN)
        .and_utc()
        .timestamp()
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

fn calendar_response(calendar: BatchCalendarResponse, start: i64, end: i64) -> ServiceResult {
    let errors = serde_json::to_value(&calendar.errors)?;
    let events = events_between(calendar, start, end);
    info!(
        "Calendar fetch complete: {} events, errors: {errors}",
        events.len()
    );
    Ok(serde_json::json!({ "events": events, "errors": errors }))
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

    #[test]
    fn the_window_opens_at_midnight_of_the_new_york_date() {
        let evening_in_new_york = "2026-12-27T02:00:00Z".parse().unwrap();
        let midnight = "2026-12-26T00:00:00Z"
            .parse::<chrono::DateTime<chrono::Utc>>()
            .unwrap()
            .timestamp();

        assert_eq!(window_start(evening_in_new_york), midnight);
    }

    #[test]
    fn a_calendar_with_a_failed_symbol_is_not_cached() {
        let calendar: BatchCalendarResponse = serde_json::from_value(json!({
            "events": {"AAPL": [event(150, Some("AAPL"))]},
            "economic": [],
            "errors": {"BADSYM": {"category": "not_found", "message": "not found"}},
        }))
        .unwrap();

        let response = calendar_response(calendar, 100, 200).unwrap();

        assert_eq!(
            cache::write_ttl(&response, cache::ttl::HISTORICAL, true),
            None
        );
    }
}
