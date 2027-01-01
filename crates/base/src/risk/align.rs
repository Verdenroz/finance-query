//! Pairing an asset's bars with a benchmark's.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike};

use super::{RiskSummary, close_returns, compute_risk_summary_with_periods, is_valid_close};
use crate::Interval;
use crate::models::chart::Candle;

/// [`RiskSummary::from_candles`] with the UTC offset in seconds of each
/// series' exchange, so daily and coarser bars match on the exchange-local date,
/// and each series' periods per year. The asset's own ratios annualise by
/// `periods_per_year`; the paired benchmark metrics by the smaller of the two,
/// since the pairs exist only on bars both series trade.
///
/// The offsets are taken as today's, so a bar from the other side of a DST
/// change can sit an hour off local midnight. Dates are read one hour late to
/// absorb that, which also moves a bar stamped from 23:00 to 24:00 local time
/// onto the next date, including such a bar of a UTC instrument at offset 0.
pub fn from_candles_with_offsets(
    candles: &[Candle],
    utc_offset: i64,
    benchmark: Option<(&[Candle], i64, f64)>,
    interval: Interval,
    periods_per_year: f64,
) -> RiskSummary {
    let aligned = benchmark.map(|(bench, bench_offset, bench_periods)| {
        let (asset, bench) =
            exchange_aligned_returns((candles, utc_offset), (bench, bench_offset), interval);
        (asset, bench, periods_per_year.min(bench_periods))
    });
    summarise(candles, aligned, periods_per_year)
}

/// [`RiskSummary::from_candles`]: both series paired on UTC dates.
pub(super) fn from_utc_candles(
    candles: &[Candle],
    benchmark: Option<&[Candle]>,
    interval: Interval,
    periods_per_year: f64,
) -> RiskSummary {
    let aligned = benchmark.map(|bench| {
        let (asset, bench) = aligned_returns((candles, 0), (bench, 0), interval);
        (asset, bench, periods_per_year)
    });
    summarise(candles, aligned, periods_per_year)
}

fn summarise(
    candles: &[Candle],
    aligned: Option<(Vec<f64>, Vec<f64>, f64)>,
    periods_per_year: f64,
) -> RiskSummary {
    compute_risk_summary_with_periods(
        candles,
        aligned
            .as_ref()
            .map(|(a, b, paired)| (a.as_slice(), b.as_slice(), *paired)),
        periods_per_year,
    )
}

/// [`aligned_returns`] on exchange-local dates read an hour late.
fn exchange_aligned_returns(
    (asset, asset_offset): (&[Candle], i64),
    (benchmark, bench_offset): (&[Candle], i64),
    interval: Interval,
) -> (Vec<f64>, Vec<f64>) {
    const DST_SLACK: i64 = 3_600;
    aligned_returns(
        (asset, asset_offset + DST_SLACK),
        (benchmark, bench_offset + DST_SLACK),
        interval,
    )
}

/// Returns of the asset and the benchmark over the bar keys both series have.
fn aligned_returns(
    asset: (&[Candle], i64),
    benchmark: (&[Candle], i64),
    interval: Interval,
) -> (Vec<f64>, Vec<f64>) {
    let bench = closes_by_key(benchmark, interval);
    let (asset, bench): (Vec<f64>, Vec<f64>) = closes_by_key(asset, interval)
        .into_iter()
        .filter_map(|(key, close)| Some((close, *bench.get(&key)?)))
        .unzip();
    (close_returns(&asset), close_returns(&bench))
}

/// Valid closes by bar key; a later bar replaces an earlier one with the same key.
fn closes_by_key(
    (candles, utc_offset): (&[Candle], i64),
    interval: Interval,
) -> BTreeMap<i64, f64> {
    candles
        .iter()
        .filter(|c| is_valid_close(c.close))
        .filter_map(|c| Some((bar_key(c.timestamp, utc_offset, interval)?, c.close)))
        .collect()
}

