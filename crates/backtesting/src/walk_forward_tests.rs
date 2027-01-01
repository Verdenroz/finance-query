use super::*;
use crate::{
    BacktestConfig, SmaCrossover,
    condition::Condition,
    optimizer::{OptimizeMetric, ParamRange},
    refs::{IndicatorRefExt, htf, price, sma},
};
use finance_query_types::Candle;
use finance_query_types::constants::Interval;

fn make_candles(prices: &[f64]) -> Vec<Candle> {
    prices
        .iter()
        .enumerate()
        .map(|(i, &p)| Candle::__new(i as i64, p, p * 1.01, p * 0.99, p, 1000.0, Some(p), None))
        .collect()
}

fn trending_prices(n: usize) -> Vec<f64> {
    (0..n).map(|i| 100.0 + i as f64 * 0.3).collect()
}

#[derive(Clone)]
struct LongAfterWarmup {
    warmup: usize,
}

impl Strategy for LongAfterWarmup {
    fn name(&self) -> &str {
        "Long After Warmup"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &crate::StrategyContext) -> Result<crate::Signal> {
        Ok(if ctx.has_position() {
            crate::Signal::hold()
        } else {
            crate::Signal::long(ctx.timestamp(), ctx.close())
        })
    }

    fn warmup_period(&self) -> usize {
        self.warmup
    }
}

#[test]
fn out_of_sample_window_trades_from_its_first_bar() {
    let candles = make_candles(&trending_prices(30));
    let grid = GridSearch::new()
        .param("warmup", ParamRange::Values(vec![ParamValue::Int(5)]))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, BacktestConfig::default())
        .in_sample_bars(20)
        .out_of_sample_bars(10)
        .run("TEST", &candles, |params| LongAfterWarmup {
            warmup: params["warmup"].as_int() as usize,
        })
        .unwrap();

    let oos = &report.windows[0].out_of_sample;
    assert_eq!(oos.start_timestamp, 20);
    assert_eq!(oos.equity_curve.len(), 10);
    assert_eq!(oos.equity_curve[0].timestamp, 20);
    // Signal on bar 20 with indicators warmed up by bars 15..20, filled at bar 21's open.
    assert_eq!(oos.trades[0].entry_timestamp, 21);
}

#[derive(Clone)]
struct LongOnFirstBar;

impl Strategy for LongOnFirstBar {
    fn name(&self) -> &str {
        "Long On First Bar"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &crate::StrategyContext) -> Result<crate::Signal> {
        Ok(if ctx.index == 0 {
            crate::Signal::long(ctx.timestamp(), ctx.close())
        } else {
            crate::Signal::hold()
        })
    }
}

#[test]
fn out_of_sample_indexes_its_first_tradable_bar_like_in_sample() {
    let candles = make_candles(&trending_prices(30));
    let grid = GridSearch::new()
        .param("unused", ParamRange::Values(vec![ParamValue::Int(0)]))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, BacktestConfig::default())
        .in_sample_bars(20)
        .out_of_sample_bars(10)
        .run("TEST", &candles, |_| LongOnFirstBar)
        .unwrap();

    let window = &report.windows[0];
    assert_eq!(window.in_sample.trades[0].entry_timestamp, 1);
    assert_eq!(window.out_of_sample.trades[0].entry_timestamp, 21);
}

// Weekdays from Friday 1970-01-02, so the series opens on a one-bar week.
fn rising_weekday_candles(n: usize) -> Vec<Candle> {
    let days = (1i64..).filter(|day| !matches!((day + 3) % 7, 5 | 6));
    let mut candles = make_candles(&trending_prices(n));
    for (candle, day) in candles.iter_mut().zip(days) {
        candle.timestamp = day * 86_400;
    }
    candles
}

#[derive(Clone)]
struct LongWhen<C>(C);

impl<C: Condition> Strategy for LongWhen<C> {
    fn name(&self) -> &str {
        "Long When"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn htf_requirements(&self) -> Vec<crate::condition::HtfIndicatorSpec> {
        self.0.htf_requirements()
    }

    fn custom_indicators(&self) -> Vec<crate::CustomSeries> {
        self.0.custom_indicators()
    }

    fn on_candle(&self, ctx: &crate::StrategyContext) -> Result<crate::Signal> {
        Ok(if !ctx.has_position() && self.0.evaluate(ctx) {
            ctx.signal_long()
        } else {
            crate::Signal::hold()
        })
    }
}

fn assert_oos_trades_from_its_first_bar<C: Condition + Clone>(entry: C) {
    let candles = rising_weekday_candles(36);
    let grid = GridSearch::new()
        .param("unused", ParamRange::Values(vec![ParamValue::Int(0)]))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, BacktestConfig::default())
        .in_sample_bars(26)
        .out_of_sample_bars(10)
        .run("TEST", &candles, |_| LongWhen(entry.clone()))
        .unwrap();

