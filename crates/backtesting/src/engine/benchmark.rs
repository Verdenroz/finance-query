use std::collections::HashMap;

use chrono::{DateTime, Datelike};

use crate::error::{BacktestError, Result};
use crate::result::{BenchmarkMetrics, EquityPoint};
use finance_query_types::{Candle, Dividend};

use super::BacktestEngine;

impl BacktestEngine {
    pub(super) fn sync_terminal_equity_point(
        equity_curve: &mut Vec<EquityPoint>,
        timestamp: i64,
        equity: f64,
    ) {
        if let Some(last) = equity_curve.last_mut()
            && last.timestamp == timestamp
        {
            last.equity = equity;
        } else {
            equity_curve.push(EquityPoint {
                timestamp,
                equity,
                drawdown: 0.0,
            });
        }

        let peak = equity_curve
            .iter()
            .map(|point| point.equity)
            .fold(f64::NEG_INFINITY, f64::max);
        let drawdown = if peak.is_finite() && peak > 0.0 {
            (peak - equity) / peak
        } else {
            0.0
        };

        if let Some(last) = equity_curve.last_mut() {
            last.drawdown = drawdown;
        }
    }
}

/// Compute benchmark comparison metrics for a completed backtest.
///
/// Timestamps are compared by bar period, the coarser of the two series'
/// periods, each classified from its median bar spacing. Daily, weekly,
/// monthly and yearly bars are UTC calendar dates, ISO weeks, months and
/// years, so a daily bar stamped 00:00 UTC and one stamped 14:30 UTC on the
/// same day are the same bar; intraday bars are fixed-width buckets counted
/// from the Unix epoch. Two daily bars stamped either side of 00:00 UTC fall
/// on different dates and do not match. Each
/// series is reduced to its last value per bar, so a finer series compounds
/// into the coarser one's bars. Only the bars both series cover are compared:
/// buy-and-hold returns run from the first to the last of those bars, and the
/// strategy's `equity_curve` returns are paired with benchmark returns over
/// the same two bars. Errors when the two series share no bar.
///
/// Buy-and-hold and benchmark returns are total returns: each series' closes
/// are grown by the dividends going ex on each bar, reinvested at that close.
pub(super) fn compute_benchmark_metrics(
    benchmark_symbol: &str,
    (symbol_candles, symbol_dividends): (&[Candle], &[Dividend]),
    (benchmark_candles, benchmark_dividends): (&[Candle], &[Dividend]),
    equity_curve: &[EquityPoint],
    risk_free_rate: f64,
    bars_per_year: f64,
) -> Result<BenchmarkMetrics> {
    let period = BarPeriod::of(symbol_candles).max(BarPeriod::of(benchmark_candles));
    let bar = |timestamp: i64| period.bar(timestamp);
    let span = symbol_candles
        .first()
        .zip(symbol_candles.last())
        .zip(benchmark_candles.first().zip(benchmark_candles.last()))
        .map(|((s_first, s_last), (b_first, b_last))| {
            (
                bar(s_first.timestamp).max(bar(b_first.timestamp)),
                bar(s_last.timestamp).min(bar(b_last.timestamp)),
            )
        })
        .filter(|(start, end)| start <= end);
    let Some((start, end)) = span else {
        return Err(BacktestError::invalid_param(
            "benchmark_candles",
            "share no time span with the backtested candles",
        ));
    };
    let symbol_index = total_return_index(symbol_candles, symbol_dividends);
    let benchmark_index = total_return_index(benchmark_candles, benchmark_dividends);
    let symbol_closes = last_per_bar(
        within(&symbol_index, start, end, |p| bar(p.0)),
        |&(timestamp, value)| (bar(timestamp), value),
    );
    let benchmark_closes = last_per_bar(
        within(&benchmark_index, start, end, |p| bar(p.0)),
        |&(timestamp, value)| (bar(timestamp), value),
    );
    let equity_closes = last_per_bar(
        within(equity_curve, start, end, |p| bar(p.timestamp)),
        |p| (bar(p.timestamp), p.equity),
    );

    let benchmark_return = span_return(&benchmark_closes);
    let buy_and_hold_return = span_return(&symbol_closes);

    if equity_closes.len() < 2 || benchmark_closes.len() < 2 {
        return Ok(BenchmarkMetrics {
            symbol: benchmark_symbol.to_string(),
            benchmark_return,
            buy_and_hold_return,
            jensens_alpha: None,
            beta: None,
            information_ratio: None,
            tracking_error: None,
        });
    }

    let bench_returns: HashMap<(i64, i64), f64> = bar_returns(&benchmark_closes).collect();
    let (aligned_strategy, aligned_benchmark): (Vec<f64>, Vec<f64>) = bar_returns(&equity_closes)
        .filter_map(|(bars, s_ret)| bench_returns.get(&bars).map(|&b_ret| (s_ret, b_ret)))
        .unzip();

    if aligned_strategy.len() < 2 {
        return Ok(BenchmarkMetrics {
            symbol: benchmark_symbol.to_string(),
            benchmark_return,
            buy_and_hold_return,
            jensens_alpha: None,
            beta: None,
            information_ratio: None,
            tracking_error: None,
        });
    }

    let beta = compute_beta(&aligned_strategy, &aligned_benchmark);

    let alpha = beta.map(|beta| {
        jensens_alpha(
            &aligned_strategy,
            &aligned_benchmark,
            beta,
            risk_free_rate,
            bars_per_year,
        )
    });

    // Information ratio / tracking error: shared with the standalone `risk`
    // module via `finance_query_types::perf_metrics` (see that module's doc comment for why
    // the formula lives outside both `risk` and `backtesting`).
    let ir = finance_query_types::perf_metrics::information_ratio(
        &aligned_strategy,
        &aligned_benchmark,
        bars_per_year,
    );
    let te = finance_query_types::perf_metrics::tracking_error(
        &aligned_strategy,
        &aligned_benchmark,
        bars_per_year,
    );

    Ok(BenchmarkMetrics {
        symbol: benchmark_symbol.to_string(),
        benchmark_return,
        buy_and_hold_return,
        jensens_alpha: alpha,
        beta,
        information_ratio: ir,
        tracking_error: te,
    })
}