/// The interval bucket for intraday bars, else the local day, ISO week or
/// month as an ordered number.
fn bar_key(timestamp: i64, utc_offset: i64, interval: Interval) -> Option<i64> {
    let local_date = || Some(DateTime::from_timestamp(timestamp + utc_offset, 0)?.date_naive());
    match interval {
        Interval::OneDay => local_date().map(|d| i64::from(d.num_days_from_ce())),
        Interval::FiveDays | Interval::OneWeek => local_date().map(|d| {
            let week = d.iso_week();
            i64::from(week.year()) * 100 + i64::from(week.week())
        }),
        Interval::OneMonth | Interval::ThreeMonths => {
            local_date().map(|d| i64::from(d.year()) * 100 + i64::from(d.month()))
        }
        intraday => Some(timestamp.div_euclid(intraday.duration_secs())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(timestamp: i64, close: f64) -> Candle {
        Candle::__new(timestamp, close, close, close, close, 1.0, None, None)
    }

    const MONDAY_2026_11_16_UTC: i64 = 1_794_787_200;
    const SUNDAY_2026_03_01_UTC: i64 = 1_772_323_200;
    const MONDAY_2026_06_01_UTC: i64 = 1_780_272_000;
    const EST: i64 = -18_000;
    const EDT: i64 = -14_400;

    #[test]
    fn weekly_bars_pair_on_the_local_iso_week() {
        let cet = 3_600;
        let et = -18_000;
        let weeks = 0..4_i64;
        let asset: Vec<Candle> = weeks
            .clone()
            .map(|w| bar(MONDAY_2026_11_16_UTC + w * 604_800 - cet, 100.0 + w as f64))
            .collect();
        let bench: Vec<Candle> = weeks
            .map(|w| bar(MONDAY_2026_11_16_UTC + w * 604_800 - et, 50.0 + w as f64))
            .collect();
        let (a, b) = aligned_returns((&asset, cet), (&bench, et), Interval::OneWeek);
        assert_eq!((a.len(), b.len()), (3, 3));
        assert!((b[0] - 1.0 / 50.0).abs() < 1e-12);
    }

    #[test]
    fn summer_weekly_bars_pair_under_a_winter_offset() {
        let us: Vec<Candle> = [100.0, 110.0, 99.0]
            .iter()
            .enumerate()
            .map(|(w, &c)| bar(MONDAY_2026_06_01_UTC + w as i64 * 604_800 - EDT, c))
            .collect();
        let btc: Vec<Candle> = [50.0, 55.0, 49.5]
            .iter()
            .enumerate()
            .map(|(w, &c)| bar(MONDAY_2026_06_01_UTC + w as i64 * 604_800, c))
            .collect();
        let (a, b) = exchange_aligned_returns((&us, EST), (&btc, 0), Interval::OneWeek);
        assert_eq!(a.len(), 2);
        assert_eq!(a, b);
    }

    #[test]
    fn monthly_bars_pair_across_the_dst_change() {
        let apr = SUNDAY_2026_03_01_UTC + 31 * 86_400;
        let may = apr + 30 * 86_400;
        let us = [
            bar(SUNDAY_2026_03_01_UTC - EST, 100.0),
            bar(apr - EDT, 110.0),
            bar(may - EDT, 99.0),
        ];
        let btc = [
            bar(SUNDAY_2026_03_01_UTC, 50.0),
            bar(apr, 55.0),
            bar(may, 49.5),
        ];
        let (a, b) = exchange_aligned_returns((&us, EST), (&btc, 0), Interval::OneMonth);
        assert_eq!(a.len(), 2);
        assert_eq!(a, b);
    }

    #[test]
    fn a_daily_bar_at_the_session_open_keeps_its_date() {
        let open = MONDAY_2026_06_01_UTC + 48_600;
        for offset in [EST, EDT] {
            assert_eq!(
                bar_key(open, offset, Interval::OneDay),
                bar_key(MONDAY_2026_06_01_UTC, 0, Interval::OneDay)
            );
        }
    }

    #[test]
    fn hourly_bars_offset_by_half_an_hour_pair() {
        let asset: Vec<Candle> = (0..5)
            .map(|h| bar(MONDAY_2026_11_16_UTC + h * 3_600, 100.0 + h as f64))
            .collect();
        let bench: Vec<Candle> = (0..5)
            .map(|h| bar(MONDAY_2026_11_16_UTC + h * 3_600 + 1_800, 50.0 + h as f64))
            .collect();
        let (a, b) = aligned_returns((&asset, 0), (&bench, 0), Interval::OneHour);
        assert_eq!((a.len(), b.len()), (4, 4));
    }

    #[test]
    fn a_live_bar_on_the_last_date_replaces_the_settled_one() {
        let day = 86_400;
        let open = MONDAY_2026_11_16_UTC + 52_200;
        let asset = [
            bar(open, 100.0),
            bar(open + day, 102.0),
            bar(open + day + 3_600, 103.0),
        ];
        let bench = [bar(open, 50.0), bar(open + day, 51.0)];
        let (a, b) = aligned_returns((&asset, 0), (&bench, 0), Interval::OneDay);
        assert_eq!(a, [0.03]);
        assert_eq!(b, [0.02]);
    }

    #[test]
    fn a_london_summer_week_keeps_its_iso_week_under_a_winter_offset() {
        let bst_midnight = MONDAY_2026_06_01_UTC - 3_600;
        let london: Vec<Candle> = [100.0, 110.0, 99.0]
            .iter()
            .enumerate()
            .map(|(w, &c)| bar(bst_midnight + w as i64 * 604_800, c))
            .collect();
        let btc: Vec<Candle> = [50.0, 55.0, 49.5]
            .iter()
            .enumerate()
            .map(|(w, &c)| bar(MONDAY_2026_06_01_UTC + w as i64 * 604_800, c))
            .collect();
        let (a, b) = exchange_aligned_returns((&london, 0), (&btc, 0), Interval::OneWeek);
        assert_eq!(a.len(), 2);
        assert_eq!(a, b);
    }
}
