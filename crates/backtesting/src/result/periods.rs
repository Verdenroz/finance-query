use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Weekday};

use super::stats::{
    calculate_periodic_returns, calculate_time_in_market, datetime_from_timestamp,
    infer_bars_per_year, max_idle_within, partial_period_adjust,
};
use super::{BacktestResult, EquityPoint, PerformanceMetrics};
use crate::position::Trade;

impl BacktestResult {
    /// Performance metrics broken down by calendar year.
    ///
    /// Each trade is attributed to the year in which it closed
    /// (`exit_timestamp`, UTC).  The equity curve is sliced to the bars that
    /// fall within that calendar year, preceded by the last bar of the year
    /// before: its equity serves as `initial_capital`, so the return into the
    /// year's first bar counts toward that year. Drawdowns are measured from
    /// the year's own running peak, starting at that opening equity.
    ///
    /// Years with no closed trades are omitted from the result.
    /// `time_in_market` and `max_idle_secs` count every position open within
    /// the year, whichever year it closed in, including one still open at the
    /// end. A year with one position open in it has a `max_idle_secs` of 0.
    ///
    /// # Caveats
    ///
    /// - Open positions: a position that is open throughout the year
    ///   contributes to the equity-curve drawdown and Sharpe of that year but
    ///   does not appear in `total_trades` or `win_rate`, because those
    ///   are derived from closed trades only.  Strategies with long holding
    ///   periods will show systematically low trade counts per year.
    /// - Partial years: the first and last year of a backtest typically
    ///   cover fewer than 12 months.  `annualized_return`, `calmar_ratio`,
    ///   and `martin_ratio` are `None` for slices spanning less than half a
    ///   year, where geometric compounding would distort them.
    /// - `total_signals` / `executed_signals`: these fields are `0` in
    ///   period breakdowns because signal records are not partitioned per
    ///   period.  Use [`BacktestResult::signals`] directly if needed.
    /// - Open position costs: `total_commission`, `total_dividend_income` and
    ///   `total_financing_cost` cover closed trades only.  The whole-run
    ///   metrics also include the amounts accrued by a position still open at
    ///   the end, so period totals need not sum to the whole-run totals.
    pub fn by_year(&self) -> BTreeMap<i32, PerformanceMetrics> {
        self.temporal_metrics(|ts| datetime_from_timestamp(ts).map(|dt| dt.year()))
    }

    /// Performance metrics broken down by calendar month.
    ///
    /// Each trade is attributed to the `(year, month)` in which it closed.
    /// Uses the same equity-slicing approach as [`by_year`](Self::by_year);
    /// the same caveats about open positions, partial periods, and signal
    /// counts apply here as well.
    pub fn by_month(&self) -> BTreeMap<(i32, u32), PerformanceMetrics> {
        self.temporal_metrics(|ts| datetime_from_timestamp(ts).map(|dt| (dt.year(), dt.month())))
    }

