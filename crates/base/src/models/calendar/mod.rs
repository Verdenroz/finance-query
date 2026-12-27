//! Financial event calendar models.
//!
//! A [`CalendarEvent`](crate::CalendarEvent) is a single upcoming financial event: earnings,
//! ex-dividend/dividend-payment, options expiration, or (with the `fred`
//! feature) a market-wide economic-data release.
//!
//! Construct calendars via `Ticker::calendar` and
//! `Tickers::calendar`.

/// One nullable column of a detail enum's field, `None` for the variants without it.
#[cfg(feature = "dataframe")]
macro_rules! payload_column {
    ($rows:expr, $detail:ident, $kind:ident, $field:ident: $ty:ty, $($variant:ident)|+) => {
        ::polars::prelude::Column::from(::polars::prelude::Series::new(
            stringify!($field).into(),
            $rows
                .iter()
                .map(|row| match &row.$detail {
                    $($kind::$variant { $field, .. })|+ => $field.clone(),
                    _ => None,
                })
                .collect::<Vec<Option<$ty>>>(),
        ))
    };
}

/// Market-wide calendars routed through `Capability::CALENDAR`.
pub mod market;

#[cfg(feature = "alphavantage")]
mod earnings_entry;
#[cfg(feature = "alphavantage")]
mod ipo_entry;
#[cfg(feature = "alphavantage")]
pub use earnings_entry::EarningsCalendarEntry;
#[cfg(feature = "alphavantage")]
pub use ipo_entry::IpoCalendarEntry;

pub(crate) mod release;

use chrono::{DateTime, NaiveDate, Utc};
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use crate::kit::common::dates::{epoch_day_of, midnight_epoch};
use crate::models::options::Options;
use crate::models::quote::{CalendarEvents, DefaultKeyStatistics};

/// A single upcoming financial event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CalendarEvent {
    /// Unix timestamp (seconds) when the event occurs.
    pub timestamp: i64,
    /// UTC calendar day of the event.
    pub date: NaiveDate,
    /// Ticker symbol this event belongs to. `None` for market-wide events.
    pub symbol: Option<String>,
    /// The specific event.
    pub event: EventKind,
}

/// The kind of financial event, with its event-specific payload.
///
/// Each variant is non-exhaustive: match it with `..`, and build one only
/// inside the library.
///
/// ```compile_fail
/// let _ = finance_query_base::models::calendar::EventKind::ExDividend { amount: None };
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all_fields = "camelCase")]
#[non_exhaustive]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    /// Upcoming earnings report with analyst estimate data.
    #[non_exhaustive]
    Earnings {
        /// Low analyst EPS estimate for the quarter.
        eps_estimate_low: Option<f64>,
        /// Average analyst EPS estimate for the quarter.
        eps_estimate_avg: Option<f64>,
        /// High analyst EPS estimate for the quarter.
        eps_estimate_high: Option<f64>,
        /// Average analyst revenue estimate for the quarter.
        revenue_estimate_avg: Option<i64>,
        /// Whether the provider marks the date as an estimate rather than
        /// confirmed. `None` when the provider does not say.
        is_estimate: Option<bool>,
    },
    /// Ex-dividend date: shares must be held before this date to receive the dividend.
    #[non_exhaustive]
    ExDividend {
        /// Most recent declared dividend per share. The upcoming amount may differ.
        amount: Option<f64>,
    },
    /// Dividend payment date: cash arrives in the account.
    #[non_exhaustive]
    DividendPayment {
        /// Most recent declared dividend per share. The upcoming amount may differ.
        amount: Option<f64>,
    },
    /// Standard monthly options expiration (3rd Friday) for this ticker.
    ///
    /// Only standard monthly expirations are surfaced. Daily and weekly
    /// expirations are omitted to keep the calendar focused on the dates that
    /// carry meaningful open interest.
    #[non_exhaustive]
    OptionsExpiration {
        /// Number of listed contracts (calls + puts) expiring on this date.
        /// Loaded for monthly expirations inside the requested window only;
        /// `None` when that chain could not be fetched.
        contract_count: Option<usize>,
    },
    /// Economic data release.
    #[non_exhaustive]
    EconomicRelease {
        /// Human-readable release name (e.g. "Consumer Price Index").
        name: String,
        /// FRED release identifier.
        release_id: i64,
    },
}