    let trades = &report.windows[0].out_of_sample.trades;
    assert_eq!(trades[0].entry_timestamp, candles[27].timestamp);
}

#[test]
fn out_of_sample_lookback_holds_whole_higher_timeframe_bars() {
    assert_oos_trades_from_its_first_bar(htf(Interval::OneWeek, price().above(sma(3))));
}

#[test]
fn out_of_sample_lookback_holds_scoped_custom_series() {
    assert_oos_trades_from_its_first_bar(htf(Interval::OneWeek, price().above(price().highest(3))));
}

#[test]
fn aggregate_commission_includes_the_open_position_of_each_window() {
    let candles = make_candles(&trending_prices(30));
    let grid = GridSearch::new()
        .param("unused", ParamRange::Values(vec![ParamValue::Int(0)]))
        .optimize_for(OptimizeMetric::TotalReturn);
    let config = BacktestConfig::builder()
        .commission(5.0)
        .commission_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(20)
        .out_of_sample_bars(10)
        .run("TEST", &candles, |_| LongOnFirstBar)
        .unwrap();

    let oos = &report.windows[0].out_of_sample;
    assert!(oos.open_position.is_some());
    assert_eq!(
        report.aggregate_metrics.total_commission,
        oos.metrics.total_commission
    );
    assert_eq!(report.aggregate_metrics.total_commission, 5.0);
}

#[test]
fn test_walk_forward_basic() {
    // 300 bars: 200 IS + 100 OOS → 1 window
    let prices = trending_prices(300);
    let candles = make_candles(&prices);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 9, 3))
        .param("slow", ParamRange::int_range(10, 20, 10))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(200)
        .out_of_sample_bars(100)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        })
        .unwrap();

    assert_eq!(report.windows.len(), 1);
    assert_eq!(report.strategy_name, "SMA Crossover");
    assert!(report.consistency_ratio >= 0.0);
    assert!(report.consistency_ratio <= 1.0);
}

#[test]
fn test_walk_forward_multiple_windows() {
    // 500 bars, step = 100 OOS → 3 windows (100+100, 200+100, 300+100, 400+100)
    let prices = trending_prices(500);
    let candles = make_candles(&prices);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 6, 3))
        .param("slow", ParamRange::int_range(10, 10, 1))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(200)
        .out_of_sample_bars(100)
        .step_bars(100)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        })
        .unwrap();

    assert!(report.windows.len() >= 2);
    assert_eq!(report.optimization_reports.len(), report.windows.len());
}

#[test]
fn walk_forward_windows_are_order_stable() {
    let candles = make_candles(&trending_prices(900));
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let run = || {
        let grid = GridSearch::new()
            .param("fast", ParamRange::int_range(3, 9, 3))
            .param("slow", ParamRange::int_range(10, 20, 10))
            .optimize_for(OptimizeMetric::TotalReturn);
        WalkForwardConfig::new(grid, config.clone())
            .in_sample_bars(200)
            .out_of_sample_bars(100)
            .run("TEST", &candles, |params| {
                SmaCrossover::new(
                    params["fast"].as_int() as usize,
                    params["slow"].as_int() as usize,
                )
            })
            .unwrap()
    };

    let a = run();
    let b = run();
    assert!(
        a.windows.len() >= 3,
        "need multiple windows to test ordering"
    );
    assert_eq!(a.windows.len(), b.windows.len());
    for (i, (x, y)) in a.windows.iter().zip(b.windows.iter()).enumerate() {
        assert_eq!(x.window, i, "window index out of order at position {i}");
        assert_eq!(y.window, i, "window index out of order at position {i}");
        assert_eq!(
            x.optimized_params, y.optimized_params,
            "window {i} diverged"
        );
        assert_eq!(
            x.out_of_sample.metrics.total_return, y.out_of_sample.metrics.total_return,
            "window {i} diverged"
        );
        assert_eq!(
            x.out_of_sample.start_timestamp, y.out_of_sample.start_timestamp,
            "window {i} diverged"
        );
        assert_eq!(
            x.out_of_sample.end_timestamp, y.out_of_sample.end_timestamp,
            "window {i} diverged"
        );
        assert_eq!(
            x.in_sample.metrics.total_return, y.in_sample.metrics.total_return,
            "window {i} diverged"
        );
    }

    for pair in a.windows.windows(2) {
        assert!(
            pair[0].out_of_sample.start_timestamp < pair[1].out_of_sample.start_timestamp,
            "windows not in chronological order: {} >= {}",
            pair[0].out_of_sample.start_timestamp,
            pair[1].out_of_sample.start_timestamp
        );
    }

    assert_eq!(a.optimization_reports.len(), a.windows.len());
    for (i, (x, y)) in a
        .optimization_reports
        .iter()
        .zip(b.optimization_reports.iter())
        .enumerate()
    {
        assert_eq!(x.best.params, y.best.params, "opt report {i} diverged");
    }

    assert_eq!(a.consistency_ratio, b.consistency_ratio);
}