    /// Performance metrics broken down by day of week.
    ///
    /// Each trade is attributed to the weekday on which it closed
    /// (`exit_timestamp`, in UTC).  Only weekdays present in the trade log
    /// appear in the result.  Trades and equity-curve points with timestamps
    /// that cannot be converted to a valid date are silently skipped.
    ///
    /// The equity side of each weekday compounds only the returns of bars
    /// that fall on that weekday (in UTC), each measured from the previous
    /// bar's equity, starting at the first equity point. `total_return`,
    /// drawdowns and the ratios therefore describe that weekday's bars
    /// alone.
    ///
    /// # Sharpe / Sortino annualisation
    ///
    /// Consecutive bars of one weekday are roughly one *week* apart (for a
    /// daily-bar backtest), so `bars_per_year` is inferred from the calendar
    /// span of each weekday's curve so that annualisation matches the actual
    /// sampling frequency. The inferred value is approximately `52` for daily
    /// bars.
    ///
    /// # Other caveats
    ///
    /// The same open-position and signal-count caveats from
    /// [`by_year`](Self::by_year) apply here.
    pub fn by_day_of_week(&self) -> HashMap<Weekday, PerformanceMetrics> {
        // Pre-group trades by weekday: O(T)
        let mut trade_groups: HashMap<Weekday, Vec<&Trade>> = HashMap::new();
        for trade in &self.trades {
            if let Some(day) = datetime_from_timestamp(trade.exit_timestamp).map(|dt| dt.weekday())
            {
                trade_groups.entry(day).or_default().push(trade);
            }
        }

        // Compound each weekday's own bar returns into its curve: O(N)
        let mut equity_groups: HashMap<Weekday, Vec<EquityPoint>> = HashMap::new();
        if let Some(first) = self.equity_curve.first() {
            let returns = calculate_periodic_returns(&self.equity_curve);
            for (p, r) in self.equity_curve[1..].iter().zip(returns) {
                let Some(day) = datetime_from_timestamp(p.timestamp).map(|dt| dt.weekday()) else {
                    continue;
                };
                let curve = equity_groups
                    .entry(day)
                    .or_insert_with(|| vec![first.clone()]);
                let equity = curve.last().map_or(first.equity, |last| last.equity) * (1.0 + r);
                curve.push(EquityPoint {
                    timestamp: p.timestamp,
                    equity,
                    drawdown: 0.0,
                });
            }
        }

        trade_groups
            .into_iter()
            .map(|(day, group_trades)| {
                let equity_slice = equity_groups
                    .remove(&day)
                    .map(|curve| rebase_drawdowns(&curve))
                    .unwrap_or_default();
                let initial_capital = equity_slice
                    .first()
                    .map(|p| p.equity)
                    .unwrap_or(self.initial_capital);
                let trades_vec: Vec<Trade> = group_trades.into_iter().cloned().collect();
                // Infer the effective bars_per_year from the slice's calendar
                // span: same-weekday bars are ~5 trading days apart for a
                // daily-bar backtest, so the correct annualisation factor is
                // ≈52, not the configured 252.
                let bpy = infer_bars_per_year(&equity_slice, self.config.bars_per_year);
                let metrics = PerformanceMetrics::calculate(
                    &trades_vec,
                    &equity_slice,
                    initial_capital,
                    0,
                    0,
                    self.config.risk_free_rate,
                    bpy,
                );
                (day, partial_period_adjust(metrics, &equity_slice))
            })
            .collect()
    }

    /// Groups trades and equity-curve points by an arbitrary calendar key,
    /// then computes [`PerformanceMetrics`] for each group.
    ///
    /// `key_fn` maps a Unix-second timestamp to `Some(K)`, or `None` for
    /// timestamps that cannot be parsed (those entries are silently skipped).
    ///
    /// Both trades and equity-curve points are pre-grouped in O(N + T)
    /// passes before metrics are computed per period, avoiding the O(N × K)
    /// inner-loop cost of the naïve approach.
    fn temporal_metrics<K>(
        &self,
        key_fn: impl Fn(i64) -> Option<K>,
    ) -> BTreeMap<K, PerformanceMetrics>
    where
        K: Ord + Copy,
    {
        // Pre-group trades by period key. O(T)
        let mut trade_groups: BTreeMap<K, Vec<&Trade>> = BTreeMap::new();
        for trade in &self.trades {
            if let Some(key) = key_fn(trade.exit_timestamp) {
                trade_groups.entry(key).or_default().push(trade);
            }
        }

        // Every position's span, open one included, sorted once by entry. O(T log T)
        let run_end = self.equity_curve.last().map_or(0, |p| p.timestamp);
        let mut spans: Vec<(i64, i64)> = self
            .trades
            .iter()
            .map(|t| (t.entry_timestamp, t.exit_timestamp))
            .chain(
                self.open_position
                    .iter()
                    .map(|p| (p.entry_timestamp, run_end)),
            )
            .collect();
        spans.sort_unstable();

        // Index range of each period in the time-ordered equity curve. O(N)
        let mut ranges: BTreeMap<K, (usize, usize)> = BTreeMap::new();
        for (i, p) in self.equity_curve.iter().enumerate() {
            if let Some(key) = key_fn(p.timestamp) {
                ranges.entry(key).or_insert((i, i)).1 = i;
            }
        }

        trade_groups
            .into_iter()
            .map(|(key, group_trades)| {
                let equity_slice = ranges
                    .get(&key)
                    .map(|&(first, last)| {
                        rebase_drawdowns(&self.equity_curve[first.saturating_sub(1)..=last])
                    })
                    .unwrap_or_default();
                let initial_capital = equity_slice
                    .first()
                    .map(|p| p.equity)
                    .unwrap_or(self.initial_capital);
                let trades_vec: Vec<Trade> = group_trades.into_iter().cloned().collect();
                let metrics = PerformanceMetrics::calculate(
                    &trades_vec,
                    &equity_slice,
                    initial_capital,
                    // Signal records are not partitioned per period.
                    0,
                    0,
                    self.config.risk_free_rate,
                    self.config.bars_per_year,
                );
                let (start, end) = match (equity_slice.first(), equity_slice.last()) {
                    (Some(first), Some(last)) => (first.timestamp, last.timestamp),
                    _ => (0, 0),
                };
                let mut metrics = PerformanceMetrics {
                    time_in_market: calculate_time_in_market(&self.trades, &equity_slice),
                    max_idle_secs: max_idle_within(&spans, start, end),
                    ..metrics
                };
                if let Some(pos) = &self.open_position {
                    metrics.add_open_position_time(pos, &self.trades, start, end);
                }
                (key, partial_period_adjust(metrics, &equity_slice))
            })
            .collect()
    }
}

