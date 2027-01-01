use super::*;
use crate::config::BacktestConfig;
use crate::engine::fixtures::*;
use crate::strategy::SmaCrossover;

#[test]
fn test_insufficient_data() {
    let candles = make_candles(&[100.0, 101.0, 102.0]); // Only 3 candles
    let config = BacktestConfig::default();
    let engine = BacktestEngine::new(config);
    let strategy = SmaCrossover::new(10, 20); // Needs at least 21 candles

    let result = engine.run("TEST", &candles, strategy);
    assert!(result.is_err());
}

/// The fundamental invariant: final cash (when no position is open) must equal
/// initial_capital plus the sum of all realized trade P&Ls.  This guards against
/// the double-counting of commissions that existed before the fix.
#[test]
fn test_commission_accounting_invariant() {
    // Steadily rising prices so SmaCrossover(3,6) will definitely enter and exit.
    let prices: Vec<f64> = (0..40)
        .map(|i| {
            if i < 30 {
                100.0 + i as f64
            } else {
                129.0 - (i - 30) as f64 * 5.0
            }
        })
        .collect();
    let candles = make_candles(&prices);

    // Use both flat AND percentage commission to expose any double-counting.
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission(5.0) // $5 flat fee per trade
        .commission_rate(0.001) // + 0.1% per trade
        .slippage_rate(0.0)
        .close_at_end(true)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config.clone());
    let result = engine
        .run("TEST", &candles, SmaCrossover::new(3, 6))
        .unwrap();

    // When all positions are closed, cash == initial_capital + sum(trade pnls)
    let sum_pnl: f64 = result.trades.iter().map(|t| t.pnl).sum();
    let expected = config.initial_capital + sum_pnl;
    let actual = result.final_equity;
    assert!(
        (actual - expected).abs() < 1e-6,
        "Commission accounting: final_equity {actual:.6} != initial_capital + sum(pnl) {expected:.6}",
    );
}

#[test]
fn test_unsorted_dividends_returns_error() {
    use finance_query_types::Dividend;

    let prices: Vec<f64> = (0..30).map(|i| 100.0 + i as f64).collect();
    let candles = make_candles(&prices);

    // Intentionally unsorted
    let dividends = vec![
        Dividend::__new(20, 1.0, None),
        Dividend::__new(10, 1.0, None),
    ];

    let engine = BacktestEngine::new(BacktestConfig::default());
    let result = engine.run_with_dividends("TEST", &candles, SmaCrossover::new(3, 6), &dividends);
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(
        msg.contains("sorted"),
        "error should mention sorting: {msg}"
    );
}

#[test]
fn test_short_dividend_is_liability() {
    use finance_query_types::Dividend;

    let candles = make_candles(&[100.0, 100.0, 100.0]);
    let dividends = vec![Dividend::__new(candles[2].timestamp, 1.0, None)];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .allow_short(true)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run_with_dividends("TEST", &candles, EnterShortHold, &dividends)
        .unwrap();

    assert_eq!(result.trades.len(), 1);
    assert!(result.trades[0].dividend_income < 0.0);
    assert!(result.final_equity < 10_000.0);
}

#[test]
fn test_open_position_final_equity_includes_accrued_dividends() {
    use finance_query_types::Dividend;

    let candles = make_candles(&[100.0, 100.0, 100.0]);
    let dividends = vec![Dividend::__new(candles[2].timestamp, 1.0, None)];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .close_at_end(false)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run_with_dividends("TEST", &candles, EnterLongHold, &dividends)
        .unwrap();

    assert!(result.open_position.is_some());
    assert!((result.final_equity - 10_100.0).abs() < 1e-6);
    let last_equity = result.equity_curve.last().map(|p| p.equity).unwrap_or(0.0);
    assert!((last_equity - 10_100.0).abs() < 1e-6);
}

#[test]
fn unsorted_candles_are_rejected() {
    let mut candles = make_candles(&[100.0, 101.0, 102.0, 103.0]);
    candles.swap(1, 2);
    use crate::refs::*;
    use crate::strategy::StrategyBuilder;
    let strategy = StrategyBuilder::new("s")
        .entry(price().above(0.0))
        .exit(price().below(0.0))
        .build();
    let err = BacktestEngine::new(BacktestConfig::default())
        .run("TEST", &candles, strategy)
        .unwrap_err();
    assert!(
        format!("{err}").contains("candles"),
        "expected a candle-ordering error, got {err}"
    );
}

/// Enters once via a limit order, then exits on a trailing stop.
///
/// `track` selects which path supplies the peak: `true` uses the engine's
/// running extremes, `false` makes the condition fall back to scanning from
/// the entry bar. Both must agree.
#[derive(Clone)]
struct LimitEntryTrailing {
    track: bool,
    trail: crate::condition::TrailingStop,
    limit: f64,
}