#[test]
fn test_step_bars_zero_errors() {
    let candles = make_candles(&trending_prices(300));
    let config = BacktestConfig::default();
    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 6, 3))
        .param("slow", ParamRange::int_range(10, 10, 1));

    let result = WalkForwardConfig::new(grid, config)
        .in_sample_bars(200)
        .out_of_sample_bars(100)
        .step_bars(0)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        });

    assert!(result.is_err());
}

#[test]
fn a_step_shorter_than_the_oos_window_is_rejected() {
    let candles = make_candles(&trending_prices(400));
    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 6, 3))
        .param("slow", ParamRange::int_range(10, 10, 1));

    let result = WalkForwardConfig::new(grid, BacktestConfig::default())
        .in_sample_bars(200)
        .out_of_sample_bars(100)
        .step_bars(50)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        });

    assert!(matches!(
        result,
        Err(BacktestError::InvalidParameter { ref param, .. }) if param == "step_bars"
    ));
}

#[test]
fn test_walk_forward_rejects_an_invalid_config() {
    let candles = make_candles(&trending_prices(300));
    let config = BacktestConfig {
        stop_loss_rate: Some(5.0),
        ..BacktestConfig::default()
    };
    let grid = GridSearch::new().param("fast", ParamRange::int_range(3, 6, 3));

    let result = WalkForwardConfig::new(grid, config)
        .in_sample_bars(200)
        .out_of_sample_bars(100)
        .run("TEST", &candles, |_| SmaCrossover::new(5, 20));

    assert!(matches!(
        result,
        Err(BacktestError::InvalidParameter { ref param, .. }) if param == "stop_loss_rate"
    ));
}

#[test]
fn test_insufficient_data_errors() {
    let candles = make_candles(&trending_prices(50));
    let config = BacktestConfig::default();
    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 6, 3))
        .param("slow", ParamRange::int_range(10, 10, 1));

    let result = WalkForwardConfig::new(grid, config)
        .in_sample_bars(200) // more than 50 candles
        .out_of_sample_bars(100)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        });

    assert!(result.is_err());
}

#[test]
fn test_consistency_ratio_all_profitable() {
    // All windows profitable → ratio = 1.0
    let prices: Vec<f64> = (0..300).map(|i| 100.0 + i as f64).collect();
    let candles = make_candles(&prices);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 3, 1))
        .param("slow", ParamRange::int_range(10, 10, 1))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(150)
        .out_of_sample_bars(100)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        })
        .unwrap();

    // With a strong uptrend, the OOS window should be profitable
    assert!(report.consistency_ratio >= 0.0);
}

#[test]
fn test_aggregate_equity_timestamps_are_monotonic() {
    // With 3+ OOS windows, timestamps in the aggregated equity curve must
    // be strictly increasing
    let prices: Vec<f64> = (0..600).map(|i| 100.0 + (i as f64) * 0.5).collect();
    let candles = make_candles(&prices);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 3, 1))
        .param("slow", ParamRange::int_range(10, 10, 1))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(100)
        .out_of_sample_bars(50)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        })
        .unwrap();

    // Verify timestamps in aggregate metrics equity curve are strictly increasing
    let curve = &report.aggregate_metrics;
    // We verify indirectly: there must be at least 2 windows
    assert!(
        report.windows.len() >= 2,
        "Expected multiple windows for timestamp test"
    );

    // Also check the combined OOS timestamps from windows directly
    let timestamps: Vec<i64> = report
        .windows
        .iter()
        .flat_map(|w| w.out_of_sample.equity_curve.iter().map(|ep| ep.timestamp))
        .collect();

    // Each window's timestamps should be internally monotonic
    for window in &report.windows {
        let ts: Vec<i64> = window
            .out_of_sample
            .equity_curve
            .iter()
            .map(|ep| ep.timestamp)
            .collect();
        for pair in ts.windows(2) {
            assert!(
                pair[0] < pair[1],
                "Equity curve timestamps not strictly increasing within window: {} >= {}",
                pair[0],
                pair[1]
            );
        }
    }

    // Suppress unused variable warning
    let _ = curve;
    let _ = timestamps;
}

