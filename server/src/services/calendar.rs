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
        .get_or_fetch_complete(
            &cache_key,
            cache::ttl::HISTORICAL,
            cache::is_market_open(),
            economic_loaded,
            || async move {
                let now = chrono::Utc::now();
                let horizon = chrono::TimeDelta::seconds(range.approx_duration_secs());
                let tickers = Tickers::new(symbols).await?;
                let calendar = tickers.calendar((now + horizon).date_naive()).await?;
                calendar_response(calendar)
            },
        )
        .await
}

/// Every event in `calendar`, sorted by timestamp.
fn all_events(calendar: BatchCalendarResponse) -> Vec<CalendarEvent> {
    let mut events: Vec<_> = calendar
        .events
        .into_iter()
        .flat_map(|(_, events)| events)
        .chain(calendar.economic)
        .collect();
    events.sort_by_key(|e| e.timestamp);
    events
}

fn calendar_response(calendar: BatchCalendarResponse) -> ServiceResult {
    let errors = serde_json::to_value(&calendar.errors)?;
    let economic_error = serde_json::to_value(&calendar.economic_error)?;
    let events = all_events(calendar);
    info!(
        "Calendar fetch complete: {} events, errors: {errors}",
        events.len()
    );
    Ok(serde_json::json!({
        "events": events,
        "errors": errors,
        "economicError": economic_error,
    }))
}

/// Whether the economic releases loaded or are not served, so the calendar may be cached.
fn economic_loaded(response: &serde_json::Value) -> bool {
    response["economicError"].is_null()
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
    fn symbol_and_economic_events_merge_in_time_order() {
        let calendar: BatchCalendarResponse = serde_json::from_value(json!({
            "events": {"AAPL": [event(99, Some("AAPL")), event(150, Some("AAPL"))]},
            "economic": [event(120, None), event(201, None)],
            "errors": {},
        }))
        .unwrap();

        let timestamps: Vec<i64> = all_events(calendar).iter().map(|e| e.timestamp).collect();

        assert_eq!(timestamps, [99, 120, 150, 201]);
    }

    #[test]
    fn a_calendar_whose_economic_releases_failed_is_not_cached() {
        let calendar: BatchCalendarResponse = serde_json::from_value(json!({
            "events": {"AAPL": [event(150, Some("AAPL"))]},
            "economic": [],
            "errors": {},
            "economicError": {"category": "timeout", "message": "timed out"},
        }))
        .unwrap();

        assert!(!economic_loaded(&calendar_response(calendar).unwrap()));
    }

    #[test]
    fn a_calendar_with_its_economic_releases_is_cacheable() {
        let calendar: BatchCalendarResponse = serde_json::from_value(json!({
            "events": {"AAPL": [event(150, Some("AAPL"))]},
            "economic": [event(120, None)],
            "errors": {},
        }))
        .unwrap();

        assert!(economic_loaded(&calendar_response(calendar).unwrap()));
    }

    #[test]
    fn a_calendar_with_a_failed_symbol_is_not_cached() {
        let calendar: BatchCalendarResponse = serde_json::from_value(json!({
            "events": {"AAPL": [event(150, Some("AAPL"))]},
            "economic": [],
            "errors": {"BADSYM": {"category": "not_found", "message": "not found"}},
        }))
        .unwrap();

        let response = calendar_response(calendar).unwrap();

        assert_eq!(
            cache::write_ttl(&response, cache::ttl::HISTORICAL, true),
            None
        );
    }
}