impl Strategy for LimitEntryTrailing {
    fn name(&self) -> &str {
        "limit-entry-trailing"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        use crate::condition::Condition;
        if ctx.position.is_none() {
            if ctx.index == 0 {
                return Ok(Signal::buy_limit(ctx.timestamp(), ctx.close(), self.limit));
            }
            return Ok(Signal::hold());
        }
        if self.trail.evaluate(ctx) {
            return Ok(ctx.signal_exit());
        }
        Ok(Signal::hold())
    }

    fn tracks_position_extremes(&self) -> bool {
        self.track
    }
}

/// The exit bar of a limit entry at 95 queued on a flat bar 0, with
/// `candles` following it and a 10% trailing-stop exit condition, run with the
/// engine's extremes and with the condition's own scan.
fn limit_entry_trailing_exit_bar(candles: &[Candle]) -> Option<i64> {
    let candles: Vec<Candle> = std::iter::once(make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0))
        .chain(candles.iter().cloned())
        .collect();
    let run = |track: bool| {
        BacktestEngine::new(BacktestConfig::default())
            .run(
                "TEST",
                &candles,
                LimitEntryTrailing {
                    track,
                    trail: crate::condition::TrailingStop::new(0.10),
                    limit: 95.0,
                },
            )
            .unwrap()
            .trades
            .first()
            .map(|t| t.exit_timestamp)
    };
    let engine_path = run(true);
    assert_eq!(
        engine_path,
        run(false),
        "engine-tracked extremes and the entry-bar scan chose different exits"
    );
    engine_path
}

#[test]
fn a_limit_entry_skips_a_fill_bar_high_that_may_predate_the_fill_in_the_peak() {
    let exit_bar = limit_entry_trailing_exit_bar(&[
        make_candle_ohlc(1, 99.0, 130.0, 94.0, 120.0),
        make_candle_ohlc(2, 119.0, 121.0, 115.0, 116.0),
        make_candle_ohlc(3, 115.0, 116.0, 110.0, 111.0),
        make_candle_ohlc(4, 110.0, 111.0, 104.0, 105.0),
        make_candle_ohlc(5, 104.0, 105.0, 100.0, 101.0),
        make_candle_ohlc(6, 101.0, 101.0, 101.0, 101.0),
    ]);
    assert_eq!(
        exit_bar,
        Some(5),
        "the peak is 121, so bar 4 closes through 108.9; a peak of 130 exits at bar 3"
    );
}

#[test]
fn a_limit_entrys_fill_bar_close_bounds_the_peak() {
    let exit_bar = limit_entry_trailing_exit_bar(&[
        make_candle_ohlc(1, 99.0, 130.0, 94.0, 120.0),
        make_candle_ohlc(2, 110.0, 110.0, 106.0, 107.0),
        make_candle_ohlc(3, 107.0, 107.0, 107.0, 107.0),
        make_candle_ohlc(4, 107.0, 107.0, 107.0, 107.0),
    ]);
    assert_eq!(
        exit_bar,
        Some(3),
        "the close of 120 follows the fill, so bar 2 closes through 108"
    );
}

#[test]
fn sweeps_reject_unsorted_candles_at_their_own_entry_point() {
    // Validation moved off the per-candidate path, so each sweep entry point
    // has to check the series itself or an unsorted run would slip through.
    use crate::optimizer::{BayesianSearch, GridSearch, ParamRange, ParamValue};
    use crate::refs::*;
    use crate::strategy::StrategyBuilder;
    use std::collections::BTreeMap;

    let mut candles = make_candles(&(0..80).map(|i| 100.0 + i as f64).collect::<Vec<f64>>());
    candles.swap(1, 2);
    let config = BacktestConfig::default();
    let factory = |_: &BTreeMap<String, ParamValue>| {
        StrategyBuilder::new("s")
            .entry(price().above(0.0))
            .exit(price().below(0.0))
            .build()
    };

    let grid_err = GridSearch::new()
        .param("p", ParamRange::int_range(1, 2, 1))
        .run("TEST", &candles, &config, factory)
        .unwrap_err();
    assert!(
        format!("{grid_err}").contains("candles"),
        "grid search should reject unsorted candles, got {grid_err}"
    );

    let bayes_err = BayesianSearch::new()
        .param("p", ParamRange::int_range(1, 2, 1))
        .max_evaluations(4)
        .run("TEST", &candles, &config, factory)
        .unwrap_err();
    assert!(
        format!("{bayes_err}").contains("candles"),
        "bayesian search should reject unsorted candles, got {bayes_err}"
    );
}

#[test]
fn expires_in_bars_one_fills_on_its_only_eligible_bar() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 97.0, 100.0),
        make_candle_ohlc(2, 100.0, 100.0, 100.0, 100.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run(
            "TEST",
            &candles,
            BuyLimitAt {
                bar: 0,
                limit_price: 98.0,
                expires_in_bars: Some(1),
            },
        )
        .unwrap();

    let pos = result.open_position.expect("order should have filled");
    assert!((pos.entry_price - 98.0).abs() < 1e-9);
}