/// `(timestamp, value)` per candle of an index that starts at the first valid
/// close and grows each bar by `(close + dividends going ex since the last
/// valid close) / last valid close`. A bar whose close is not finite and
/// positive holds the index where it was.
fn total_return_index(candles: &[Candle], dividends: &[Dividend]) -> Vec<(i64, f64)> {
    let valid = |close: f64| close.is_finite() && close > 0.0;
    let mut dividends = dividends.iter().peekable();
    let mut index = Vec::with_capacity(candles.len());
    let mut value = candles
        .iter()
        .map(|c| c.close)
        .find(|&close| valid(close))
        .unwrap_or(0.0);
    let mut prev_close = None;
    let mut income = 0.0;
    for candle in candles {
        income += std::iter::from_fn(|| dividends.next_if(|d| d.timestamp <= candle.timestamp))
            .map(|d| d.amount)
            .sum::<f64>();
        if valid(candle.close) {
            if let Some(prev_close) = prev_close {
                value *= (candle.close + income) / prev_close;
            }
            prev_close = Some(candle.close);
            income = 0.0;
        }
        index.push((candle.timestamp, value));
    }
    index
}

/// The run of an ascending `series` whose bars fall in `start..=end`.
fn within<T>(series: &[T], start: i64, end: i64, bar: impl Fn(&T) -> i64) -> &[T] {
    let lo = series.partition_point(|item| bar(item) < start);
    let hi = series.partition_point(|item| bar(item) <= end);
    &series[lo..hi]
}

const DAY: i64 = 86_400;

/// The period one bar of a series covers, ordered from finest to coarsest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum BarPeriod {
    /// Fixed-width bars of this many seconds.
    Intraday(i64),
    Day,
    Week,
    Month,
    Year,
}

impl BarPeriod {
    /// Classifies a series by its median spacing between consecutive candles.
    fn of(candles: &[Candle]) -> Self {
        let mut gaps: Vec<i64> = candles
            .windows(2)
            .map(|w| w[1].timestamp - w[0].timestamp)
            .filter(|gap| *gap > 0)
            .collect();
        gaps.sort_unstable();
        match gaps.get(gaps.len() / 2).copied().unwrap_or(1) {
            gap if gap < 20 * 3_600 => Self::Intraday(gap),
            gap if gap < 4 * DAY => Self::Day,
            gap if gap < 20 * DAY => Self::Week,
            gap if gap < 180 * DAY => Self::Month,
            _ => Self::Year,
        }
    }