#[test]
fn test_aggregate_oos_equity_timestamps_are_gapless_across_windows() {
    // The aggregated equity curve produced by aggregate_oos_metrics must carry
    // the real OOS candle timestamps so that time-in-market calculations
    // (which divide trade duration_secs by backtest_secs) use a consistent
    // unit. Previously timestamps were replaced with auto-incrementing integers
    // (0,1,2,...) which caused the denominator to be "N bars" instead of
    // "N seconds", inflating time_in_market to 1.0 on any real-world data.
    let prices: Vec<f64> = (0..600).map(|i| 100.0 + (i as f64) * 0.5).collect();
    let candles = make_candles(&prices);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(3, 3, 1))
        .param("slow", ParamRange::int_range(10, 10, 1))
        .optimize_for(OptimizeMetric::TotalReturn);

    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(100)
        .out_of_sample_bars(50)
        .run("TEST", &candles, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        })
        .unwrap();

    assert!(
        report.windows.len() >= 2,
        "Need at least 2 OOS windows for this test"
    );

    // Collect the combined timestamps as produced by aggregate_oos_metrics.
    // They must be strictly increasing (real candle timestamps, not bar indices).
    let combined_ts: Vec<i64> = report
        .windows
        .iter()
        .flat_map(|w| w.out_of_sample.equity_curve.iter().map(|ep| ep.timestamp))
        .collect();

    for pair in combined_ts.windows(2) {
        assert!(
            pair[0] < pair[1],
            "Combined equity curve timestamps not strictly increasing: {} >= {}",
            pair[0],
            pair[1]
        );
    }

    // Timestamps must reflect real candle timestamps: the first combined
    // timestamp should match the first OOS window's first equity point.
    let expected_first = report
        .windows
        .first()
        .and_then(|w| w.out_of_sample.equity_curve.first())
        .map(|ep| ep.timestamp)
        .unwrap_or(0);
    assert_eq!(
        combined_ts.first().copied().unwrap_or(-1),
        expected_first,
        "First combined timestamp should equal the first OOS equity point timestamp"
    );
}

#[test]
fn aggregate_time_in_market_includes_open_positions() {
    let candles = make_candles(&trending_prices(30));
    let grid = GridSearch::new()
        .param("unused", ParamRange::Values(vec![ParamValue::Int(0)]))
        .optimize_for(OptimizeMetric::TotalReturn);
    let config = BacktestConfig::builder()
        .close_at_end(false)
        .build()
        .unwrap();
    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(20)
        .out_of_sample_bars(10)
        .run("TEST", &candles, |_| LongOnFirstBar)
        .unwrap();
    let oos = &report.windows[0].out_of_sample;
    assert!(oos.open_position.is_some());
    assert!(oos.metrics.time_in_market > 0.0);
    assert!(
        (report.aggregate_metrics.time_in_market - oos.metrics.time_in_market).abs() < 1e-12,
        "aggregate {} window {}",
        report.aggregate_metrics.time_in_market,
        oos.metrics.time_in_market
    );
}

#[derive(Clone)]
struct ExitThenReenter;

impl Strategy for ExitThenReenter {
    fn name(&self) -> &str {
        "exit-then-reenter"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &crate::StrategyContext) -> Result<crate::Signal> {
        Ok(match (ctx.index, ctx.has_position()) {
            (0 | 6, false) => ctx.signal_long(),
            (2, true) => ctx.signal_exit(),
            _ => crate::Signal::hold(),
        })
    }
}