#[test]
fn expires_in_bars_one_cancels_before_its_second_bar() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 99.0, 100.0),
        make_candle_ohlc(2, 100.0, 100.0, 97.0, 100.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run(
            "TEST",
            &candles,
            BuyLimitAt {
                bar: 0,
                limit_price: 98.0,
                expires_in_bars: Some(1),
            },
        )
        .unwrap();

    assert!(result.open_position.is_none());
    assert!(result.trades.is_empty());
}

#[test]
fn expires_in_bars_zero_never_fills() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 97.0, 100.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run(
            "TEST",
            &candles,
            BuyLimitAt {
                bar: 0,
                limit_price: 98.0,
                expires_in_bars: Some(0),
            },
        )
        .unwrap();

    assert!(result.open_position.is_none());
    assert!(result.trades.is_empty());
}

fn run_buy_limit(lows: [f64; 2]) -> crate::BacktestResult {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, lows[0], 100.0),
        make_candle_ohlc(2, 100.0, 100.0, lows[1], 100.0),
    ];
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();
    BacktestEngine::new(config)
        .run(
            "TEST",
            &candles,
            BuyLimitAt {
                bar: 0,
                limit_price: 98.0,
                expires_in_bars: Some(1),
            },
        )
        .unwrap()
}

#[test]
fn a_filled_limit_entry_logs_one_executed_signal() {
    let result = run_buy_limit([97.0, 100.0]);

    assert_eq!(result.signals.len(), 1, "{:?}", result.signals);
    let record = &result.signals[0];
    assert!(record.executed);
    assert_eq!(record.timestamp, 0);
    assert!((record.price - 100.0).abs() < 1e-9);
    assert_eq!(result.metrics.total_signals, 1);
    assert_eq!(result.metrics.executed_signals, 1);
}

#[test]
fn an_expired_limit_entry_logs_one_unexecuted_signal() {
    let result = run_buy_limit([99.0, 97.0]);

    assert_eq!(result.signals.len(), 1, "{:?}", result.signals);
    assert!(!result.signals[0].executed);
    assert_eq!(result.metrics.total_signals, 1);
    assert_eq!(result.metrics.executed_signals, 0);
}

#[test]
fn a_limit_fill_on_the_final_bar_counts_toward_max_leverage_used() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(2, 100.0, 100.0, 97.0, 100.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run(
            "TEST",
            &candles,
            BuyLimitAt {
                bar: 0,
                limit_price: 98.0,
                expires_in_bars: None,
            },
        )
        .unwrap();

    assert!(result.open_position.is_some());
    assert!(
        result.max_leverage_used > 0.99,
        "the final bar's limit fill must register exposure, got {}",
        result.max_leverage_used
    );
}

#[test]
fn a_limit_entrys_trailing_stop_skips_a_fill_bar_high_that_may_predate_the_fill() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 99.0, 130.0, 94.0, 120.0),
        make_candle_ohlc(2, 119.0, 121.0, 115.0, 116.0),
        make_candle_ohlc(3, 115.0, 116.0, 110.0, 111.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .trailing_stop_rate(0.10)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run(
            "TEST",
            &candles,
            BuyLimitAt {
                bar: 0,
                limit_price: 95.0,
                expires_in_bars: None,
            },
        )
        .unwrap();

    assert!(
        result.trades.is_empty(),
        "the peak is 121, so the trail sits at 108.9"
    );
    assert!(result.open_position.is_some());
}

#[test]
fn intrabar_stop_exit_resyncs_the_bars_equity_point_to_realized_cash() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(2, 96.0, 96.0, 90.0, 85.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .stop_loss_rate(0.05)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine.run("TEST", &candles, EnterLongBar0).unwrap();

    assert_eq!(result.trades.len(), 1);
    assert!((result.trades[0].exit_price - 95.0).abs() < 1e-9);

    let exit_point = result
        .equity_curve
        .iter()
        .find(|p| p.timestamp == 2)
        .expect("equity point for the exit bar");
    assert!(
        (exit_point.equity - 9_500.0).abs() < 1e-6,
        "expected the exit bar's equity to reflect the realized stop fill, got {}",
        exit_point.equity
    );
    assert!(
        (exit_point.drawdown - 0.05).abs() < 1e-6,
        "expected drawdown capped at the stop's 5%, got {}",
        exit_point.drawdown
    );
}