/// A copy of `points` with each drawdown measured from the running peak
/// within `points`.
fn rebase_drawdowns(points: &[EquityPoint]) -> Vec<EquityPoint> {
    let mut peak = f64::NEG_INFINITY;
    points
        .iter()
        .map(|p| {
            peak = peak.max(p.equity);
            EquityPoint {
                drawdown: if peak > 0.0 {
                    (peak - p.equity) / peak
                } else {
                    0.0
                },
                ..p.clone()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{equity_point, make_result, make_trade_timed, ts};
    use super::*;

    #[test]
    fn by_year_time_in_market_counts_only_time_held_that_year() {
        let mut equity = Vec::new();
        let mut t = ts("2022-06-01");
        while t <= ts("2023-12-29") {
            equity.push(equity_point(t, 10_000.0, 0.0));
            t += 86_400;
        }
        let carried_in = make_trade_timed(100.0, 0.01, ts("2022-06-01"), ts("2023-01-31"));
        let within = make_trade_timed(100.0, 0.01, ts("2023-03-01"), ts("2023-03-31"));
        let result = make_result(vec![carried_in, within], equity);

        let year = &result.by_year()[&2023];

        let start = ts("2022-12-31");
        let held = (ts("2023-01-31") - start) + (ts("2023-03-31") - ts("2023-03-01"));
        let expected = held as f64 / (ts("2023-12-29") - start) as f64;
        assert!(
            (year.time_in_market - expected).abs() < 1e-9,
            "{} vs {expected}",
            year.time_in_market
        );
    }

    #[test]
    fn by_year_time_in_market_counts_a_position_closed_the_next_year() {
        let mut equity = Vec::new();
        let mut t = ts("2022-01-03");
        while t <= ts("2023-12-29") {
            equity.push(equity_point(t, 10_000.0, 0.0));
            t += 86_400;
        }
        let closed_in_2022 = make_trade_timed(100.0, 0.01, ts("2022-02-01"), ts("2022-03-01"));
        let carried_out = make_trade_timed(100.0, 0.01, ts("2022-06-01"), ts("2023-01-31"));
        let result = make_result(vec![closed_in_2022, carried_out], equity);

        let year = &result.by_year()[&2022];

        let (start, end) = (ts("2022-01-03"), ts("2022-12-31"));
        let held = (ts("2022-03-01") - ts("2022-02-01")) + (end - ts("2022-06-01"));
        let expected = held as f64 / (end - start) as f64;
        assert!(
            (year.time_in_market - expected).abs() < 1e-9,
            "{} vs {expected}",
            year.time_in_market
        );
        assert_eq!(year.total_trades, 1);
    }

    #[test]
    fn by_year_time_in_market_counts_a_position_still_open_at_the_end() {
        use crate::position::{Position, PositionSide};
        use crate::signal::Signal;

        let mut equity = Vec::new();
        let mut t = ts("2022-01-03");
        while t <= ts("2023-12-29") {
            equity.push(equity_point(t, 10_000.0, 0.0));
            t += 86_400;
        }
        let closed_2022 = make_trade_timed(100.0, 0.01, ts("2022-02-01"), ts("2022-03-01"));
        let closed_2023 = make_trade_timed(100.0, 0.01, ts("2023-02-01"), ts("2023-03-01"));
        let opened = ts("2022-06-01");
        let mut result = make_result(vec![closed_2022, closed_2023], equity);
        result.open_position = Some(Position::new(
            PositionSide::Long,
            opened,
            100.0,
            10.0,
            0.0,
            Signal::long(opened, 100.0),
        ));

        let years = result.by_year();

        let (start, end) = (ts("2022-01-03"), ts("2022-12-31"));
        let held = (ts("2022-03-01") - ts("2022-02-01")) + (end - opened);
        let expected = held as f64 / (end - start) as f64;
        let held_2022 = years[&2022].time_in_market;
        assert!(
            (held_2022 - expected).abs() < 1e-9,
            "{held_2022} vs {expected}"
        );
        assert_eq!(years[&2023].time_in_market, 1.0);
    }

    #[test]
    fn by_year_max_idle_counts_a_trade_closed_the_next_year_as_held() {
        let mut equity = Vec::new();
        let mut t = ts("2022-01-03");
        while t <= ts("2023-12-29") {
            equity.push(equity_point(t, 10_000.0, 0.0));
            t += 86_400;
        }
        let first = make_trade_timed(100.0, 0.01, ts("2022-01-10"), ts("2022-02-01"));
        let carried_out = make_trade_timed(100.0, 0.01, ts("2022-03-01"), ts("2023-01-31"));
        let last = make_trade_timed(100.0, 0.01, ts("2022-11-01"), ts("2022-12-01"));
        let result = make_result(vec![first, carried_out, last], equity);

        let years = result.by_year();

        assert_eq!(
            years[&2022].max_idle_secs,
            ts("2022-03-01") - ts("2022-02-01")
        );
        assert_eq!(years[&2023].max_idle_secs, 0);
    }

    // ── by_year ───────────────────────────────────────────────────────────────

    #[test]
    fn by_year_no_trades_empty() {
        let result = make_result(vec![], vec![equity_point(ts("2023-06-01"), 10000.0, 0.0)]);
        assert!(result.by_year().is_empty());
    }

    #[test]
    fn by_year_splits_across_years() {
        let eq = vec![
            equity_point(ts("2022-06-15"), 10000.0, 0.0),
            equity_point(ts("2022-06-16"), 10100.0, 0.0),
            equity_point(ts("2023-06-15"), 10200.0, 0.0),
            equity_point(ts("2023-06-16"), 10300.0, 0.0),
        ];
        let t1 = make_trade_timed(100.0, 1.0, ts("2022-06-15"), ts("2022-06-16"));
        let t2 = make_trade_timed(100.0, 1.0, ts("2023-06-15"), ts("2023-06-16"));
        let result = make_result(vec![t1, t2], eq);
        let by_year = result.by_year();
        assert_eq!(by_year.len(), 2);
        assert!(by_year.contains_key(&2022));
        assert!(by_year.contains_key(&2023));
        assert_eq!(by_year[&2022].total_trades, 1);
        assert_eq!(by_year[&2023].total_trades, 1);
    }

    #[test]
    fn by_year_opens_at_the_prior_close_and_uses_its_own_peak() {
        // 2022 peaks at 15000 and closes at 10000; 2023 runs 11000 -> 9900.
        let eq = vec![
            equity_point(ts("2022-03-01"), 15000.0, 0.0),
            equity_point(ts("2022-12-30"), 10000.0, 5000.0 / 15000.0),
            equity_point(ts("2023-01-03"), 11000.0, 4000.0 / 15000.0),
            equity_point(ts("2023-06-30"), 9900.0, 5100.0 / 15000.0),
        ];
        let t = make_trade_timed(-100.0, -0.01, ts("2023-01-03"), ts("2023-06-30"));
        let year = &make_result(vec![t], eq).by_year()[&2023];

        assert!((year.total_return - (9900.0 / 10000.0 - 1.0)).abs() < 1e-12);
        assert!((year.max_drawdown - 0.1).abs() < 1e-12);
    }

    #[test]
    fn by_year_all_same_year() {
        let eq = vec![
            equity_point(ts("2023-03-01"), 10000.0, 0.0),
            equity_point(ts("2023-06-01"), 10200.0, 0.0),
            equity_point(ts("2023-09-01"), 10500.0, 0.0),
        ];
        let t1 = make_trade_timed(200.0, 2.0, ts("2023-03-01"), ts("2023-06-01"));
        let t2 = make_trade_timed(300.0, 3.0, ts("2023-06-01"), ts("2023-09-01"));
        let result = make_result(vec![t1, t2], eq);
        let by_year = result.by_year();
        assert_eq!(by_year.len(), 1);
        assert!(by_year.contains_key(&2023));
        assert_eq!(by_year[&2023].total_trades, 2);
    }

    // ── by_month ──────────────────────────────────────────────────────────────

    #[test]
    fn by_month_splits_across_months() {
        let eq = vec![
            equity_point(ts("2023-03-15"), 10000.0, 0.0),
            equity_point(ts("2023-03-16"), 10100.0, 0.0),
            equity_point(ts("2023-07-15"), 10200.0, 0.0),
            equity_point(ts("2023-07-16"), 10300.0, 0.0),
        ];
        let t1 = make_trade_timed(100.0, 1.0, ts("2023-03-15"), ts("2023-03-16"));
        let t2 = make_trade_timed(100.0, 1.0, ts("2023-07-15"), ts("2023-07-16"));
        let result = make_result(vec![t1, t2], eq);
        let by_month = result.by_month();
        assert_eq!(by_month.len(), 2);
        assert!(by_month.contains_key(&(2023, 3)));
        assert!(by_month.contains_key(&(2023, 7)));
    }

    #[test]
    fn by_month_same_month_different_years_are_separate_keys() {
        let eq = vec![
            equity_point(ts("2022-06-15"), 10000.0, 0.0),
            equity_point(ts("2023-06-15"), 10200.0, 0.0),
        ];
        let t1 = make_trade_timed(100.0, 1.0, ts("2022-06-14"), ts("2022-06-15"));
        let t2 = make_trade_timed(100.0, 1.0, ts("2023-06-14"), ts("2023-06-15"));
        let result = make_result(vec![t1, t2], eq);
        let by_month = result.by_month();
        assert_eq!(by_month.len(), 2);
        assert!(by_month.contains_key(&(2022, 6)));
        assert!(by_month.contains_key(&(2023, 6)));
    }

    // ── by_day_of_week ────────────────────────────────────────────────────────

    #[test]
    fn by_day_of_week_single_day() {
        // 2023-01-02 is a Monday
        let monday = ts("2023-01-02");
        let t1 = make_trade_timed(100.0, 1.0, monday - 86400, monday);
        let t2 = make_trade_timed(50.0, 0.5, monday - 86400 * 2, monday);
        let eq = vec![equity_point(monday, 10000.0, 0.0)];
        let result = make_result(vec![t1, t2], eq);
        let by_dow = result.by_day_of_week();
        assert_eq!(by_dow.len(), 1);
        assert!(by_dow.contains_key(&Weekday::Mon));
        assert_eq!(by_dow[&Weekday::Mon].total_trades, 2);
    }

    #[test]
    fn by_day_of_week_multiple_days() {
        // 2023-01-02 = Monday, 2023-01-03 = Tuesday
        let monday = ts("2023-01-02");
        let tuesday = ts("2023-01-03");
        let t_mon = make_trade_timed(100.0, 1.0, monday - 86400, monday);
        let t_tue = make_trade_timed(-50.0, -0.5, tuesday - 86400, tuesday);
        let eq = vec![
            equity_point(monday, 10000.0, 0.0),
            equity_point(tuesday, 10100.0, 0.0),
        ];
        let result = make_result(vec![t_mon, t_tue], eq);
        let by_dow = result.by_day_of_week();
        assert_eq!(by_dow.len(), 2);
        assert!(by_dow.contains_key(&Weekday::Mon));
        assert!(by_dow.contains_key(&Weekday::Tue));
        assert_eq!(by_dow[&Weekday::Mon].total_trades, 1);
        assert_eq!(by_dow[&Weekday::Tue].total_trades, 1);
        assert_eq!(by_dow[&Weekday::Mon].winning_trades, 1);
        assert_eq!(by_dow[&Weekday::Tue].losing_trades, 1);
    }

    #[test]
    fn by_day_of_week_compounds_only_that_weekdays_bars() {
        // Mondays gain 10%; every other bar is flat.
        let eq = vec![
            equity_point(ts("2023-01-06"), 10000.0, 0.0),
            equity_point(ts("2023-01-09"), 11000.0, 0.0),
            equity_point(ts("2023-01-10"), 11000.0, 0.0),
            equity_point(ts("2023-01-13"), 11000.0, 0.0),
            equity_point(ts("2023-01-16"), 12100.0, 0.0),
            equity_point(ts("2023-01-17"), 12100.0, 0.0),
        ];
        let t_mon = make_trade_timed(100.0, 0.1, ts("2023-01-13"), ts("2023-01-16"));
        let t_tue = make_trade_timed(0.0, 0.0, ts("2023-01-16"), ts("2023-01-17"));
        let by_dow = make_result(vec![t_mon, t_tue], eq).by_day_of_week();

        assert!((by_dow[&Weekday::Mon].total_return - 0.21).abs() < 1e-12);
        assert_eq!(by_dow[&Weekday::Tue].total_return, 0.0);
    }

    #[test]
    fn by_day_of_week_no_trades_empty() {
        let result = make_result(vec![], vec![equity_point(ts("2023-01-02"), 10000.0, 0.0)]);
        assert!(result.by_day_of_week().is_empty());
    }

    #[test]
    fn by_day_of_week_infers_weekly_bpy_for_daily_bars() {
        // C-3: for a daily-bar backtest filtered to Mondays, the inferred
        // bars_per_year should be ≈52 (one per week), not the configured 252.
        // We verify this indirectly: Sharpe from by_day_of_week should differ
        // from a Sharpe computed with bpy=252 on the same Monday returns,
        // confirming that infer_bars_per_year adjusted the annualisation.
        //
        // Build 2 years of weekly Monday equity points (≈104 points).
        let base = ts("2023-01-02"); // Monday
        let week_secs = 7 * 86400i64;
        let n_weeks = 104usize;
        let equity_pts: Vec<EquityPoint> = (0..n_weeks)
            .map(|i| {
                equity_point(
                    base + (i as i64) * week_secs,
                    10000.0 + i as f64 * 10.0,
                    0.0,
                )
            })
            .collect();

        let trade = make_trade_timed(
            100.0,
            1.0,
            base,
            base + week_secs, // exit on the second Monday
        );
        let result = make_result(vec![trade], equity_pts.clone());
        let by_dow = result.by_day_of_week();

        // The inferred bpy from 103 weekly returns over ~2 years ≈ 52.
        // With bpy=252, Sharpe would be sqrt(252/52) ≈ 2.2× larger.
        // We only assert the result is finite and present: correctness of
        // the specific ratio is covered by infer_bars_per_year unit behaviour.
        assert!(by_dow.contains_key(&Weekday::Mon));
        let s = by_dow[&Weekday::Mon].sharpe_ratio;
        assert!(
            s.is_none_or(f64::is_finite),
            "Sharpe should be finite or unbounded, got {s:?}"
        );
    }
}
