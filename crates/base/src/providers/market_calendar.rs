//! Locally computed NYSE/NASDAQ market holidays from federal-holiday rules.
//! Full closures: New Year, MLK Day, Washington's Birthday, Good Friday,
//! Memorial Day, Juneteenth, Independence Day, Labor Day, Thanksgiving,
//! Christmas. Early closes (1:00 PM ET): day after Thanksgiving, Christmas Eve,
//! July 3rd (when applicable).

use std::ops::RangeInclusive;

use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, Utc, Weekday};

use super::{CalendarProvider, ProviderAdapter, ProviderCore};
use crate::error::{FinanceError, Result};
use crate::models::calendar::market::{
    CalendarDetail, CalendarKind, HolidayStatus, MarketCalendarEntry,
};
use crate::models::calendar::release::new_york_date;
use crate::providers::Operation;

const SUPPORTED_YEARS: RangeInclusive<i32> = 1900..=2200;

/// Computes holidays for years 1900 through 2200. A range reaching outside
/// them is an invalid parameter.
///
/// Martin Luther King Jr. Day is listed from 1998, Juneteenth from 2022, and
/// Washington's Birthday and Memorial Day fall on Mondays from 1971 (February
/// 22 and May 30 before). Unscheduled full-day closures are listed from 1970.
/// Years before 1970 omit holidays the NYSE no longer observes, so they are
/// approximate.
#[doc(hidden)]
pub struct LocalMarketCalendarProvider;

impl ProviderCore for LocalMarketCalendarProvider {
    fn id(&self) -> super::Provider {
        super::Provider::LocalMarketCalendar
    }
}

#[async_trait::async_trait]
impl CalendarProvider for LocalMarketCalendarProvider {
    async fn fetch_market_calendar(
        &self,
        kind: CalendarKind,
        range: Option<(NaiveDate, NaiveDate)>,
    ) -> Result<Vec<MarketCalendarEntry>> {
        if kind != CalendarKind::MarketHoliday {
            return Err(self.not_supported(Operation::from_calendar(kind)));
        }
        let (start, end) = range.unwrap_or_else(|| default_window(Utc::now()));
        for (param, date) in [("from", start), ("to", end)] {
            if !SUPPORTED_YEARS.contains(&date.year()) {
                return Err(FinanceError::invalid_parameter(
                    param,
                    "market holidays cover the years 1900 through 2200",
                ));
            }
        }
        Ok(holidays_in_range(start, end))
    }
}

fn default_window(now: DateTime<Utc>) -> (NaiveDate, NaiveDate) {
    upcoming_year(new_york_date(now))
}

fn upcoming_year(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    (
        today,
        today.checked_add_months(Months::new(12)).unwrap_or(today),
    )
}

#[async_trait::async_trait]
impl ProviderAdapter for LocalMarketCalendarProvider {
    fn as_calendar(&self) -> Option<&dyn CalendarProvider> {
        Some(self)
    }
}

fn holidays_in_range(start: NaiveDate, end: NaiveDate) -> Vec<MarketCalendarEntry> {
    let mut entries: Vec<MarketCalendarEntry> = (start.year()..=end.year())
        .flat_map(|year| {
            let (full, early) = year_calendar(year);
            full.into_iter()
                .map(|(date, name)| holiday_entry(date, name, HolidayStatus::Closed, None))
                .chain(early.into_iter().map(|(date, name)| {
                    holiday_entry(date, name, HolidayStatus::EarlyClose, Some("13:00"))
                }))
        })
        .filter(|entry| entry.date.is_some_and(|d| d >= start && d <= end))
        .collect();
    entries.sort_by_key(|e| e.date);
    entries
}

fn holiday_entry(
    date: NaiveDate,
    name: &'static str,
    status: HolidayStatus,
    close: Option<&'static str>,
) -> MarketCalendarEntry {
    MarketCalendarEntry::new(
        None,
        Some(date),
        CalendarDetail::MarketHoliday {
            name: Some(name.to_string()),
            exchange: Some("NYSE".to_string()),
            status: Some(status),
            market_state: None,
            open: None,
            close: close.map(str::to_string),
        },
    )
}