#[test]
fn intrabar_take_profit_exit_does_not_leave_a_phantom_peak() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(2, 105.0, 121.0, 104.0, 120.0),
        make_candle_ohlc(3, 110.0, 110.0, 110.0, 110.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .take_profit_rate(0.10)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine.run("TEST", &candles, EnterLongBar0).unwrap();

    assert_eq!(result.trades.len(), 1);
    assert!((result.trades[0].exit_price - 110.0).abs() < 1e-9);

    let exit_point = result
        .equity_curve
        .iter()
        .find(|p| p.timestamp == 2)
        .expect("equity point for the exit bar");
    assert!((exit_point.equity - 11_000.0).abs() < 1e-6);
    assert!(
        exit_point.drawdown.abs() < 1e-9,
        "the pre-exit close-marked snapshot must not become the peak, got drawdown {}",
        exit_point.drawdown
    );
    assert!(
        result.metrics.max_drawdown.abs() < 1e-9,
        "expected no drawdown against the realized peak, got {}",
        result.metrics.max_drawdown
    );
}

#[test]
fn ex_date_bar_curve_point_includes_the_same_bar_dividend() {
    use finance_query_types::Dividend;

    let candles = make_candles(&[100.0; 6]);
    let dividends = vec![Dividend::__new(candles[2].timestamp, 5.0, None)];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run_with_dividends("TEST", &candles, EnterLongHold, &dividends)
        .unwrap();

    let ex_date_point = result
        .equity_curve
        .iter()
        .find(|p| p.timestamp == candles[2].timestamp)
        .expect("equity point on the ex-date bar");
    assert!(
        (ex_date_point.equity - 10_500.0).abs() < 1e-6,
        "expected the ex-date bar's curve point to include the dividend, got {}",
        ex_date_point.equity
    );
}

#[test]
fn open_position_metrics_include_dividends_and_span() {
    use finance_query_types::Dividend;

    let candles = make_candles(&[100.0; 6]);
    let dividends = vec![Dividend::__new(candles[2].timestamp, 5.0, None)];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine
        .run_with_dividends("TEST", &candles, EnterLongHold, &dividends)
        .unwrap();

    assert!(result.trades.is_empty());
    assert!((result.metrics.total_dividend_income - 500.0).abs() < 1e-6);
    // Entered at bar 1's open, held through bar 5 of a 0..5 curve.
    assert!(
        (result.metrics.time_in_market - 0.8).abs() < 1e-9,
        "expected 0.8, got {}",
        result.metrics.time_in_market
    );
}

#[test]
fn a_buy_limit_follow_signal_queues_instead_of_market_filling() {
    #[derive(Clone)]
    struct ExitThenBuyLimit;
    impl Strategy for ExitThenBuyLimit {
        fn name(&self) -> &str {
            "ExitThenBuyLimit"
        }
        fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
            vec![]
        }
        fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
            Ok(match ctx.index {
                0 => Signal::long(ctx.timestamp(), ctx.close()),
                1 if ctx.has_position() => Signal::exit(ctx.timestamp(), ctx.close()),
                1 => Signal::buy_limit(ctx.timestamp(), ctx.close(), 90.0),
                _ => Signal::hold(),
            })
        }
    }

    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(2, 100.0, 100.0, 95.0, 97.0),
        make_candle_ohlc(3, 100.0, 100.0, 88.0, 90.0),
    ];

    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();

    let engine = BacktestEngine::new(config);
    let result = engine.run("TEST", &candles, ExitThenBuyLimit).unwrap();

    let pos = result
        .open_position
        .expect("the follow limit order should have filled once price reached it");
    assert!(
        (pos.entry_price - 90.0).abs() < 1e-9,
        "follow signal should honor its limit price, not market-fill at the next open, got {}",
        pos.entry_price
    );
    assert_eq!(result.signals.len(), 3, "{:?}", result.signals);
    assert!(result.signals.iter().all(|s| s.executed));
}

#[test]
fn full_allocation_entry_is_not_rejected_by_rounding() {
    for tax_rate in [0.0, 0.001] {
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .transaction_tax_rate(tax_rate)
            .build()
            .unwrap();
        let engine = BacktestEngine::new(config);
        for k in 0..5_000 {
            let price = 20.0 + k as f64 * 0.0137;
            let candles = make_candles(&[100.0, price, price, price]);
            let result = engine.run("TEST", &candles, EnterLongHold).unwrap();
            assert!(
                result.signals.iter().any(|s| s.executed),
                "price {price} tax {tax_rate}"
            );
        }
    }
}

struct FailingStrategy {
    fail_setup: bool,
}