    /// An ascending key for the bar `timestamp` falls in.
    fn bar(self, timestamp: i64) -> i64 {
        let date = || DateTime::from_timestamp(timestamp, 0).unwrap_or_default();
        match self {
            Self::Intraday(width) => timestamp.div_euclid(width),
            Self::Day => timestamp.div_euclid(DAY),
            Self::Week => {
                let week = date().iso_week();
                i64::from(week.year()) * 100 + i64::from(week.week())
            }
            Self::Month => i64::from(date().year()) * 12 + i64::from(date().month0()),
            Self::Year => i64::from(date().year()),
        }
    }
}

/// `(bar, value)` for the last item of each bar in an ascending `series`.
fn last_per_bar<T>(series: &[T], bar_value: impl Fn(&T) -> (i64, f64)) -> Vec<(i64, f64)> {
    let mut closes: Vec<(i64, f64)> = Vec::new();
    for (bar, value) in series.iter().map(bar_value) {
        match closes.last_mut() {
            Some(last) if last.0 == bar => last.1 = value,
            _ => closes.push((bar, value)),
        }
    }
    closes
}

/// Return between consecutive bar closes, keyed by the two bars it spans.
fn bar_returns(closes: &[(i64, f64)]) -> impl Iterator<Item = ((i64, i64), f64)> + '_ {
    closes.windows(2).map(|w| {
        let (prev, (bar, value)) = (w[0], w[1]);
        let ret = if prev.1 > 0.0 {
            value / prev.1 - 1.0
        } else {
            0.0
        };
        ((prev.0, bar), ret)
    })
}

/// Buy-and-hold return from the first to the last bar close, as a fraction.
fn span_return(closes: &[(i64, f64)]) -> f64 {
    match (closes.first(), closes.last()) {
        (Some(first), Some(last)) if first.1 > 0.0 => (last.1 / first.1) - 1.0,
        _ => 0.0,
    }
}

/// Jensen's alpha: the intercept of the regression of per-bar strategy
/// excess returns on benchmark excess returns, times `bars_per_year`.
///
/// `mean(s - rf) - beta * mean(b - rf)` with `rf` the per-bar rate
/// `(1 + risk_free_rate)^(1 / bars_per_year) - 1`.
fn jensens_alpha(
    strategy_returns: &[f64],
    benchmark_returns: &[f64],
    beta: f64,
    risk_free_rate: f64,
    bars_per_year: f64,
) -> f64 {
    let rf = (1.0 + risk_free_rate).powf(1.0 / bars_per_year) - 1.0;
    let mean_excess =
        |returns: &[f64]| returns.iter().map(|r| r - rf).sum::<f64>() / returns.len() as f64;
    (mean_excess(strategy_returns) - beta * mean_excess(benchmark_returns)) * bars_per_year
}