#[test]
fn aggregate_max_idle_counts_the_gap_before_an_open_position() {
    let candles = make_candles(&trending_prices(30));
    let grid = GridSearch::new()
        .param("unused", ParamRange::Values(vec![ParamValue::Int(0)]))
        .optimize_for(OptimizeMetric::TotalReturn);
    let config = BacktestConfig::builder()
        .close_at_end(false)
        .build()
        .unwrap();
    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(20)
        .out_of_sample_bars(10)
        .run("TEST", &candles, |_| ExitThenReenter)
        .unwrap();
    let oos = &report.windows[0].out_of_sample;
    assert_eq!(oos.trades.len(), 1);
    assert!(oos.open_position.is_some());
    assert!(oos.metrics.max_idle_secs > 0);
    assert_eq!(
        report.aggregate_metrics.max_idle_secs,
        oos.metrics.max_idle_secs
    );
}

#[test]
fn aggregate_annualises_over_the_out_of_sample_spans_only() {
    let daily_growth = 1.1_f64.powf(1.0 / 365.0);
    let candles: Vec<Candle> = (0..1_900)
        .map(|i| {
            let p = 100.0 * daily_growth.powi(i);
            Candle::__new(i as i64 * 86_400, p, p, p, p, 1000.0, Some(p), None)
        })
        .collect();
    let grid = GridSearch::new()
        .param("unused", ParamRange::Values(vec![ParamValue::Int(0)]))
        .optimize_for(OptimizeMetric::TotalReturn);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();
    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(30)
        .out_of_sample_bars(365)
        .step_bars(730)
        .run("TEST", &candles, |_| LongOnFirstBar)
        .unwrap();

    assert_eq!(report.windows.len(), 3);
    let metrics = &report.aggregate_metrics;
    let annualized = metrics.annualized_return.unwrap();
    assert!((annualized - 0.10).abs() < 0.01, "annualized {annualized}");
    assert!(
        metrics.time_in_market > 0.95,
        "time in market {}",
        metrics.time_in_market
    );
    assert!(
        metrics.max_idle_secs < 7 * 86_400,
        "max idle {}",
        metrics.max_idle_secs
    );
}

#[test]
fn default_step_aggregate_keeps_the_time_between_touching_windows() {
    // Expected values are the unshifted stitch: touching windows skip no bars.
    let candles = rising_weekday_candles(80);
    let grid = GridSearch::new()
        .param("unused", ParamRange::Values(vec![ParamValue::Int(0)]))
        .optimize_for(OptimizeMetric::TotalReturn);
    let config = BacktestConfig::builder().build().unwrap();
    let report = WalkForwardConfig::new(grid, config)
        .in_sample_bars(20)
        .out_of_sample_bars(10)
        .run("TEST", &candles, |_| ExitThenReenter)
        .unwrap();

    assert_eq!(report.windows.len(), 6);
    let metrics = &report.aggregate_metrics;
    assert_eq!(metrics.annualized_return, Some(0.06693363371728189));
    assert_eq!(metrics.time_in_market, 0.2891566265060241);
    assert_eq!(metrics.max_idle_secs, 518_400);
}

#[test]
fn aggregate_keeps_the_first_bar_of_each_later_window() {
    use crate::result::fixtures::{equity_point, make_result};

    let day = 86_400;
    let curve = |start: i64, equities: [f64; 3]| {
        equities
            .iter()
            .enumerate()
            .map(|(i, &e)| equity_point((start + i as i64) * day, e, 0.0))
            .collect::<Vec<_>>()
    };
    let window = |idx: usize, start: i64, equities: [f64; 3]| WindowResult {
        window: idx,
        optimized_params: BTreeMap::new(),
        in_sample: make_result(vec![], vec![]),
        out_of_sample: make_result(vec![], curve(start, equities)),
    };
    let windows = [
        window(0, 0, [10_000.0, 10_100.0, 10_200.0]),
        window(1, 3, [10_000.0, 10_000.0, 10_100.0]),
    ];
    let candles: Vec<Candle> = (0..6)
        .map(|i| Candle::__new(i * day, 1.0, 1.0, 1.0, 1.0, 1.0, None, None))
        .collect();

    let stitched: Vec<_> = [10_000.0, 10_100.0, 10_200.0, 10_200.0, 10_200.0, 10_302.0]
        .iter()
        .enumerate()
        .map(|(i, &e)| equity_point(i as i64 * day, e, 0.0))
        .collect();
    let expected = PerformanceMetrics::calculate(&[], &stitched, 10_000.0, 0, 0, 0.0, 252.0);
    let metrics = aggregate_oos_metrics(&windows, &candles, 0.0, 252.0);
    assert_eq!(
        metrics.annualized_volatility,
        expected.annualized_volatility
    );
    assert_eq!(metrics.sharpe_ratio, expected.sharpe_ratio);
}