impl Strategy for FailingStrategy {
    fn name(&self) -> &str {
        "failing"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn setup(&mut self, _: crate::strategy::IndicatorSeries<'_>) -> crate::error::Result<()> {
        if self.fail_setup {
            return Err(BacktestError::strategy("setup failed"));
        }
        Ok(())
    }

    fn on_candle(&self, _: &StrategyContext) -> crate::error::Result<Signal> {
        Err(BacktestError::strategy("on_candle failed"))
    }
}

#[test]
fn a_strategy_error_stops_the_run() {
    let candles = make_candles(&[100.0, 101.0, 102.0]);
    let engine = BacktestEngine::new(BacktestConfig::default());
    for fail_setup in [true, false] {
        let result = engine.run("TEST", &candles, FailingStrategy { fail_setup });
        assert!(matches!(result, Err(BacktestError::Strategy(_))));
    }
}

struct LongThenExit {
    exit_signal_bar: usize,
}

impl Strategy for LongThenExit {
    fn name(&self) -> &str {
        "long-then-exit"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(match (ctx.index, ctx.has_position()) {
            (0, false) => ctx.signal_long(),
            (i, true) if i == self.exit_signal_bar => ctx.signal_exit(),
            _ => Signal::hold(),
        })
    }
}

fn dividend_income(ex_bar: usize, exit_signal_bar: usize) -> f64 {
    use finance_query_types::Dividend;

    let candles = make_candles(&[100.0; 5]);
    let dividends = vec![Dividend::__new(candles[ex_bar].timestamp, 1.0, None)];
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();
    let result = BacktestEngine::new(config)
        .run_with_dividends(
            "TEST",
            &candles,
            LongThenExit { exit_signal_bar },
            &dividends,
        )
        .unwrap();
    result.trades.iter().map(|t| t.dividend_income).sum()
}

#[test]
fn a_position_opened_at_the_ex_date_open_gets_no_dividend() {
    assert_eq!(dividend_income(1, 3), 0.0);
}

#[test]
fn a_position_closed_at_the_ex_date_open_keeps_the_dividend() {
    const QUANTITY: f64 = 10_000.0 / 100.0;
    const PER_SHARE: f64 = 1.0;
    assert_eq!(dividend_income(3, 2), QUANTITY * PER_SHARE);
}

struct EmitOnce(Signal);

impl Strategy for EmitOnce {
    fn name(&self) -> &str {
        "emit-once"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == 0 {
            self.0.clone()
        } else {
            Signal::hold()
        })
    }
}

fn order_side_error(signal: Signal) -> Option<String> {
    let config = BacktestConfig::builder().allow_short(true).build().unwrap();
    match BacktestEngine::new(config).run("TEST", &make_candles(&[100.0; 4]), EmitOnce(signal)) {
        Err(BacktestError::InvalidParameter { param, .. }) => Some(param),
        Err(other) => panic!("unexpected error {other}"),
        Ok(_) => None,
    }
}

#[test]
fn an_entry_whose_order_type_trades_the_other_side_stops_the_run() {
    let mut long_selling = Signal::long(0, 100.0);
    long_selling.order_type = OrderType::sell_stop(95.0);
    assert_eq!(
        order_side_error(long_selling).as_deref(),
        Some("order_type")
    );

    let mut short_json = serde_json::to_value(Signal::short(0, 100.0)).unwrap();
    short_json["orderType"] = serde_json::json!({"type": "buy_limit", "limitPrice": 95.0});
    let short_buying: Signal = serde_json::from_value(short_json).unwrap();
    assert_eq!(short_buying.order_type, OrderType::buy_limit(95.0));
    assert_eq!(
        order_side_error(short_buying).as_deref(),
        Some("order_type")
    );

    assert_eq!(order_side_error(Signal::buy_limit(0, 100.0, 95.0)), None);
    assert_eq!(order_side_error(Signal::sell_stop(0, 100.0, 95.0)), None);
    let mut exit_with_limit = Signal::exit(0, 100.0);
    exit_with_limit.order_type = OrderType::buy_limit(95.0);
    assert_eq!(order_side_error(exit_with_limit), None);
}

#[test]
fn a_run_stops_when_equity_reaches_zero() {
    let candles = make_candles(&[100.0, 100.0, 250.0, 50.0, 50.0]);
    let config = BacktestConfig {
        allow_short: true,
        ..BacktestConfig::zero_cost()
    };

    let result = BacktestEngine::new(config)
        .run("TEST", &candles, EnterShortHold)
        .unwrap();

    // Short 100 shares at 100 from 10,000: the close of 250 leaves -5,000.
    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].exit_price, 250.0);
    assert_eq!(result.final_equity, 0.0);
    assert_eq!(result.metrics.max_drawdown, 1.0);
    assert_eq!(result.metrics.total_return, -1.0);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.contains("Equity reached zero"))
    );
}

#[test]
fn a_bar_without_a_valid_close_does_not_ruin_the_run() {
    let candles = make_candles(&[100.0, 100.0, 0.0, 100.0, 110.0]);

    let result = BacktestEngine::new(BacktestConfig::zero_cost())
        .run("TEST", &candles, EnterLongHold)
        .unwrap();

    // 100 shares bought at 100 with all 10,000, marked at the last close.
    assert_eq!(result.final_equity, 11_000.0);
    assert_eq!(result.equity_curve.len(), 5);
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| d.contains("Equity reached zero"))
    );
}