impl CalendarEvent {
    /// Construct an event, deriving the date from the timestamp. `None` when
    /// the timestamp has no calendar day.
    #[doc(hidden)]
    pub fn new(timestamp: i64, symbol: Option<String>, event: EventKind) -> Option<Self> {
        Some(Self {
            timestamp,
            date: epoch_day_of(timestamp)?,
            symbol,
            event,
        })
    }
}

#[cfg(feature = "dataframe")]
impl finance_query_types::FrameEnum for EventKind {
    const VARIANTS: &'static [&'static str] = &[
        "earnings",
        "ex_dividend",
        "dividend_payment",
        "options_expiration",
        "economic_release",
    ];

    fn frame_value(&self) -> &'static str {
        match self {
            Self::Earnings { .. } => "earnings",
            Self::ExDividend { .. } => "ex_dividend",
            Self::DividendPayment { .. } => "dividend_payment",
            Self::OptionsExpiration { .. } => "options_expiration",
            Self::EconomicRelease { .. } => "economic_release",
        }
    }
}

#[cfg(feature = "dataframe")]
impl CalendarEvent {
    /// Converts the events to a polars DataFrame, one row per event.
    ///
    /// Columns are `timestamp` (`Datetime(us, UTC)`), `date` (`Date`), `symbol` (string)
    /// and `event_type` (an enum of the event kinds), then one nullable column per payload field
    /// (`eps_estimate_low`, `eps_estimate_avg`, `eps_estimate_high`,
    /// `revenue_estimate_avg`, `is_estimate`, `amount`, `contract_count`, `name`
    /// and `release_id`), null for the event types without it.
    pub fn vec_to_dataframe(
        events: &[Self],
    ) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use crate::__dataframe::{EpochUnit, enum_column, epoch_datetime, naive_date};
        use polars::prelude::*;