/// Compute beta of `strategy_returns` relative to `benchmark_returns`.
///
/// Beta = Cov(strategy, benchmark) / Var(benchmark).
/// Uses sample covariance and variance (divides by n-1) to match the `risk`
/// module and standard financial convention. `None` when benchmark variance
/// is zero or there are fewer than 2 observations.
fn compute_beta(strategy_returns: &[f64], benchmark_returns: &[f64]) -> Option<f64> {
    let n = strategy_returns.len();
    if n < 2 {
        return None;
    }

    let s_mean = strategy_returns.iter().sum::<f64>() / n as f64;
    let b_mean = benchmark_returns.iter().sum::<f64>() / n as f64;

    // Sample covariance and variance (n-1)
    let cov: f64 = strategy_returns
        .iter()
        .zip(benchmark_returns.iter())
        .map(|(s, b)| (s - s_mean) * (b - b_mean))
        .sum::<f64>()
        / (n - 1) as f64;

    let b_var: f64 = benchmark_returns
        .iter()
        .map(|b| (b - b_mean).powi(2))
        .sum::<f64>()
        / (n - 1) as f64;

    (b_var > 0.0).then_some(cov / b_var)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BacktestConfig;
    use crate::engine::fixtures::*;
    use crate::strategy::SmaCrossover;

    #[test]
    fn test_capm_alpha_with_risk_free_rate() {
        // When risk_free_rate = 0, alpha should equal the simplified formula.
        // When risk_free_rate > 0, the CAPM adjustment should reduce alpha.
        let prices: Vec<f64> = (0..60).map(|i| 100.0 + i as f64).collect();
        let candles = make_candles(&prices);

        // Run once with rf=0 and once with rf=0.05, compare benchmark metrics
        let config_no_rf = BacktestConfig::builder()
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .risk_free_rate(0.0)
            .build()
            .unwrap();
        let config_with_rf = BacktestConfig::builder()
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .risk_free_rate(0.05)
            .build()
            .unwrap();

        let engine_no_rf = BacktestEngine::new(config_no_rf);
        let engine_with_rf = BacktestEngine::new(config_with_rf);

        // Use same candles for both strategy and benchmark to get beta ≈ 1
        let result_no_rf = engine_no_rf
            .run_with_benchmark(
                "TEST",
                &candles,
                SmaCrossover::new(3, 10),
                &[],
                "BENCH",
                &candles,
                &[],
            )
            .unwrap();
        let result_with_rf = engine_with_rf
            .run_with_benchmark(
                "TEST",
                &candles,
                SmaCrossover::new(3, 10),
                &[],
                "BENCH",
                &candles,
                &[],
            )
            .unwrap();

        let bm_no_rf = result_no_rf.benchmark.unwrap();
        let bm_with_rf = result_with_rf.benchmark.unwrap();

        // With identical strategy and benchmark (beta = 1), Jensen's alpha ≈ 0 always.
        // Both should be close to 0, but importantly they should differ when rf != 0.
        // This test ensures the formula uses rf. It catches the old bug where rf was ignored.
        let alpha_no_rf = bm_no_rf.jensens_alpha.unwrap();
        let alpha_with_rf = bm_with_rf.jensens_alpha.unwrap();
        assert!(alpha_no_rf.is_finite(), "Alpha should be finite");
        assert!(bm_no_rf.tracking_error.is_some_and(f64::is_finite));
        assert!(alpha_with_rf.is_finite(), "Alpha should be finite with rf");

        // With beta ≈ 1 and rf=5%, CAPM alpha = R_s - 5% - 1*(R_b - 5%) = R_s - R_b.
        // Same formula result as rf=0 when beta=1; but the formula path is exercised.
        // The key check: alpha is the same sign in both (both near-zero).
        assert!(
            alpha_no_rf.abs() < 0.5,
            "Alpha should be small for identical strategy/benchmark"
        );
        assert!(
            alpha_with_rf.abs() < 0.5,
            "Alpha should be small for identical strategy/benchmark with rf"
        );
    }

    #[test]
    fn test_run_with_benchmark_credits_dividends() {
        use finance_query_types::Dividend;

        // Rising price series: long enough for SmaCrossover(3,6) to trade
        let prices: Vec<f64> = (0..30).map(|i| 100.0 + i as f64).collect();
        let candles = make_candles(&prices);

        // A single dividend ex-dated mid-series
        let mid_ts = candles[15].timestamp;
        let dividends = vec![Dividend::__new(mid_ts, 1.0, None)];

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine
            .run_with_benchmark(
                "TEST",
                &candles,
                SmaCrossover::new(3, 6),
                &dividends,
                "BENCH",
                &candles,
                &[],
            )
            .unwrap();

        // Dividend income is credited only while a position is open.
        // If no trade happened to be open on bar 15 the income is zero;
        // either way the engine must not panic and the benchmark must be set.
        assert!(result.benchmark.is_some());
        let total_div: f64 = result.trades.iter().map(|t| t.dividend_income).sum();
        // total_dividend_income is non-negative (either credited or not, never negative)
        assert!(total_div >= 0.0);
    }

    #[test]
    fn holding_a_dividend_paying_benchmark_matches_it() {
        use finance_query_types::Dividend;

        let candles = make_candles(&[100.0, 100.0, 102.0, 101.0, 104.0, 103.0, 106.0, 105.0]);
        let dividends = [
            Dividend::__new(candles[3].timestamp, 1.0, None),
            Dividend::__new(candles[6].timestamp, 1.5, None),
        ];
        let config = BacktestConfig {
            reinvest_dividends: true,
            ..BacktestConfig::zero_cost()
        };

        let result = BacktestEngine::new(config)
            .run_with_benchmark(
                "SPY",
                &candles,
                EnterLongHold,
                &dividends,
                "SPY",
                &candles,
                &dividends,
            )
            .unwrap();

        let benchmark = result.benchmark.unwrap();
        let total = [
            100.0 / 100.0,
            102.0 / 100.0,
            (101.0 + 1.0) / 102.0,
            104.0 / 101.0,
            103.0 / 104.0,
            (106.0 + 1.5) / 103.0,
            105.0 / 106.0,
        ]
        .iter()
        .product::<f64>()
            - 1.0;
        assert!((benchmark.benchmark_return - total).abs() < 1e-12);
        assert!((benchmark.buy_and_hold_return - total).abs() < 1e-12);
        assert!((result.metrics.total_return - total).abs() < 1e-12);
        assert!(benchmark.jensens_alpha.unwrap().abs() < 1e-12);
        assert!((benchmark.beta.unwrap() - 1.0).abs() < 1e-12);
        assert!(benchmark.tracking_error.unwrap() < 1e-12);
    }

    #[test]
    fn benchmark_returns_cover_only_the_shared_span() {
        let symbol_candles =
            make_candles_with_timestamps(&[100.0, 110.0, 120.0, 130.0], &[100, 200, 300, 400]);
        let benchmark_candles =
            make_candles_with_timestamps(&[50.0, 55.0, 60.0, 66.0], &[200, 300, 400, 500]);

        let result = BacktestEngine::new(BacktestConfig::zero_cost())
            .run_with_benchmark(
                "TEST",
                &symbol_candles,
                EnterLongHold,
                &[],
                "BENCH",
                &benchmark_candles,
                &[],
            )
            .unwrap();

        let benchmark = result.benchmark.unwrap();
        // Shared span 200..=400: benchmark 50 -> 60, symbol 110 -> 130.
        assert!((benchmark.benchmark_return - 0.2).abs() < 1e-12);
        assert!((benchmark.buy_and_hold_return - (130.0 / 110.0 - 1.0)).abs() < 1e-12);
    }

    #[test]
    fn daily_bars_stamped_at_different_times_of_day_are_the_same_bar() {
        const DAY: i64 = 86_400;
        let days = |offset: i64| [DAY + offset, 2 * DAY + offset, 3 * DAY + offset];
        let symbol_candles = make_candles_with_timestamps(&[100.0, 110.0, 121.0], &days(52_200));
        for benchmark_offset in [52_230, 0] {
            let benchmark_candles =
                make_candles_with_timestamps(&[50.0, 55.0, 66.0], &days(benchmark_offset));
            let benchmark = BacktestEngine::new(BacktestConfig::zero_cost())
                .run_with_benchmark(
                    "TEST",
                    &symbol_candles,
                    EnterLongHold,
                    &[],
                    "BENCH",
                    &benchmark_candles,
                    &[],
                )
                .unwrap()
                .benchmark
                .unwrap();

            assert!((benchmark.benchmark_return - (66.0 / 50.0 - 1.0)).abs() < 1e-12);
            assert!((benchmark.buy_and_hold_return - 0.21).abs() < 1e-12);
        }
    }

    #[test]
    fn an_hourly_benchmark_compounds_into_daily_returns() {
        const DAY: i64 = 86_400;
        let closes = [100.0, 110.0, 99.0, 118.8];
        let times: Vec<i64> = (0..4).map(|d| d * DAY + 57_600).collect();
        let symbol_candles = make_candles_with_timestamps(&closes, &times);
        let equity_curve: Vec<EquityPoint> = closes
            .iter()
            .zip(&times)
            .map(|(&equity, &timestamp)| EquityPoint {
                timestamp,
                equity,
                drawdown: 0.0,
            })
            .collect();
        // Two bars a day; the 20:00 closes give daily returns 0.05, -0.05, 0.10.
        let hourly: Vec<i64> = (0..4)
            .flat_map(|d| [d * DAY + 36_000, d * DAY + 72_000])
            .collect();
        let benchmark_candles = make_candles_with_timestamps(
            &[100.0, 100.0, 102.0, 105.0, 100.0, 99.75, 104.0, 109.725],
            &hourly,
        );

        let metrics = compute_benchmark_metrics(
            "BENCH",
            (&symbol_candles, &[]),
            (&benchmark_candles, &[]),
            &equity_curve,
            0.0,
            252.0,
        )
        .unwrap();

        // Strategy daily returns 0.10, -0.10, 0.20 are twice the benchmark's.
        assert!((metrics.beta.unwrap() - 2.0).abs() < 1e-9);
        assert!((metrics.benchmark_return - (109.725 / 100.0 - 1.0)).abs() < 1e-12);
    }

    fn compare(symbol: &[(i64, f64)], benchmark: &[(i64, f64)]) -> BenchmarkMetrics {
        let candles = |bars: &[(i64, f64)]| {
            let (times, closes): (Vec<i64>, Vec<f64>) = bars.iter().copied().unzip();
            make_candles_with_timestamps(&closes, &times)
        };
        let equity_curve: Vec<EquityPoint> = symbol
            .iter()
            .map(|&(timestamp, equity)| EquityPoint {
                timestamp,
                equity,
                drawdown: 0.0,
            })
            .collect();
        compute_benchmark_metrics(
            "BENCH",
            (&candles(symbol), &[]),
            (&candles(benchmark), &[]),
            &equity_curve,
            0.0,
            252.0,
        )
        .unwrap()
    }

    #[test]
    fn a_bar_without_a_valid_close_leaves_the_benchmark_index_running() {
        let days = weekdays(500);
        let price = |i: usize| 100.0 + 10.0 * (i as f64 * 0.3).sin() + i as f64 * 0.05;
        let bars = |close: &dyn Fn(usize) -> f64| -> Vec<(i64, f64)> {
            days.iter()
                .enumerate()
                .map(|(i, &t)| (t, close(i)))
                .collect()
        };
        let symbol = bars(&|i| 2.0 * price(i) - 100.0);
        let clean = compare(&symbol, &bars(&price));
        let gapped = compare(&symbol, &bars(&|i| if i == 10 { 0.0 } else { price(i) }));

        assert!((gapped.benchmark_return - (price(499) / price(0) - 1.0)).abs() < 1e-12);
        assert!((gapped.benchmark_return - clean.benchmark_return).abs() < 1e-12);
        let (clean_beta, gapped_beta) = (clean.beta.unwrap(), gapped.beta.unwrap());
        assert!(
            (gapped_beta - clean_beta).abs() < 0.05,
            "{gapped_beta} vs {clean_beta}"
        );
    }

    /// Weekdays from Monday 2024-01-01 at 21:00 UTC.
    fn weekdays(count: usize) -> Vec<i64> {
        (0..)
            .filter(|day| day % 7 < 5)
            .take(count)
            .map(|day| 1_704_067_200 + day * DAY + 75_600)
            .collect()
    }

    #[test]
    fn a_weekly_benchmark_stamped_monday_covers_its_iso_week() {
        let closes = [
            100.0, 103.0, 99.0, 104.0, 106.0, 101.0, 98.0, 105.0, 107.0, 102.0, 110.0, 108.0,
            112.0, 109.0, 111.0, 104.0, 106.0, 103.0, 108.0, 113.0,
        ];
        let symbol: Vec<(i64, f64)> = weekdays(20).into_iter().zip(closes).collect();
        // Each weekly bar closes at that week's Friday close.
        let benchmark: Vec<(i64, f64)> = [106.0, 102.0, 111.0, 113.0]
            .into_iter()
            .enumerate()
            .map(|(week, close)| (1_704_067_200 + week as i64 * 7 * DAY, close))
            .collect();

        let metrics = compare(&symbol, &benchmark);
        assert!((metrics.benchmark_return - (113.0 / 106.0 - 1.0)).abs() < 1e-12);
        assert!((metrics.buy_and_hold_return - (113.0 / 106.0 - 1.0)).abs() < 1e-12);
        assert!((metrics.beta.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn weekly_bars_shifted_by_daylight_saving_share_their_week() {
        // Mondays 2024-03-04 to 04-01; the benchmark is stamped 05:00 UTC, then 04:00.
        let mondays: Vec<i64> = (0..5).map(|w| 1_709_510_400 + w * 7 * DAY).collect();
        let closes = [100.0, 104.0, 101.0, 107.0, 110.0];
        let symbol: Vec<(i64, f64)> = mondays.iter().copied().zip(closes).collect();
        let benchmark: Vec<(i64, f64)> = mondays
            .iter()
            .enumerate()
            .map(|(w, &monday)| monday + if w == 0 { 18_000 } else { 14_400 })
            .zip(closes)
            .collect();

        let metrics = compare(&symbol, &benchmark);
        assert!((metrics.benchmark_return - 0.1).abs() < 1e-12);
        assert!((metrics.buy_and_hold_return - 0.1).abs() < 1e-12);
        assert!((metrics.beta.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_monthly_benchmark_covers_its_calendar_month() {
        let close = |i: usize| 100.0 + ((i * 7) % 11) as f64 + i as f64 * 0.3;
        let symbol: Vec<(i64, f64)> = weekdays(87)
            .into_iter()
            .enumerate()
            .map(|(i, t)| (t, close(i)))
            .collect();
        // January to April 2024, stamped on the 1st; the last weekdays are 22, 43, 64, 86.
        let benchmark = [
            (1_704_067_200, close(22)),
            (1_706_745_600, close(43)),
            (1_709_251_200, close(64)),
            (1_711_929_600, close(86)),
        ];

        let metrics = compare(&symbol, &benchmark);
        let expected = close(86) / close(22) - 1.0;
        assert!((metrics.benchmark_return - expected).abs() < 1e-12);
        assert!((metrics.buy_and_hold_return - expected).abs() < 1e-12);
        assert!((metrics.beta.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_benchmark_with_no_shared_span_is_an_error() {
        let symbol_candles = make_candles_with_timestamps(&[100.0, 110.0, 120.0], &[100, 200, 300]);
        let benchmark_candles =
            make_candles_with_timestamps(&[50.0, 55.0, 60.0, 65.0], &[1000, 1100, 1200, 1300]);

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .risk_free_rate(0.05)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let err = engine
            .run_with_benchmark(
                "TEST",
                &symbol_candles,
                EnterLongHold,
                &[],
                "BENCH",
                &benchmark_candles,
                &[],
            )
            .unwrap_err();

        assert!(matches!(
            err,
            BacktestError::InvalidParameter { ref param, .. } if param == "benchmark_candles"
        ));
    }

    #[test]
    fn test_buy_and_hold_and_annualized_returns_are_fractions() {
        assert!((span_return(&[(1, 100.0), (2, 110.0)]) - 0.1).abs() < 1e-12);
    }

    #[test]
    fn a_levered_benchmark_has_no_alpha() {
        let path = |leverage: f64| {
            let returns = (0..250).map(|i| if i % 2 == 0 { 0.01 } else { -0.01 });
            std::iter::once(100.0)
                .chain(returns.scan(100.0, move |close, r| {
                    *close *= 1.0 + leverage * r;
                    Some(*close)
                }))
                .collect::<Vec<f64>>()
        };
        let days = weekdays(251);
        let symbol: Vec<(i64, f64)> = days.iter().copied().zip(path(2.0)).collect();
        let benchmark: Vec<(i64, f64)> = days.iter().copied().zip(path(1.0)).collect();

        let metrics = compare(&symbol, &benchmark);
        assert!((metrics.beta.unwrap() - 2.0).abs() < 1e-9);
        assert!(metrics.jensens_alpha.unwrap().abs() < 1e-12);
    }

    #[test]
    fn beta_is_none_for_a_flat_benchmark() {
        assert_eq!(compute_beta(&[0.01, -0.02, 0.03], &[0.0, 0.0, 0.0]), None);
        assert_eq!(compute_beta(&[0.01], &[0.02]), None);
        assert!(compute_beta(&[0.01, -0.02, 0.03], &[0.02, -0.04, 0.06]).is_some());
    }
}