#[test]
fn a_ruined_run_keeps_one_equity_point_per_bar() {
    let prices: Vec<f64> = (0..1000)
        .map(|i| match i {
            0..100 => 100.0,
            100 => 250.0,
            _ => 50.0,
        })
        .collect();
    let candles = make_candles(&prices);
    let config = BacktestConfig {
        allow_short: true,
        ..BacktestConfig::zero_cost()
    };

    let result = BacktestEngine::new(config)
        .run("TEST", &candles, EnterShortHold)
        .unwrap();

    // Ruined at bar 100: bars 100..1000 sit at zero, a full drawdown.
    assert_eq!(result.equity_curve.len(), 1000);
    assert_eq!(result.equity_curve[999].timestamp, 999);
    assert!(
        result.equity_curve[100..]
            .iter()
            .all(|p| p.equity == 0.0 && p.drawdown == 1.0)
    );
    assert_eq!(result.metrics.max_drawdown_bars, 900);
    let ulcer = (900.0 * 100.0_f64.powi(2) / 1000.0).sqrt();
    assert!((result.metrics.ulcer_index_percent - ulcer).abs() < 1e-9);
}

#[test]
fn a_gapped_stop_fills_before_the_ruin_check() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(2, 100.0, 260.0, 100.0, 250.0),
        make_candle_ohlc(3, 250.0, 250.0, 250.0, 250.0),
    ];
    let config = BacktestConfig {
        allow_short: true,
        stop_loss_rate: Some(0.10),
        ..BacktestConfig::zero_cost()
    };

    let result = BacktestEngine::new(config)
        .run("TEST", &candles, EnterShortHold)
        .unwrap();

    // Short 100 shares at 100; the stop at 110 fills before the 250 close.
    assert!((result.trades[0].exit_price - 110.0).abs() < 1e-9);
    assert_eq!(result.trades[0].exit_timestamp, 2);
    assert!((result.final_equity - 9_000.0).abs() < 1e-9);
    assert!(
        result
            .diagnostics
            .iter()
            .all(|d| !d.contains("Equity reached zero"))
    );
}

struct ExitThenReenter;

impl Strategy for ExitThenReenter {
    fn name(&self) -> &str {
        "exit-then-reenter"
    }

    fn required_indicators(&self) -> Vec<finance_query_types::indicators::Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(match (ctx.index, ctx.has_position()) {
            (0 | 6, false) => ctx.signal_long(),
            (2, true) => ctx.signal_exit(),
            _ => Signal::hold(),
        })
    }
}

#[test]
fn max_idle_counts_the_gap_before_a_position_left_open() {
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .close_at_end(false)
        .build()
        .unwrap();
    let result = BacktestEngine::new(config)
        .run("TEST", &make_candles(&[100.0; 10]), ExitThenReenter)
        .unwrap();

    assert_eq!(result.trades.len(), 1);
    assert!(result.open_position.is_some());
    // Closed at bar 3's open, re-entered at bar 7's open.
    assert_eq!(result.metrics.max_idle_secs, 4);
}

/// The first trade's exit bar and price after `entry` is emitted on a flat
/// bar 0 and `fill_bar` follows, then a flat bar at `fill_bar`'s close.
fn entry_bar_exit(
    entry: Signal,
    fill_bar: Candle,
    stop_loss: Option<f64>,
    take_profit: Option<f64>,
) -> Option<(i64, f64)> {
    let close = fill_bar.close;
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        fill_bar,
        make_candle_ohlc(2, close, close, close, close),
    ];
    let mut config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .allow_short(true)
        .close_at_end(false)
        .build()
        .unwrap();
    config.stop_loss_rate = stop_loss;
    config.take_profit_rate = take_profit;
    let result = BacktestEngine::new(config)
        .run("TEST", &candles, EmitOnce(entry))
        .unwrap();
    result
        .trades
        .first()
        .map(|t| (t.exit_timestamp, t.exit_price))
}

#[test]
fn a_limit_entry_filled_at_a_gapped_open_is_stopped_on_its_fill_bar() {
    let bar = make_candle_ohlc(1, 98.0, 99.0, 90.0, 95.0);
    let limit = entry_bar_exit(
        Signal::buy_limit(0, 100.0, 100.0),
        bar.clone(),
        Some(0.05),
        None,
    );
    let market = entry_bar_exit(Signal::long(0, 100.0), bar, Some(0.05), None);

    let (exit_bar, exit_price) = limit.expect("the stop at 93.1 trades after the fill at 98");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 98.0 * 0.95).abs() < 1e-9, "got {exit_price}");
    assert_eq!(limit, market);
}

#[test]
fn a_stop_entry_filled_at_a_gapped_open_tests_its_target_like_a_market_entry() {
    let bar = make_candle_ohlc(1, 103.0, 110.0, 101.0, 105.0);
    let stop_entry = entry_bar_exit(
        Signal::buy_stop(0, 100.0, 100.0),
        bar.clone(),
        None,
        Some(0.05),
    );
    let market = entry_bar_exit(Signal::long(0, 100.0), bar, None, Some(0.05));

    let (exit_bar, exit_price) = stop_entry.expect("the target at 108.15 trades after the fill");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 103.0 * 1.05).abs() < 1e-9, "got {exit_price}");
    assert_eq!(stop_entry, market);
}

