//! Market-wide economic-release calendar events built from FRED release dates.

use super::{CalendarEvent, EventKind};
use crate::kit::common::dates::midnight_epoch;
use crate::models::economic::ReleaseDate;

/// FRED release IDs for the major, market-moving US economic releases surfaced
/// in the calendar.
///
/// FRED's `releases/dates` feed lists ~300 releases, most of them niche or
/// sub-national (state retail sales, research indices, etc.). Restricting to
/// this curated set keeps the calendar focused on the releases that actually
/// move markets, instead of burying per-ticker events under hundreds of rows.
const MAJOR_ECONOMIC_RELEASE_IDS: &[i64] = &[
    9,   // Advance Monthly Sales for Retail and Food Services (Retail Sales)
    10,  // Consumer Price Index (CPI)
    13,  // Industrial Production and Capacity Utilization
    46,  // Producer Price Index (PPI)
    50,  // Employment Situation (Nonfarm Payrolls)
    53,  // Gross Domestic Product (GDP)
    54,  // Personal Income and Outlays (PCE)
    101, // FOMC Press Release
    180, // Unemployment Insurance Weekly Claims (Jobless Claims)
    192, // Job Openings and Labor Turnover Survey (JOLTS)
];

/// Build market-wide economic-release events from FRED scheduled release dates.
///
/// Each release date is interpreted as midnight UTC.
/// Only releases in [`MAJOR_ECONOMIC_RELEASE_IDS`] that fall within `window`
/// are emitted.
pub fn build_economic_events(releases: Vec<ReleaseDate>, window: (i64, i64)) -> Vec<CalendarEvent> {
    let (start, end) = window;
    let releases = drop_phantom_daily_fills(
        releases
            .into_iter()
            .filter(|r| MAJOR_ECONOMIC_RELEASE_IDS.contains(&r.release_id))
            .collect(),
    );
    releases
        .into_iter()
        .map(|r| (midnight_epoch(r.date), r))
        .filter(|&(ts, _)| ts >= start && ts <= end)
        .filter_map(|(ts, r)| {
            CalendarEvent::new(
                ts,
                None,
                EventKind::EconomicRelease {
                    name: r.release_name,
                    release_id: r.release_id,
                },
            )
        })
        .collect()
}

/// Drop FRED "no-data" phantom fills.
///
/// Queried with `include_release_dates_with_no_data`, FRED returns one row per
/// calendar day for releases that lack scheduled-date data, notably the FOMC
/// Press Release, which comes back as a run of ~30 consecutive daily rows. No
/// genuine macro release recurs on consecutive days, so any date inside a run
/// of 3+ consecutive calendar days for the same release is a phantom fill and
/// is discarded. Isolated dates and 2-day adjacencies are kept. A run cut short
/// by either end of `releases` can be missed, so fetch two days beyond the
/// window of interest on each side.
pub fn drop_phantom_daily_fills(releases: Vec<ReleaseDate>) -> Vec<ReleaseDate> {
    use std::collections::{HashMap, HashSet};

    let day = |r: &ReleaseDate| i64::from(chrono::Datelike::num_days_from_ce(&r.date));

    let mut days_by_release: HashMap<i64, HashSet<i64>> = HashMap::new();
    for r in &releases {
        days_by_release
            .entry(r.release_id)
            .or_default()
            .insert(day(r));
    }

    releases
        .into_iter()
        .filter(|r| {
            let ord = day(r);
            let days = &days_by_release[&r.release_id];
            let has = |d: i64| days.contains(&d);
            // Part of a 3+-day run iff one of these consecutive triples holds.
            let in_run = (has(ord - 2) && has(ord - 1))
                || (has(ord - 1) && has(ord + 1))
                || (has(ord + 1) && has(ord + 2));
            !in_run
        })
        .collect()
}