        let (name, release_id) = release_fields(events);
        DataFrame::new(
            events.len(),
            vec![
                epoch_datetime(
                    "timestamp".into(),
                    EpochUnit::Seconds,
                    false,
                    events.iter().map(|e| Some(e.timestamp)),
                ),
                naive_date("date".into(), events.iter().map(|e| Some(&e.date))),
                Series::new(
                    "symbol".into(),
                    events
                        .iter()
                        .map(|e| e.symbol.as_deref())
                        .collect::<Vec<_>>(),
                )
                .into(),
                enum_column("event_type".into(), events.iter().map(|e| Some(&e.event)))?,
                payload_column!(events, event, EventKind, eps_estimate_low: f64, Earnings),
                payload_column!(events, event, EventKind, eps_estimate_avg: f64, Earnings),
                payload_column!(events, event, EventKind, eps_estimate_high: f64, Earnings),
                payload_column!(events, event, EventKind, revenue_estimate_avg: i64, Earnings),
                payload_column!(events, event, EventKind, is_estimate: bool, Earnings),
                payload_column!(events, event, EventKind, amount: f64, ExDividend | DividendPayment),
                Series::new(
                    "contract_count".into(),
                    events
                        .iter()
                        .map(|e| match &e.event {
                            EventKind::OptionsExpiration { contract_count } => {
                                contract_count.map(|n| n as u64)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>(),
                )
                .into(),
                Series::new("name".into(), name).into(),
                Series::new("release_id".into(), release_id).into(),
            ],
        )
    }

    /// Converts this event to a one-row polars DataFrame; see [`vec_to_dataframe`](Self::vec_to_dataframe).
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        Self::vec_to_dataframe(std::slice::from_ref(self))
    }
}

#[cfg(feature = "dataframe")]
fn release_fields(events: &[CalendarEvent]) -> (Vec<Option<&str>>, Vec<Option<i64>>) {
    events
        .iter()
        .map(|e| match &e.event {
            EventKind::EconomicRelease { name, release_id } => {
                (Some(name.as_str()), Some(*release_id))
            }
            _ => (None, None),
        })
        .unzip()
}

/// Most recent declared per-share dividend from the quote's key statistics.
#[doc(hidden)]
pub fn last_dividend_value(stats: &DefaultKeyStatistics) -> Option<f64> {
    stats.last_dividend_value.as_ref()?.raw.filter(|&v| v > 0.0)
}

/// Monthly expirations inside `window` whose chain is not yet loaded in `options`.
#[doc(hidden)]
pub fn uncounted_monthly_expirations(options: &Options, window: (i64, i64)) -> Vec<i64> {
    let counts = options.contract_counts();
    options
        .expiration_dates()
        .into_iter()
        .filter_map(|date| {
            let ts = midnight_epoch(date);
            (ts >= window.0
                && ts <= window.1
                && is_monthly_expiration(ts)
                && !counts.contains_key(&date))
            .then_some(ts)
        })
        .collect()
}

/// Build the per-symbol calendar events from already-fetched data.
///
/// Pure and synchronous: callers fetch `calendar` (the `calendarEvents` quote
/// module) and `options` once, then hand them here. `dividend_amount` is the
/// most recent declared per-share dividend, reported for the upcoming ex-dividend and
/// payment dates because Yahoo publishes no forward amount. `extra_chains` are
/// chains fetched for further expirations, merged into the contract counts. Only events whose timestamp
/// falls within `window` (`[start, end]`, inclusive) are emitted. The result is
/// not sorted. Callers merge across symbols and sort once.
#[doc(hidden)]
pub fn build_symbol_events(
    symbol: &str,
    calendar: Option<&CalendarEvents>,
    options: Option<&Options>,
    extra_chains: &[Options],
    dividend_amount: Option<f64>,
    window: (i64, i64),
) -> Vec<CalendarEvent> {
    let (start, end) = window;
    let in_window = |ts: i64| ts >= start && ts <= end;
    let mut events = Vec::new();

    if let Some(cal) = calendar {
        if let Some(earnings) = &cal.earnings {
            let eps_estimate_low = earnings.earnings_low.as_ref().and_then(|v| v.raw);
            let eps_estimate_avg = earnings.earnings_average.as_ref().and_then(|v| v.raw);
            let eps_estimate_high = earnings.earnings_high.as_ref().and_then(|v| v.raw);
            let revenue_estimate_avg = earnings.revenue_average.as_ref().and_then(|v| v.raw);
            let is_estimate = earnings.is_earnings_date_estimate;
            // An estimated date arrives as a two-date window (earliest and
            // latest expected day) for one report, so emit only its first day
            // that falls in range.
            if let Some(dates) = &earnings.earnings_date
                && let Some(ts) = dates
                    .iter()
                    .filter_map(|d| d.raw)
                    .filter(|&ts| in_window(ts))
                    .min()
            {
                events.extend(CalendarEvent::new(
                    ts,
                    Some(symbol.to_string()),
                    EventKind::Earnings {
                        eps_estimate_low,
                        eps_estimate_avg,
                        eps_estimate_high,
                        revenue_estimate_avg,
                        is_estimate,
                    },
                ));
            }
        }

        if let Some(ts) = cal.ex_dividend_timestamp().filter(|&ts| in_window(ts)) {
            events.extend(CalendarEvent::new(
                ts,
                Some(symbol.to_string()),
                EventKind::ExDividend {
                    amount: dividend_amount,
                },
            ));
        }

        if let Some(ts) = cal.dividend_timestamp().filter(|&ts| in_window(ts)) {
            events.extend(CalendarEvent::new(
                ts,
                Some(symbol.to_string()),
                EventKind::DividendPayment {
                    amount: dividend_amount,
                },
            ));
        }
    }

    if let Some(opts) = options {
        let mut counts = opts.contract_counts();
        counts.extend(extra_chains.iter().flat_map(Options::contract_counts));
        for date in opts.expiration_dates() {
            let ts = midnight_epoch(date);
            if !(in_window(ts) && is_monthly_expiration(ts)) {
                continue;
            }
            let contract_count = counts.get(&date).copied();
            events.extend(CalendarEvent::new(
                ts,
                Some(symbol.to_string()),
                EventKind::OptionsExpiration { contract_count },
            ));
        }
    }

    events
}

/// Whether a timestamp falls on a standard monthly options expiration, the
/// third Friday of the month (a Friday with day-of-month in 15..=21), or the
/// Thursday before it when that Friday is a market holiday.
fn is_monthly_expiration(timestamp: i64) -> bool {
    use chrono::{Datelike, Days, Weekday};
    let is_third_friday =
        |d: chrono::NaiveDate| d.weekday() == Weekday::Fri && (15..=21).contains(&d.day());
    DateTime::<Utc>::from_timestamp(timestamp, 0).is_some_and(|dt| {
        let d = dt.date_naive();
        is_third_friday(d)
            || (d.weekday() == Weekday::Thu
                && d.checked_add_days(Days::new(1)).is_some_and(|friday| {
                    is_third_friday(friday)
                        && crate::providers::market_calendar::is_full_holiday(friday)
                }))
    })
}

/// Sort events ascending by timestamp in place.
#[doc(hidden)]
pub fn sort_events(events: &mut [CalendarEvent]) {
    events.sort_by_key(|e| e.timestamp);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_holiday_on_the_third_friday_moves_expiration_to_thursday() {
        let ts = |y, m, d| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        // Juneteenth 2026 and Good Friday 2025 fall on the third Friday.
        assert!(is_monthly_expiration(ts(2026, 6, 18)));
        assert!(is_monthly_expiration(ts(2025, 4, 17)));
        // An ordinary third Friday, and the Thursday before it.
        assert!(is_monthly_expiration(ts(2026, 7, 17)));
        assert!(!is_monthly_expiration(ts(2026, 7, 16)));
    }

    fn sample_calendar() -> CalendarEvents {
        serde_json::from_value(json!({
            "maxAge": 1,
            "earnings": {
                "earningsDate": [{"fmt": "2026-02-25", "raw": 1_772_000_000_i64}],
                "earningsAverage": {"fmt": "1.52", "raw": 1.52},
                "earningsLow": {"fmt": "1.40", "raw": 1.40},
                "earningsHigh": {"fmt": "1.65", "raw": 1.65},
                "revenueAverage": {"fmt": "120B", "raw": 120_000_000_000_i64}
            },
            "exDividendDate": {"fmt": "2026-02-10", "raw": 1_770_700_000_i64},
            "dividendDate": {"fmt": "2026-02-20", "raw": 1_771_560_000_i64}
        }))
        .unwrap()
    }

    #[test]
    fn new_derives_the_utc_date_from_the_timestamp() {
        let event = CalendarEvent::new(1_772_000_000, None, EventKind::ExDividend { amount: None })
            .unwrap();
        assert_eq!(event.date, NaiveDate::from_ymd_opt(2026, 2, 25).unwrap());
    }

    #[test]
    fn events_without_a_calendar_day_are_dropped() {
        let cal: CalendarEvents = serde_json::from_value(json!({
            "exDividendDate": {"raw": i64::MAX},
            "dividendDate": {"raw": 1_771_560_000_i64}
        }))
        .unwrap();
        let events = build_symbol_events("AAPL", Some(&cal), None, &[], None, (0, i64::MAX));
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0].event, EventKind::DividendPayment { .. }));
    }

    #[test]
    fn todays_events_stay_in_the_window_on_a_new_york_evening() {
        use crate::models::economic::ReleaseDate;
        use crate::support::calendar::{build_economic_events, calendar_window};

        let nine_pm_in_new_york = "2026-12-29T02:00:00Z".parse().unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let ex_dividend = crate::kit::common::dates::midnight_epoch(today);
        let after_the_close = ex_dividend + 21 * 3600 + 1800;
        let cal: CalendarEvents = serde_json::from_value(json!({
            "earnings": {"earningsDate": [{"raw": after_the_close, "fmt": "2026-12-28"}]},
            "exDividendDate": {"raw": ex_dividend, "fmt": "2026-12-28"}
        }))
        .unwrap();
        let cpi = ReleaseDate {
            release_id: 10,
            release_name: "Consumer Price Index".to_string(),
            date: today,
        };

        let window = calendar_window(today, nine_pm_in_new_york).unwrap();
        let events = build_symbol_events("AAPL", Some(&cal), None, &[], None, window);
        let economic = build_economic_events(vec![cpi], window);

        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(economic.len(), 1);
    }

    #[test]
    fn builds_earnings_dividend_events_in_window() {
        let cal = sample_calendar();
        let window = (1_770_000_000, 1_773_000_000);
        let events = build_symbol_events("AAPL", Some(&cal), None, &[], None, window);

        assert_eq!(events.len(), 3);
        let earnings = events
            .iter()
            .find(|e| matches!(e.event, EventKind::Earnings { .. }))
            .unwrap();
        assert_eq!(earnings.symbol.as_deref(), Some("AAPL"));
        match &earnings.event {
            EventKind::Earnings {
                eps_estimate_avg,
                revenue_estimate_avg,
                is_estimate,
                ..
            } => {
                assert_eq!(*eps_estimate_avg, Some(1.52));
                assert_eq!(*revenue_estimate_avg, Some(120_000_000_000));
                assert_eq!(*is_estimate, None);
            }
            _ => unreachable!(),
        }
        assert!(
            events
                .iter()
                .any(|e| matches!(e.event, EventKind::ExDividend { .. }))
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e.event, EventKind::DividendPayment { .. }))
        );
    }

    #[test]
    fn an_estimated_earnings_window_is_one_event_on_its_first_day() {
        let cal: CalendarEvents = serde_json::from_value(json!({
            "earnings": {
                "earningsDate": [
                    {"raw": 1_801_170_000_i64, "fmt": "2027-01-28"},
                    {"raw": 1_801_602_000_i64, "fmt": "2027-02-02"}
                ],
                "isEarningsDateEstimate": true
            }
        }))
        .unwrap();
        let window = (1_800_000_000, 1_802_000_000);
        let earnings: Vec<_> = build_symbol_events("AAPL", Some(&cal), None, &[], None, window)
            .into_iter()
            .filter(|e| matches!(e.event, EventKind::Earnings { .. }))
            .collect();
        assert_eq!(earnings.len(), 1);
        assert_eq!(earnings[0].timestamp, 1_801_170_000);
    }

    #[test]
    fn earnings_estimate_flag_follows_yahoo() {
        let flag = |estimate: serde_json::Value| {
            let cal: CalendarEvents = serde_json::from_value(json!({
                "earnings": {
                    "earningsDate": [{"raw": 1_801_170_000_i64, "fmt": "2027-01-28"}],
                    "isEarningsDateEstimate": estimate
                }
            }))
            .unwrap();
            let window = (1_800_000_000, 1_802_000_000);
            match build_symbol_events("AAPL", Some(&cal), None, &[], None, window)[0].event {
                EventKind::Earnings { is_estimate, .. } => is_estimate,
                _ => unreachable!(),
            }
        };
        assert_eq!(flag(json!(false)), Some(false));
        assert_eq!(flag(json!(true)), Some(true));
        assert_eq!(flag(serde_json::Value::Null), None);
    }

    #[test]
    fn dividend_events_carry_last_dividend_amount() {
        let cal = sample_calendar();
        let window = (1_770_000_000, 1_773_000_000);
        let events = build_symbol_events("AAPL", Some(&cal), None, &[], Some(0.25), window);

        let amounts: Vec<_> = events
            .iter()
            .filter_map(|e| match e.event {
                EventKind::ExDividend { amount } | EventKind::DividendPayment { amount } => amount,
                _ => None,
            })
            .collect();
        assert_eq!(amounts, vec![0.25, 0.25]);
    }

    #[test]
    fn last_dividend_value_ignores_zero() {
        let stats: DefaultKeyStatistics = serde_json::from_value(json!({
            "lastDividendValue": {"fmt": "0.00", "raw": 0.0}
        }))
        .unwrap();
        assert_eq!(last_dividend_value(&stats), None);
    }

    #[test]
    fn last_dividend_value_reads_raw() {
        let stats: DefaultKeyStatistics = serde_json::from_value(json!({
            "lastDividendValue": {"fmt": "0.25", "raw": 0.25}
        }))
        .unwrap();
        assert_eq!(last_dividend_value(&stats), Some(0.25));
    }

    #[test]
    fn filters_events_outside_window() {
        let cal = sample_calendar();
        // Window entirely before all sample dates.
        let window = (1_000_000_000, 1_100_000_000);
        let events = build_symbol_events("AAPL", Some(&cal), None, &[], None, window);
        assert!(events.is_empty());
    }

    #[test]
    fn options_expirations_filter_to_monthly_with_optional_counts() {
        // 2026-07-17 (3rd Fri, monthly) has a loaded chain (2 calls + 1 put);
        // 2026-08-21 (3rd Fri, monthly) is listed but not detailed;
        // 2026-07-24 (weekly Fri) must be filtered out entirely.
        const JUL_17: i64 = 1_784_246_400; // 2026-07-17 Fri
        const JUL_24: i64 = 1_784_851_200; // 2026-07-24 Fri (weekly)
        const AUG_21: i64 = 1_787_270_400; // 2026-08-21 Fri
        let opts: Options = serde_json::from_value(json!({
            "underlyingSymbol": "AAPL",
            "expirationDates": ([JUL_17, JUL_24, AUG_21].map(epoch_day_of)),
            "strikes": [100.0, 105.0, 110.0],
            "chains": [{
                "expirationDate": epoch_day_of(JUL_17),
                "calls": [{"contractSymbol":"A","strike":100.0},{"contractSymbol":"B","strike":105.0}],
                "puts": [{"contractSymbol":"C","strike":100.0}]
            }]
        }))
        .unwrap();

        let window = (1_783_000_000, 1_790_000_000);
        let mut events = build_symbol_events("AAPL", None, Some(&opts), &[], None, window);
        sort_events(&mut events);

        // Weekly JUL_24 excluded → only the two monthlies remain.
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].timestamp, JUL_17);
        assert_eq!(events[1].timestamp, AUG_21);
        match events[0].event {
            EventKind::OptionsExpiration { contract_count } => assert_eq!(contract_count, Some(3)),
            _ => unreachable!(),
        }
        match events[1].event {
            EventKind::OptionsExpiration { contract_count } => assert_eq!(contract_count, None),
            _ => unreachable!(),
        }
    }

    #[test]
    fn extra_chains_fill_other_monthly_contract_counts() {
        const JUL_17: i64 = 1_784_246_400;
        const AUG_21: i64 = 1_787_270_400;
        let chain = |ts: i64, calls: usize| -> Options {
            let calls: Vec<_> = (0..calls)
                .map(|i| json!({"contractSymbol": format!("C{i}"), "strike": 100.0}))
                .collect();
            serde_json::from_value(json!({
                "underlyingSymbol": "AAPL",
                "expirationDates": ([JUL_17, AUG_21].map(epoch_day_of)),
                "strikes": [100.0],
                "chains": [{"expirationDate": epoch_day_of(ts), "calls": calls, "puts": []}]
            }))
            .unwrap()
        };
        let nearest = chain(JUL_17, 2);
        let window = (1_783_000_000, 1_790_000_000);
        assert_eq!(
            uncounted_monthly_expirations(&nearest, window),
            vec![AUG_21]
        );

        let mut events = build_symbol_events(
            "AAPL",
            None,
            Some(&nearest),
            &[chain(AUG_21, 5)],
            None,
            window,
        );
        sort_events(&mut events);
        let counts: Vec<_> = events
            .iter()
            .map(|e| match e.event {
                EventKind::OptionsExpiration { contract_count } => contract_count,
                _ => None,
            })
            .collect();
        assert_eq!(counts, vec![Some(2), Some(5)]);
    }

    #[test]
    fn sort_events_orders_ascending() {
        let mut events = vec![
            CalendarEvent::new(300, None, EventKind::ExDividend { amount: None }).unwrap(),
            CalendarEvent::new(100, None, EventKind::ExDividend { amount: None }).unwrap(),
            CalendarEvent::new(200, None, EventKind::ExDividend { amount: None }).unwrap(),
        ];
        sort_events(&mut events);
        assert_eq!(
            events.iter().map(|e| e.timestamp).collect::<Vec<_>>(),
            vec![100, 200, 300]
        );
    }

    #[test]
    fn serializes_event_kind_with_type_tag() {
        let event = CalendarEvent::new(
            1_772_000_000,
            Some("TSLA".to_string()),
            EventKind::OptionsExpiration {
                contract_count: Some(312),
            },
        )
        .unwrap();
        let v = serde_json::to_value(&event).unwrap();
        assert_eq!(v["event"]["type"], "options_expiration");
        assert_eq!(v["event"]["contractCount"], 312);
        assert_eq!(v["date"], "2026-02-25");
    }
}

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;