#[test]
fn a_buy_limit_filled_inside_the_bar_is_stopped_when_the_stop_lies_below_the_limit() {
    let bar = make_candle_ohlc(1, 105.0, 106.0, 90.0, 95.0);
    let (exit_bar, exit_price) =
        entry_bar_exit(Signal::buy_limit(0, 100.0, 100.0), bar, Some(0.05), None)
            .expect("the low at 90 comes after the fill at 100, so the stop at 95 trades");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 95.0).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn a_sell_limit_filled_inside_the_bar_is_stopped_when_the_stop_lies_above_the_limit() {
    let bar = make_candle_ohlc(1, 95.0, 110.0, 94.0, 105.0);
    let (exit_bar, exit_price) =
        entry_bar_exit(Signal::sell_limit(0, 100.0, 100.0), bar, Some(0.05), None)
            .expect("the high at 110 comes after the fill at 100, so the stop at 105 trades");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 105.0).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn a_limit_filled_inside_the_bar_takes_a_target_its_close_reaches() {
    let bar = make_candle_ohlc(1, 105.0, 112.0, 99.0, 108.0);
    let (exit_bar, exit_price) = entry_bar_exit(
        Signal::buy_limit(0, 100.0, 100.0),
        bar,
        Some(0.05),
        Some(0.05),
    )
    .expect("the close of 108 follows the fill at 100, so the target at 105 traded");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 105.0).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn a_limit_filled_inside_the_bar_waits_on_a_target_only_its_high_reaches() {
    let bar = make_candle_ohlc(1, 105.0, 112.0, 99.0, 104.0);
    let exit = entry_bar_exit(
        Signal::buy_limit(0, 100.0, 100.0),
        bar,
        Some(0.05),
        Some(0.05),
    );
    assert_eq!(exit, None, "the high of 112 may predate the fill at 100");
}

#[test]
fn a_limit_filled_inside_the_bar_reaching_its_stop_and_closing_past_its_target_fills_the_stop() {
    let bar = make_candle_ohlc(1, 105.0, 112.0, 90.0, 108.0);
    let (exit_bar, exit_price) = entry_bar_exit(
        Signal::buy_limit(0, 100.0, 100.0),
        bar,
        Some(0.05),
        Some(0.05),
    )
    .expect("the stop at 95 and the target at 105 both trade after the fill");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 95.0).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn a_sell_limit_filled_inside_the_bar_takes_a_target_its_close_reaches() {
    let bar = make_candle_ohlc(1, 95.0, 101.0, 88.0, 94.0);
    let (exit_bar, exit_price) = entry_bar_exit(
        Signal::sell_limit(0, 100.0, 100.0),
        bar,
        Some(0.05),
        Some(0.05),
    )
    .expect("the close of 94 follows the fill at 100, so the target at 95 traded");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 95.0).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn a_limit_entrys_trailing_stop_counts_its_fill_bar_close_from_the_next_bar() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 105.0, 112.0, 95.0, 108.0),
        make_candle_ohlc(2, 100.0, 100.0, 97.0, 98.0),
    ];
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .trailing_stop_rate(0.10)
        .close_at_end(false)
        .build()
        .unwrap();
    let result = BacktestEngine::new(config)
        .run(
            "TEST",
            &candles,
            EmitOnce(Signal::buy_limit(0, 100.0, 100.0)),
        )
        .unwrap();

    let trade = result
        .trades
        .first()
        .expect("the trail from 108 sits at 97.2");
    assert_eq!(
        trade.exit_timestamp, 2,
        "on bar 1 the trail sits at 90 from the entry, above the low of 95"
    );
    assert!(
        (trade.exit_price - 97.2).abs() < 1e-9,
        "got {}",
        trade.exit_price
    );
}

#[test]
fn a_sell_limit_trailing_stop_counts_its_fill_bar_close_from_the_next_bar() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 95.0, 105.0, 88.0, 90.0),
        make_candle_ohlc(2, 97.0, 99.5, 97.0, 98.0),
    ];
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .allow_short(true)
        .trailing_stop_rate(0.10)
        .close_at_end(false)
        .build()
        .unwrap();
    let result = BacktestEngine::new(config)
        .run(
            "TEST",
            &candles,
            EmitOnce(Signal::sell_limit(0, 100.0, 100.0)),
        )
        .unwrap();

    let trade = result.trades.first().expect("the trail from 90 sits at 99");
    assert_eq!(
        trade.exit_timestamp, 2,
        "on bar 1 the trail sits at 110 from the entry, above the high of 105"
    );
    assert!(
        (trade.exit_price - 99.0).abs() < 1e-9,
        "got {}",
        trade.exit_price
    );
}