type Holidays = Vec<(NaiveDate, &'static str)>;

/// Whether the market is closed all day on `date` for a holiday.
pub(crate) fn is_full_holiday(date: NaiveDate) -> bool {
    year_calendar(date.year())
        .0
        .iter()
        .any(|(day, _)| *day == date)
}

/// Unscheduled full-day NYSE closures from 1970, per the NYSE closings history.
const SPECIAL_CLOSURES: &[((i32, u32, u32), &str)] = &[
    ((1972, 11, 7), "Presidential Election Day"),
    ((1972, 12, 28), "Funeral of President Truman"),
    ((1973, 1, 25), "Funeral of President Johnson"),
    ((1976, 11, 2), "Presidential Election Day"),
    ((1977, 7, 14), "New York City blackout"),
    ((1980, 11, 4), "Presidential Election Day"),
    ((1985, 9, 27), "Hurricane Gloria"),
    ((1994, 4, 27), "Funeral of President Nixon"),
    ((2001, 9, 11), "September 11 attacks"),
    ((2001, 9, 12), "September 11 attacks"),
    ((2001, 9, 13), "September 11 attacks"),
    ((2001, 9, 14), "September 11 attacks"),
    ((2004, 6, 11), "Funeral of President Reagan"),
    ((2007, 1, 2), "Funeral of President Ford"),
    ((2012, 10, 29), "Hurricane Sandy"),
    ((2012, 10, 30), "Hurricane Sandy"),
    ((2018, 12, 5), "Funeral of President George H. W. Bush"),
    ((2025, 1, 9), "Funeral of President Carter"),
];

fn year_calendar(year: i32) -> (Holidays, Holidays) {
    let (washington, memorial) = if year >= 1971 {
        (
            nth_weekday(year, 2, Weekday::Mon, 3),
            last_weekday(year, 5, Weekday::Mon),
        )
    } else {
        (observed(ymd(year, 2, 22)), observed(ymd(year, 5, 30)))
    };
    let mut full = vec![
        (washington, "Washington's Birthday"),
        (good_friday(year), "Good Friday"),
        (memorial, "Memorial Day"),
        (observed(ymd(year, 7, 4)), "Independence Day"),
        (nth_weekday(year, 9, Weekday::Mon, 1), "Labor Day"),
        (nth_weekday(year, 11, Weekday::Thu, 4), "Thanksgiving Day"),
        (observed(ymd(year, 12, 25)), "Christmas Day"),
    ];
    let new_year = ymd(year, 1, 1);
    // NYSE does not close the Friday before a Saturday January 1.
    if new_year.weekday() != Weekday::Sat {
        full.push((observed(new_year), "New Year's Day"));
    }
    if year >= 1998 {
        full.push((
            nth_weekday(year, 1, Weekday::Mon, 3),
            "Martin Luther King Jr. Day",
        ));
    }
    if year >= 2022 {
        full.push((
            observed(ymd(year, 6, 19)),
            "Juneteenth National Independence Day",
        ));
    }
    full.extend(
        SPECIAL_CLOSURES
            .iter()
            .filter(|((y, _, _), _)| *y == year)
            .map(|&((y, m, d), name)| (ymd(y, m, d), name)),
    );

    let mut early = Vec::new();
    let thanksgiving = nth_weekday(year, 11, Weekday::Thu, 4);
    early.push((thanksgiving + Duration::days(1), "Day after Thanksgiving"));

    let july4 = ymd(year, 7, 4);
    if observed(july4) == july4 {
        let july3 = july4 - Duration::days(1);
        if is_weekday(july3) {
            early.push((july3, "Independence Day (early close)"));
        }
    }
    let christmas = ymd(year, 12, 25);
    if observed(christmas) == christmas {
        let christmas_eve = christmas - Duration::days(1);
        if is_weekday(christmas_eve) {
            early.push((christmas_eve, "Christmas Eve"));
        }
    }

    (full, early)
}

fn ymd(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid calendar date")
}

fn is_weekday(date: NaiveDate) -> bool {
    !matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

fn observed(date: NaiveDate) -> NaiveDate {
    match date.weekday() {
        Weekday::Sat => date - Duration::days(1),
        Weekday::Sun => date + Duration::days(1),
        _ => date,
    }
}

fn nth_weekday(year: i32, month: u32, weekday: Weekday, n: u32) -> NaiveDate {
    let first_of_month = ymd(year, month, 1);
    let offset = (7 + weekday.num_days_from_monday() as i64
        - first_of_month.weekday().num_days_from_monday() as i64)
        % 7;
    first_of_month + Duration::days(offset + 7 * (n as i64 - 1))
}

fn last_weekday(year: i32, month: u32, weekday: Weekday) -> NaiveDate {
    let first_of_next = if month == 12 {
        ymd(year + 1, 1, 1)
    } else {
        ymd(year, month + 1, 1)
    };
    let last_of_month = first_of_next - Duration::days(1);
    let offset = (7 + last_of_month.weekday().num_days_from_monday() as i64
        - weekday.num_days_from_monday() as i64)
        % 7;
    last_of_month - Duration::days(offset)
}

/// Easter Sunday via the Anonymous Gregorian algorithm (Meeus/Jones/Butcher).
/// Good Friday is two days earlier.
fn good_friday(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    ymd(year, month as u32, day as u32) - Duration::days(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easter_matches_known_dates() {
        assert_eq!(good_friday(2026) + Duration::days(2), ymd(2026, 4, 5));
        assert_eq!(good_friday(2024) + Duration::days(2), ymd(2024, 3, 31));
        assert_eq!(good_friday(2025) + Duration::days(2), ymd(2025, 4, 20));
    }

    #[test]
    fn a_saturday_new_year_leaves_december_31_open() {
        for date in [ymd(2021, 12, 31), ymd(2027, 12, 31)] {
            let around = holidays_in_range(date - Duration::days(3), date + Duration::days(3));
            assert!(
                around.iter().all(|e| e.date != Some(date)),
                "{date} marked closed"
            );
        }
        let sunday_new_year = holidays_in_range(ymd(2023, 1, 1), ymd(2023, 1, 3));
        assert_eq!(sunday_new_year[0].date, Some(ymd(2023, 1, 2)));
    }

    #[test]
    fn weekend_holidays_shift_to_the_adjacent_business_day() {
        // July 4, 2026 is a Saturday.
        assert_eq!(observed(ymd(2026, 7, 4)), ymd(2026, 7, 3));
        // December 25, 2027 is a Saturday.
        assert_eq!(observed(ymd(2027, 12, 25)), ymd(2027, 12, 24));
    }

    #[test]
    fn nth_weekday_finds_the_third_monday() {
        // January 2026: Jan 1 is a Thursday, so the third Monday is Jan 19.
        assert_eq!(nth_weekday(2026, 1, Weekday::Mon, 3), ymd(2026, 1, 19));
    }

    #[test]
    fn last_weekday_finds_the_last_monday_of_may() {
        // May 2026 has 31 days; May 31, 2026 is a Sunday, so the last Monday is May 25.
        assert_eq!(last_weekday(2026, 5, Weekday::Mon), ymd(2026, 5, 25));
    }

    #[test]
    fn juneteenth_is_not_a_holiday_before_2022() {
        let (full_2021, _) = year_calendar(2021);
        assert!(
            !full_2021
                .iter()
                .any(|(_, name)| *name == "Juneteenth National Independence Day")
        );
        let (full_2022, _) = year_calendar(2022);
        assert!(
            full_2022
                .iter()
                .any(|(_, name)| *name == "Juneteenth National Independence Day")
        );
    }

    #[test]
    fn a_saturday_christmas_gets_no_separate_christmas_eve_early_close() {
        // December 25, 2027 is a Saturday, observed Friday Dec 24 as a full closure.
        let (full, early) = year_calendar(2027);
        assert!(full.iter().any(|(d, _)| *d == ymd(2027, 12, 24)));
        assert!(!early.iter().any(|(_, name)| *name == "Christmas Eve"));
    }

    fn closed_days(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
        holidays_in_range(start, end)
            .into_iter()
            .filter(|e| {
                matches!(
                    e.detail,
                    CalendarDetail::MarketHoliday {
                        status: Some(HolidayStatus::Closed),
                        ..
                    }
                )
            })
            .filter_map(|e| e.date)
            .collect()
    }

    #[test]
    fn january_1990_has_no_martin_luther_king_jr_day() {
        assert_eq!(
            closed_days(ymd(1990, 1, 1), ymd(1990, 1, 31)),
            [ymd(1990, 1, 1)]
        );
    }

    #[test]
    fn january_2025_closes_for_the_carter_day_of_mourning() {
        assert_eq!(
            closed_days(ymd(2025, 1, 1), ymd(2025, 1, 31)),
            [ymd(2025, 1, 1), ymd(2025, 1, 9), ymd(2025, 1, 20)]
        );
    }

    #[test]
    fn washingtons_birthday_falls_on_february_22_before_1971() {
        // February 22, 1970 is a Sunday.
        assert_eq!(
            closed_days(ymd(1970, 2, 1), ymd(1970, 2, 28)),
            [ymd(1970, 2, 23)]
        );
        assert_eq!(
            closed_days(ymd(1971, 2, 1), ymd(1971, 2, 28)),
            [ymd(1971, 2, 15)]
        );
    }

    #[test]
    fn special_closures_are_full_holidays() {
        for date in [
            ymd(1977, 7, 14),
            ymd(1985, 9, 27),
            ymd(2001, 9, 11),
            ymd(2001, 9, 14),
            ymd(2007, 1, 2),
            ymd(2012, 10, 30),
            ymd(2018, 12, 5),
            ymd(2025, 1, 9),
        ] {
            assert!(is_full_holiday(date), "{date}");
        }
        assert!(!is_full_holiday(ymd(1997, 1, 20)));
        assert!(is_full_holiday(ymd(1998, 1, 19)));
    }

    #[tokio::test]
    async fn range_query_returns_sorted_entries_within_bounds() {
        let provider = LocalMarketCalendarProvider;
        let entries = provider
            .fetch_market_calendar(
                CalendarKind::MarketHoliday,
                Some((ymd(2026, 1, 1), ymd(2026, 1, 31))),
            )
            .await
            .unwrap();
        assert_eq!(entries.len(), 2, "New Year's Day + MLK Day");
        assert_eq!(entries[0].date, Some(ymd(2026, 1, 1)));
        assert_eq!(entries[1].date, Some(ymd(2026, 1, 19)));
        match &entries[0].detail {
            CalendarDetail::MarketHoliday { name, status, .. } => {
                assert_eq!(name.as_deref(), Some("New Year's Day"));
                assert_eq!(*status, Some(HolidayStatus::Closed));
            }
            other => panic!("expected MarketHoliday detail, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn no_range_defaults_to_upcoming_holidays() {
        let provider = LocalMarketCalendarProvider;
        let entries = provider
            .fetch_market_calendar(CalendarKind::MarketHoliday, None)
            .await
            .unwrap();
        assert!(!entries.is_empty());
    }

    #[test]
    fn the_default_range_from_a_leap_day_spans_twelve_months() {
        let (start, end) = upcoming_year(ymd(2028, 2, 29));

        assert_eq!((start, end), (ymd(2028, 2, 29), ymd(2029, 2, 28)));
        assert!(!holidays_in_range(start, end).is_empty());
    }

    #[tokio::test]
    async fn a_year_outside_the_supported_window_is_invalid() {
        for year in [-2, 1899, 2201] {
            let date = ymd(year, 1, 1);
            let err = LocalMarketCalendarProvider
                .fetch_market_calendar(CalendarKind::MarketHoliday, Some((date, date)))
                .await
                .unwrap_err();
            assert!(
                matches!(err, crate::error::FinanceError::InvalidParameter { .. }),
                "{year}: {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_range_spanning_every_date_is_invalid() {
        let err = LocalMarketCalendarProvider
            .fetch_market_calendar(
                CalendarKind::MarketHoliday,
                Some((ymd(1, 1, 1), NaiveDate::MAX)),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::error::FinanceError::InvalidParameter { .. }
        ));
    }

    #[tokio::test]
    async fn other_calendar_kinds_are_not_supported() {
        let provider = LocalMarketCalendarProvider;
        let err = provider
            .fetch_market_calendar(
                CalendarKind::Earnings,
                Some((ymd(2026, 1, 1), ymd(2026, 1, 31))),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::error::FinanceError::NotSupported { .. }
        ));
    }

    #[test]
    fn the_default_window_opens_on_the_new_york_date() {
        let (start, _) = default_window("2026-11-27T03:00:00Z".parse().unwrap());
        assert_eq!(start, ymd(2026, 11, 26));
    }
}
