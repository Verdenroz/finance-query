use crate::cache::{self, Cache};
use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};
use chrono_tz::America::New_York;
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
                let tickers = Tickers::new(symbols).await?;
                let calendar = tickers.calendar(until(Utc::now(), range)).await?;
                calendar_response(calendar)
            },
        )
        .await
}

/// Last day of the forward window `range` from `now`, on New York dates;
/// `ytd` runs to the end of the New York year.
fn until(now: DateTime<Utc>, range: TimeRange) -> NaiveDate {
    let today = now.with_timezone(&New_York).date_naive();
    match range {
        TimeRange::YearToDate => {
            NaiveDate::from_ymd_opt(today.year(), 12, 31).expect("every year has a December 31")
        }
        _ => today + TimeDelta::seconds(range.approx_duration_secs()),
    }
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

    fn at(instant: &str) -> DateTime<Utc> {
        instant.parse().unwrap()
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn the_window_ends_on_a_new_york_date() {
        let evening = at("2026-12-24T01:00:00Z");
        assert_eq!(until(evening, TimeRange::OneDay), date(2026, 12, 24));
        let new_years_eve = at("2027-01-01T02:00:00Z");
        assert_eq!(until(new_years_eve, TimeRange::FiveDays), date(2027, 1, 5));
    }

    #[test]
    fn ytd_runs_to_the_end_of_the_new_york_year() {
        let new_years_eve = at("2027-01-01T02:00:00Z");
        assert_eq!(
            until(new_years_eve, TimeRange::YearToDate),
            date(2026, 12, 31)
        );
        let spring = at("2026-03-10T15:00:00Z");
        assert_eq!(until(spring, TimeRange::YearToDate), date(2026, 12, 31));
    }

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