#[test]
fn a_stop_entry_filled_inside_the_bar_is_stopped_when_the_bar_reaches_its_stop() {
    let bar = make_candle_ohlc(1, 100.0, 110.0, 90.0, 100.0);
    let (exit_bar, exit_price) =
        entry_bar_exit(Signal::buy_stop(0, 100.0, 105.0), bar, Some(0.05), None).expect(
            "the bar cannot order the low at 90 and the fill at 105, so the stop is assumed hit",
        );
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 105.0 * 0.95).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn a_stop_entry_filled_inside_the_bar_takes_a_target_the_bar_reaches_without_its_stop() {
    let bar = make_candle_ohlc(1, 100.0, 115.0, 100.0, 110.0);
    let (exit_bar, exit_price) = entry_bar_exit(
        Signal::buy_stop(0, 100.0, 105.0),
        bar,
        Some(0.05),
        Some(0.05),
    )
    .expect("the high at 115 comes after the fill at 105");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 105.0 * 1.05).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn a_stop_entry_filled_inside_the_bar_reaching_both_levels_fills_the_stop() {
    let bar = make_candle_ohlc(1, 100.0, 115.0, 90.0, 110.0);
    let (exit_bar, exit_price) = entry_bar_exit(
        Signal::buy_stop(0, 100.0, 105.0),
        bar,
        Some(0.05),
        Some(0.05),
    )
    .expect("the adverse order is assumed");
    assert_eq!(exit_bar, 1);
    assert!((exit_price - 105.0 * 0.95).abs() < 1e-9, "got {exit_price}");
}

#[test]
fn the_entry_bar_trailing_stop_trails_from_the_fill_price_only() {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 95.0, 120.0, 96.0, 110.0),
        make_candle_ohlc(2, 110.0, 111.0, 107.0, 108.0),
    ];
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .trailing_stop_rate(0.10)
        .close_at_end(false)
        .build()
        .unwrap();
    let result = BacktestEngine::new(config)
        .run("TEST", &candles, BuyStopAt(0, 100.0))
        .unwrap();

    assert_eq!(
        result.trades.len(),
        1,
        "a trail from the bar's high of 120 would fire at 108 on bar 1"
    );
    assert_eq!(result.trades[0].exit_timestamp, 2);
    assert!((result.trades[0].exit_price - 108.0).abs() < 1e-9);
}

fn short_limit_filled_into(close: f64) -> BacktestResult {
    let candles = vec![
        make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
        make_candle_ohlc(1, 95.0, close, 94.0, close),
        make_candle_ohlc(2, close, close, close, close),
    ];
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .allow_short(true)
        .close_at_end(false)
        .build()
        .unwrap();
    BacktestEngine::new(config)
        .run(
            "TEST",
            &candles,
            EmitOnce(Signal::sell_limit(0, 100.0, 100.0)),
        )
        .unwrap()
}

#[test]
fn a_short_limit_is_margin_called_on_its_fill_bar() {
    let result = short_limit_filled_into(170.0);

    let trade = result
        .trades
        .first()
        .expect("equity 3000 is below 25% of 17000");
    assert_eq!(trade.exit_timestamp, 1);
    assert!((trade.exit_price - 170.0).abs() < 1e-9);
    assert!(
        trade
            .exit_signal
            .reason
            .as_deref()
            .is_some_and(|r| r.contains("Margin call"))
    );
}

#[test]
fn a_short_limit_liquidated_below_zero_on_its_fill_bar_ruins_the_run_there() {
    let result = short_limit_filled_into(250.0);

    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.starts_with("Equity reached zero at 1:")),
        "{:?}",
        result.diagnostics
    );
    assert_eq!(result.equity_curve[1].equity, 0.0);
}

fn entry_financing_cost(entry: Signal) -> f64 {
    let candles = make_candles(&[100.0; 4]);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .allow_short(true)
        .max_leverage(2.0)
        .short_borrow_rate(0.252)
        .margin_interest_rate(0.252)
        .bars_per_year(252.0)
        .build()
        .unwrap();
    let result = BacktestEngine::new(config)
        .run("TEST", &candles, EmitOnce(entry))
        .unwrap();
    result.trades[0].financing_cost
}

#[test]
fn a_pending_entry_pays_financing_on_its_fill_bar_like_a_market_entry() {
    let market_short = entry_financing_cost(Signal::short(0, 100.0));
    assert!(market_short > 0.0);
    assert_eq!(
        entry_financing_cost(Signal::sell_limit(0, 100.0, 100.0)),
        market_short
    );

    let market_long = entry_financing_cost(Signal::long(0, 100.0));
    assert!(market_long > 0.0);
    assert_eq!(
        entry_financing_cost(Signal::buy_limit(0, 100.0, 100.0)),
        market_long
    );
}