/// The date in New York at `now`, the calendar day US markets and SEC
/// filings run on.
pub fn new_york_date(now: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDate {
    now.with_timezone(&chrono_tz::America::New_York)
        .date_naive()
}

/// The `[start of today, end of until]` window, in Unix seconds, that calendar
/// events are collected in.
///
/// Today is the New York date at `now`, and each day runs from midnight UTC,
/// the stamp an event dated that day carries. `until` may be the day before
/// today, read as today, so a caller whose local date trails New York is not
/// rejected.
pub fn calendar_window(
    until: chrono::NaiveDate,
    now: chrono::DateTime<chrono::Utc>,
) -> crate::error::Result<(i64, i64)> {
    let today = new_york_date(now);
    if until < today - chrono::Days::new(1) {
        return Err(crate::error::FinanceError::invalid_parameter(
            "until",
            format!("{until} is before today ({today} in New York)"),
        ));
    }
    let until = until.max(today);
    Ok((midnight_epoch(today), midnight_epoch(until) + 86_399))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn day(date: &str) -> NaiveDate {
        date.parse().unwrap()
    }

    #[test]
    fn the_new_york_date_lags_utc_in_the_evening() {
        let at = |instant: &str| new_york_date(instant.parse().unwrap());

        assert_eq!(at("2026-07-01T23:59:00Z"), day("2026-07-01"));
        assert_eq!(at("2026-07-02T03:30:00Z"), day("2026-07-01"));
        assert_eq!(at("2027-01-01T04:30:00Z"), day("2026-12-31"));
        assert_eq!(at("2027-01-01T05:00:00Z"), day("2027-01-01"));
    }

    #[test]
    fn the_window_opens_at_midnight_utc_of_the_new_york_date() {
        let nine_pm_in_new_york = "2026-12-29T02:00:00Z".parse().unwrap();

        let (start, end) = calendar_window(day("2026-12-30"), nine_pm_in_new_york).unwrap();

        assert_eq!(start, midnight_epoch(day("2026-12-28")));
        assert_eq!(end, midnight_epoch(day("2026-12-31")) - 1);
    }

    #[test]
    fn the_day_before_new_york_today_reads_as_today() {
        let nine_pm_in_new_york = "2026-12-29T02:00:00Z".parse().unwrap();

        let window = calendar_window(day("2026-12-27"), nine_pm_in_new_york).unwrap();

        assert_eq!(window.1, midnight_epoch(day("2026-12-29")) - 1);
        assert!(calendar_window(day("2026-12-26"), nine_pm_in_new_york).is_err());
    }

    #[test]
    fn economic_events_filter_to_major_releases_in_window() {
        let releases = vec![
            ReleaseDate {
                release_id: 10,
                release_name: "Consumer Price Index".to_string(),
                date: day("2026-07-15"),
            },
            // Niche release → excluded by the curated whitelist.
            ReleaseDate {
                release_id: 742,
                release_name: "Bankrate Monitor".to_string(),
                date: day("2026-07-15"),
            },
            // Major release but outside the window → excluded.
            ReleaseDate {
                release_id: 50,
                release_name: "Employment Situation".to_string(),
                date: day("2099-01-01"),
            },
        ];
        let window = (
            midnight_epoch(day("2026-07-01")),
            midnight_epoch(day("2026-07-31")),
        );
        let events = build_economic_events(releases, window);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].symbol, None);
        match &events[0].event {
            EventKind::EconomicRelease { name, release_id } => {
                assert_eq!(name, "Consumer Price Index");
                assert_eq!(*release_id, 10);
            }
            _ => unreachable!(),
        }
        let json = serde_json::to_value(&events[0]).unwrap();
        assert_eq!(json["event"]["releaseId"], 10);
    }

    #[test]
    fn drops_phantom_daily_fills_keeps_real_schedules() {
        // FOMC (id 101): FRED returns one phantom row per day, Jul 10 to 20 (11
        // consecutive days). All must be dropped. CPI (id 10): a single real
        // scheduled date survives. Jobless Claims (id 180): weekly (7-day gaps)
        // survive as isolated dates.
        let mut releases = Vec::new();
        for d in 10..=20 {
            releases.push(ReleaseDate {
                release_id: 101,
                release_name: "FOMC Press Release".to_string(),
                date: NaiveDate::from_ymd_opt(2026, 7, d).unwrap(),
            });
        }
        releases.push(ReleaseDate {
            release_id: 10,
            release_name: "Consumer Price Index".to_string(),
            date: day("2026-07-14"),
        });
        releases.push(ReleaseDate {
            release_id: 180,
            release_name: "Unemployment Insurance Weekly Claims Report".to_string(),
            date: day("2026-07-09"),
        });
        releases.push(ReleaseDate {
            release_id: 180,
            release_name: "Unemployment Insurance Weekly Claims Report".to_string(),
            date: day("2026-07-16"),
        });

        let window = (
            midnight_epoch(day("2026-07-01")),
            midnight_epoch(day("2026-07-31")),
        );
        let events = build_economic_events(releases, window);

        // No FOMC (all phantom), CPI once, two weekly-claims dates.
        assert!(
            !events.iter().any(|e| matches!(
                &e.event,
                EventKind::EconomicRelease {
                    release_id: 101,
                    ..
                }
            )),
            "phantom FOMC daily fills must be dropped"
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(&e.event, EventKind::EconomicRelease { release_id: 10, .. }))
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(
                    &e.event,
                    EventKind::EconomicRelease {
                        release_id: 180,
                        ..
                    }
                ))
                .count(),
            2
        );
    }
}
