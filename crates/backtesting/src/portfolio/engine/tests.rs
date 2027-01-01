use super::*;
use crate::portfolio::config::{AllocationMode, PortfolioConfig};
use crate::signal::SignalDirection;
use crate::strategy::{Strategy, StrategyContext};
use crate::{BacktestConfig, SmaCrossover};
use finance_query_types::indicators::Indicator;

#[derive(Clone)]
struct EnterShortHold;

impl Strategy for EnterShortHold {
    fn name(&self) -> &str {
        "Enter Short Hold"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == 0 && !ctx.has_position() {
            Signal::short(ctx.timestamp(), ctx.close())
        } else {
            Signal::hold()
        })
    }
}

#[derive(Clone)]
struct TimedLongStrategy {
    entry_idx: usize,
    exit_idx: usize,
}

impl Strategy for TimedLongStrategy {
    fn name(&self) -> &str {
        "Timed Long"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == self.entry_idx && !ctx.has_position() {
            Signal::long(ctx.timestamp(), ctx.close())
        } else if ctx.index == self.exit_idx && ctx.has_position() {
            Signal::exit(ctx.timestamp(), ctx.close())
        } else {
            Signal::hold()
        })
    }
}

#[test]
fn test_sym_max_leverage_stays_unlevered_when_an_entry_draws_on_grown_cash() {
    let winner = make_candles(&[100.0, 100.0, 200.0, 200.0, 200.0, 200.0, 200.0, 200.0]);
    let flat = make_candles(&[100.0; 8]);
    let data = vec![
        SymbolData::new("WIN", winner),
        SymbolData::new("FLAT", flat),
    ];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    )
    .allocation(AllocationMode::AvailableCapital);

    let result = PortfolioEngine::new(config)
        .run(&data, |sym| {
            if sym == "WIN" {
                TimedLongStrategy {
                    entry_idx: 0,
                    exit_idx: 3,
                }
            } else {
                TimedLongStrategy {
                    entry_idx: 4,
                    exit_idx: 7,
                }
            }
        })
        .unwrap();

    assert!(result.final_equity > result.initial_capital);
    for sym in result.symbols.values() {
        assert!(
            sym.max_leverage_used <= 1.0 + 1e-9,
            "{} reported {:.3}x in an unlevered portfolio",
            sym.symbol,
            sym.max_leverage_used,
        );
    }
}

#[derive(Clone)]
pub(super) struct FirstBarDirectionalEntry {
    pub(super) direction: SignalDirection,
}

impl Strategy for FirstBarDirectionalEntry {
    fn name(&self) -> &str {
        "First Bar Directional Entry"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == 0 && !ctx.has_position() {
            match self.direction {
                SignalDirection::Short => Signal::short(ctx.timestamp(), ctx.close()),
                _ => Signal::long(ctx.timestamp(), ctx.close()),
            }
        } else {
            Signal::hold()
        })
    }
}

#[test]
fn test_short_proceeds_do_not_fund_a_same_bar_long_beyond_equity() {
    let prices = vec![100.0, 100.0, 100.0];
    let data = vec![
        SymbolData::new("A", make_candles(&prices)),
        SymbolData::new("B", make_candles(&prices)),
    ];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .allow_short(true)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |sym| FirstBarDirectionalEntry {
            direction: if sym == "A" {
                SignalDirection::Short
            } else {
                SignalDirection::Long
            },
        })
        .unwrap();

    for sym in result.symbols.values() {
        assert!(
            sym.max_leverage_used <= 1.0 + 1e-9,
            "{} reported {:.3}x in an unlevered portfolio",
            sym.symbol,
            sym.max_leverage_used,
        );
    }
    assert!(
        result.symbols["B"].trades.is_empty(),
        "A's full-size short leaves no buying power for B's long"
    );
}

#[test]
fn test_trailing_stop_does_not_arm_and_fire_on_the_same_bar() {
    let candles = vec![
        Candle::__new(0, 100.0, 100.0, 100.0, 100.0, 1_000.0, Some(100.0), None),
        Candle::__new(
            86_400,
            100.0,
            100.0,
            100.0,
            100.0,
            1_000.0,
            Some(100.0),
            None,
        ),
        Candle::__new(
            172_800,
            100.0,
            110.0,
            99.0,
            109.0,
            1_000.0,
            Some(109.0),
            None,
        ),
    ];
    let data = vec![SymbolData::new("A", candles)];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .trailing_stop_rate(0.05)
            .close_at_end(false)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    assert!(
        result.symbols["A"].trades.is_empty(),
        "trailing stop should not fire on the bar that set its own high"
    );
}

#[test]
fn test_trail_tighter_than_the_stop_loss_fills_first() {
    let bar = |day: i64, open: f64, high: f64, low: f64, close: f64| {
        Candle::__new(
            day * 86_400,
            open,
            high,
            low,
            close,
            1_000.0,
            Some(close),
            None,
        )
    };
    let data = vec![SymbolData::new(
        "A",
        vec![
            bar(0, 100.0, 100.0, 100.0, 100.0),
            bar(1, 100.0, 100.0, 100.0, 100.0),
            bar(2, 100.0, 120.0, 100.0, 118.0),
            bar(3, 116.0, 117.0, 90.0, 92.0),
        ],
    )];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .stop_loss_rate(0.05)
            .trailing_stop_rate(0.05)
            .close_at_end(false)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    assert_eq!(
        result.symbols["A"].trades[0].exit_price,
        120.0 * (1.0 - 0.05)
    );
}

pub(super) fn make_candles(prices: &[f64]) -> Vec<Candle> {
    prices
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            Candle::__new(
                i as i64 * 86400,
                p,
                p * 1.005,
                p * 0.995,
                p,
                1_000.0,
                Some(p),
                None,
            )
        })
        .collect()
}

fn make_candles_with_timestamps(prices: &[f64], timestamps: &[i64]) -> Vec<Candle> {
    prices
        .iter()
        .zip(timestamps.iter())
        .map(|(&p, &ts)| Candle::__new(ts, p, p * 1.005, p * 0.995, p, 1_000.0, Some(p), None))
        .collect()
}

#[derive(Clone)]
pub(super) struct FirstBarLongElseHold {
    pub(super) enabled: bool,
}

impl Strategy for FirstBarLongElseHold {
    fn name(&self) -> &str {
        "First Bar Long"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if self.enabled && ctx.index == 0 && !ctx.has_position() {
            Signal::long(ctx.timestamp(), ctx.close())
        } else {
            Signal::hold()
        })
    }
}

fn trending_prices(n: usize, start: f64, rate: f64) -> Vec<f64> {
    (0..n).map(|i| start + i as f64 * rate).collect()
}

#[test]
fn test_two_symbol_basic() {
    let prices_a = trending_prices(100, 100.0, 0.5);
    let prices_b = trending_prices(100, 50.0, 0.25);

    let symbol_data = vec![
        SymbolData::new("AAPL", make_candles(&prices_a)),
        SymbolData::new("MSFT", make_candles(&prices_b)),
    ];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(20_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    )
    .max_total_positions(2);

    let engine = PortfolioEngine::new(config);
    let result = engine
        .run(&symbol_data, |_| SmaCrossover::new(5, 20))
        .unwrap();

    assert!(result.symbols.contains_key("AAPL"));
    assert!(result.symbols.contains_key("MSFT"));
    assert!(result.final_equity > 0.0);
    assert!(!result.portfolio_equity_curve.is_empty());
}

#[test]
fn symbols_keep_input_order() {
    let prices = trending_prices(100, 100.0, 0.5);
    let symbol_data = vec![
        SymbolData::new("MSFT", make_candles(&prices)),
        SymbolData::new("AAPL", make_candles(&prices)),
    ];
    let engine = PortfolioEngine::new(PortfolioConfig::new(BacktestConfig::default()));
    let result = engine
        .run(&symbol_data, |_| SmaCrossover::new(5, 20))
        .unwrap();

    assert!(result.symbols.keys().eq(["MSFT", "AAPL"]));
}

#[test]
fn test_max_total_positions_respected() {
    // Two strongly trending symbols; with max_total_positions=1 only one should trade
    let prices = trending_prices(100, 100.0, 1.0);
    let symbol_data = vec![
        SymbolData::new("A", make_candles(&prices)),
        SymbolData::new("B", make_candles(&prices)),
    ];

    let config = PortfolioConfig::new(BacktestConfig::default()).max_total_positions(1);

    let engine = PortfolioEngine::new(config);
    let result = engine
        .run(&symbol_data, |_| SmaCrossover::new(5, 20))
        .unwrap();

    // At any time only one symbol should be open: total concurrent positions ≤ 1
    for snapshot in &result.allocation_history {
        assert!(
            snapshot.positions.len() <= 1,
            "more than 1 position open at timestamp {}",
            snapshot.timestamp
        );
    }
}

#[test]
fn test_equal_weight_allocation() {
    let prices = trending_prices(100, 100.0, 0.5);
    let symbol_data = vec![
        SymbolData::new("X", make_candles(&prices)),
        SymbolData::new("Y", make_candles(&prices)),
    ];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    )
    .allocation(AllocationMode::EqualWeight)
    .max_total_positions(2);

    let engine = PortfolioEngine::new(config);
    let result = engine
        .run(&symbol_data, |_| SmaCrossover::new(5, 20))
        .unwrap();

    // Portfolio should have run without error
    assert!(result.final_equity > 0.0);
}

#[test]
fn test_dividend_credited() {
    let prices = trending_prices(50, 100.0, 0.2);
    let dividends = vec![
        Dividend::__new(20 * 86400, 1.0, None),
        Dividend::__new(40 * 86400, 1.0, None),
    ];
    let symbol_data = vec![SymbolData::new("DIV", make_candles(&prices)).with_dividends(dividends)];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    );

    let engine = PortfolioEngine::new(config);
    let result = engine
        .run(&symbol_data, |_| SmaCrossover::new(5, 20))
        .unwrap();

    // Total dividend income across all trades should be non-negative
    let total_div: f64 = result.symbols["DIV"]
        .trades
        .iter()
        .map(|t| t.dividend_income)
        .sum();
    assert!(total_div >= 0.0);
}

#[test]
fn test_empty_symbol_data_fails() {
    let config = PortfolioConfig::default();
    let engine = PortfolioEngine::new(config);
    assert!(
        engine
            .run::<SmaCrossover, _>(&[], |_| SmaCrossover::new(5, 20))
            .is_err()
    );
}

#[test]
fn test_short_dividend_is_liability() {
    let prices = vec![100.0, 100.0, 100.0];
    let candles = make_candles(&prices);
    let dividends = vec![Dividend::__new(candles[2].timestamp, 1.0, None)];
    let symbol_data = vec![SymbolData::new("DIVS", candles).with_dividends(dividends)];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .allow_short(true)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    );

    let engine = PortfolioEngine::new(config);
    let result = engine.run(&symbol_data, |_| EnterShortHold).unwrap();

    let trades = &result.symbols["DIVS"].trades;
    assert_eq!(trades.len(), 1);
    assert!(trades[0].dividend_income < 0.0);
    assert!(result.final_equity < 10_000.0);
}

#[test]
fn test_portfolio_time_in_market_uses_union_exposure() {
    let prices = vec![100.0, 101.0, 102.0, 103.0, 104.0];

    let symbol_data = vec![
        SymbolData::new("A", make_candles(&prices)),
        SymbolData::new("B", make_candles(&prices)),
    ];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .position_size_fraction(0.5)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    )
    .max_total_positions(2);

    let engine = PortfolioEngine::new(config);
    let result = engine
        .run(&symbol_data, |sym| {
            if sym == "A" {
                TimedLongStrategy {
                    entry_idx: 0,
                    exit_idx: 2,
                }
            } else {
                TimedLongStrategy {
                    entry_idx: 1,
                    exit_idx: 3,
                }
            }
        })
        .unwrap();

    // Union exposure spans [t0, t3] over total [t0, t4] => 3/4 = 0.75.
    // A per-trade sum approach would overstate this to 1.0 (clipped).
    let actual = result.portfolio_metrics.time_in_market;
    assert!(
        (actual - 0.75).abs() < 1e-9,
        "expected 0.75 union exposure, got {actual}"
    );
}

#[test]
fn an_entry_on_a_sparse_symbol_fills_only_when_its_next_bar_comes() {
    let symbol_data = vec![
        SymbolData::new("A", make_candles_with_timestamps(&[100.0, 110.0], &[0, 2])),
        SymbolData::new(
            "B",
            make_candles_with_timestamps(&[50.0, 50.0, 50.0], &[0, 1, 2]),
        ),
    ];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .position_size_fraction(1.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    )
    .max_total_positions(2);

    let engine = PortfolioEngine::new(config);
    let result = engine
        .run(&symbol_data, |sym| FirstBarLongElseHold {
            enabled: sym == "A",
        })
        .unwrap();

    // A signals at t=0 and its next bar is t=2, so at t=1 (B's bar) the
    // order has not filled: no position, and no cash spent at t=2's open.
    let snapshot = |ts| {
        result
            .allocation_history
            .iter()
            .find(|s| s.timestamp == ts)
            .unwrap_or_else(|| panic!("snapshot at timestamp {ts}"))
    };
    assert!(!snapshot(1).positions.contains_key("A"));
    assert_eq!(snapshot(1).cash, 10_000.0);
    assert!(snapshot(2).positions.contains_key("A"));
    let trade_entry = result.symbols["A"]
        .open_position
        .as_ref()
        .map(|p| p.entry_timestamp);
    assert_eq!(trade_entry, Some(2));
}

fn sine_candles(phase: f64) -> Vec<Candle> {
    let prices: Vec<f64> = (0..120)
        .map(|i| 100.0 + (i as f64 / 5.0 + phase).sin() * 10.0)
        .collect();
    make_candles(&prices)
}

fn above_sma_strategy() -> impl Strategy {
    use crate::refs::*;
    crate::StrategyBuilder::new("Above SMA")
        .entry(price().above(sma(3)))
        .exit(price().below(sma(3)))
        .build()
}

fn first_executed_entry(result: &crate::BacktestResult) -> Option<i64> {
    result
        .signals
        .iter()
        .find(|s| s.executed && s.direction == SignalDirection::Long)
        .map(|s| s.timestamp)
}

#[test]
fn full_allocation_entry_fills_on_the_same_bar_as_the_single_symbol_engine() {
    let config = BacktestConfig::builder().build().unwrap();
    for phase in [0.0, 0.3, 0.7, 1.1, 1.9, 2.4, 3.1, 4.4, 5.3] {
        let candles = sine_candles(phase);
        let single = BacktestEngine::new(config.clone())
            .run("X", &candles, above_sma_strategy())
            .unwrap();
        let portfolio = PortfolioEngine::new(PortfolioConfig::new(config.clone()))
            .run(&[SymbolData::new("X", candles)], |_| above_sma_strategy())
            .unwrap();

        assert_eq!(
            first_executed_entry(&portfolio.symbols["X"]),
            first_executed_entry(&single),
            "phase {phase}"
        );
    }
}

#[test]
fn entry_costing_more_than_buying_power_is_rejected() {
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(100.0)
            .commission(150.0)
            .build()
            .unwrap(),
    );
    let result = PortfolioEngine::new(config)
        .run(&[SymbolData::new("X", make_candles(&[100.0; 6]))], |_| {
            FirstBarLongElseHold { enabled: true }
        })
        .unwrap();

    assert!(result.symbols["X"].signals.iter().all(|s| !s.executed));
    assert!(result.symbols["X"].trades.is_empty());
}

#[test]
fn equity_point_for_a_signal_bar_excludes_the_next_open_fill() {
    const CAPITAL: f64 = 10_000.0;
    const FILL_OPEN: f64 = 110.0;
    const CLOSES: [f64; 3] = [100.0, 120.0, 120.0];
    let candles: Vec<Candle> = [
        (100.0, CLOSES[0]),
        (FILL_OPEN, CLOSES[1]),
        (120.0, CLOSES[2]),
    ]
    .iter()
    .enumerate()
    .map(|(i, &(open, close))| {
        Candle::__new(
            i as i64 * 86400,
            open,
            125.0,
            95.0,
            close,
            1_000.0,
            None,
            None,
        )
    })
    .collect();
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(CAPITAL)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&[SymbolData::new("X", candles)], |_| TimedLongStrategy {
            entry_idx: 0,
            exit_idx: usize::MAX,
        })
        .unwrap();

    let quantity = CAPITAL / FILL_OPEN;
    let curve: Vec<f64> = result
        .portfolio_equity_curve
        .iter()
        .map(|p| p.equity)
        .collect();
    assert_eq!(curve[0], CAPITAL);
    assert!((curve[1] - quantity * CLOSES[1]).abs() < 1e-9, "{curve:?}");
    assert_eq!(result.symbols["X"].equity_curve[0].equity, CAPITAL);
    assert!(result.allocation_history[0].positions.is_empty());
}

#[test]
fn a_portfolio_position_opened_at_the_ex_date_open_gets_no_dividend() {
    let candles = make_candles(&[100.0; 4]);
    let dividends = vec![Dividend::__new(candles[1].timestamp, 1.0, None)];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    );
    let result = PortfolioEngine::new(config)
        .run(
            &[SymbolData::new("X", candles).with_dividends(dividends)],
            |_| FirstBarLongElseHold { enabled: true },
        )
        .unwrap();

    assert_eq!(result.symbols["X"].trades[0].dividend_income, 0.0);
    assert_eq!(result.final_equity, 10_000.0);
}

#[derive(Clone)]
struct FirstBarBuyLimit;

impl Strategy for FirstBarBuyLimit {
    fn name(&self) -> &str {
        "First Bar Buy Limit"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == 0 {
            Signal::buy_limit(ctx.timestamp(), ctx.close(), 95.0)
        } else {
            Signal::hold()
        })
    }
}

#[test]
fn a_limit_entry_in_a_portfolio_run_is_an_error() {
    let err = PortfolioEngine::new(PortfolioConfig::default())
        .run(&[SymbolData::new("X", make_candles(&[100.0; 4]))], |_| {
            FirstBarBuyLimit
        })
        .unwrap_err();

    assert!(
        matches!(&err, BacktestError::InvalidParameter { param, .. } if param == "order_type"),
        "{err}"
    );
}

#[test]
fn symbol_order_does_not_change_any_result_bit() {
    let data: Vec<SymbolData> = (0..6)
        .map(|k| {
            let prices: Vec<f64> = (0..12)
                .map(|i| 10.0 + k as f64 * 1.37 + (i as f64 * 0.7 + k as f64).sin() * 0.91)
                .collect();
            SymbolData::new(format!("S{k}"), make_candles(&prices))
        })
        .collect();
    let mut reversed = data.clone();
    reversed.reverse();
    let config =
        PortfolioConfig::new(BacktestConfig::default()).allocation(AllocationMode::EqualWeight);
    let run = |data: &[SymbolData]| {
        PortfolioEngine::new(config.clone())
            .run(data, |_| TimedLongStrategy {
                entry_idx: 1,
                exit_idx: 8,
            })
            .unwrap()
    };
    let bits = |result: &PortfolioResult| {
        let curve: Vec<u64> = result
            .portfolio_equity_curve
            .iter()
            .map(|p| p.equity.to_bits())
            .collect();
        let metrics = serde_json::to_string(&result.portfolio_metrics).unwrap();
        (result.final_equity.to_bits(), curve, metrics)
    };

    let forward = run(&data);
    for _ in 0..8 {
        assert_eq!(bits(&forward), bits(&run(&reversed)));
    }
}

fn invalid_param(config: PortfolioConfig, data: &[SymbolData]) -> String {
    match PortfolioEngine::new(config).run(data, |_| SmaCrossover::new(2, 3)) {
        Err(BacktestError::InvalidParameter { param, .. }) => param,
        other => panic!("expected an invalid parameter, got {other:?}"),
    }
}

#[test]
fn portfolio_input_errors_are_reported_before_the_run() {
    let candles = make_candles(&[100.0; 6]);
    let mut unsorted = candles.clone();
    unsorted.swap(1, 2);
    let config = PortfolioConfig::default;

    assert_eq!(
        invalid_param(
            config(),
            &[
                SymbolData::new("A", candles.clone()),
                SymbolData::new("A", candles.clone()),
            ]
        ),
        "symbol_data"
    );
    assert_eq!(
        invalid_param(config(), &[SymbolData::new("A", vec![])]),
        "candles"
    );
    assert_eq!(
        invalid_param(config(), &[SymbolData::new("A", unsorted)]),
        "candles"
    );
    assert_eq!(
        invalid_param(
            config().allocation(AllocationMode::CustomWeights(HashMap::from([(
                "B".to_string(),
                0.5
            )]))),
            &[SymbolData::new("A", candles.clone())]
        ),
        "rebalance"
    );
    assert_eq!(
        invalid_param(
            config().max_total_positions(0),
            &[SymbolData::new("A", candles.clone())]
        ),
        "max_total_positions"
    );
    let base = BacktestConfig {
        initial_capital: f64::NAN,
        ..BacktestConfig::default()
    };
    assert_eq!(
        invalid_param(PortfolioConfig::new(base), &[SymbolData::new("A", candles)]),
        "initial_capital"
    );
}

#[derive(Clone)]
struct LongThenScaleIn;

impl Strategy for LongThenScaleIn {
    fn name(&self) -> &str {
        "Long Then Scale In"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == 0 && !ctx.has_position() {
            Signal::long(ctx.timestamp(), ctx.close())
        } else if ctx.index == 2 && ctx.has_position() {
            Signal::scale_in(ctx.timestamp(), ctx.close(), 0.5)?
        } else {
            Signal::hold()
        })
    }
}

#[test]
fn same_bar_scale_ins_share_one_buying_power() {
    // A and B open 2,000 and 1,600 of a 10,000 account, leaving 6,400 cash.
    // Both then scale in by half of equity (5,000) on the same bar: the
    // first fits, and the second must see the 1,400 left, not the 6,400.
    let prices = [100.0; 6];
    let data = vec![
        SymbolData::new("A", make_candles(&prices)),
        SymbolData::new("B", make_candles(&prices)),
    ];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .position_size_fraction(0.2)
            .close_at_end(false)
            .build()
            .unwrap(),
    )
    .allocation(AllocationMode::AvailableCapital);

    let result = PortfolioEngine::new(config)
        .run(&data, |_| LongThenScaleIn)
        .unwrap();

    let scale_ins: Vec<bool> = result
        .symbols
        .values()
        .flat_map(|s| &s.signals)
        .filter(|s| s.direction == SignalDirection::ScaleIn)
        .map(|s| s.executed)
        .collect();
    assert_eq!(scale_ins.len(), 2);
    assert_eq!(scale_ins.iter().filter(|&&e| e).count(), 1, "{scale_ins:?}");
    for sym in result.symbols.values() {
        assert!(
            sym.max_leverage_used <= 1.0 + 1e-9,
            "{}",
            sym.max_leverage_used
        );
    }
}

#[test]
fn open_position_costs_and_time_match_the_single_symbol_engine() {
    let config = BacktestConfig::builder()
        .allow_short(true)
        .commission(5.0)
        .commission_rate(0.0)
        .short_borrow_rate(0.5)
        .close_at_end(false)
        .build()
        .unwrap();
    let candles: Vec<Candle> = (0..20)
        .map(|i| Candle::__new(i * 86400, 100.0, 101.0, 99.0, 100.0, 1_000.0, None, None))
        .collect();
    let single = BacktestEngine::new(config.clone())
        .run("X", &candles, EnterShortHold)
        .unwrap();
    let portfolio = PortfolioEngine::new(PortfolioConfig::new(config))
        .run(&[SymbolData::new("X", candles)], |_| EnterShortHold)
        .unwrap();

    let sym = &portfolio.symbols["X"].metrics;
    assert!(single.metrics.total_financing_cost > 0.0);
    assert_eq!(sym.total_commission, single.metrics.total_commission);
    assert!((sym.total_financing_cost / single.metrics.total_financing_cost - 1.0).abs() < 1e-2);
    assert_eq!(
        sym.total_dividend_income,
        single.metrics.total_dividend_income
    );
    assert_eq!(sym.time_in_market, single.metrics.time_in_market);

    let agg = &portfolio.portfolio_metrics;
    assert_eq!(agg.total_commission, single.metrics.total_commission);
    assert_eq!(agg.total_financing_cost, sym.total_financing_cost);
}

#[test]
fn a_symbol_with_zero_weight_reports_a_zero_return() {
    let data = vec![
        SymbolData::new("A", make_candles(&[100.0, 101.0, 102.0, 103.0, 104.0])),
        SymbolData::new("B", make_candles(&[50.0, 51.0, 52.0, 53.0, 54.0])),
    ];
    let weights = HashMap::from([("A".to_string(), 1.0), ("B".to_string(), 0.0)]);
    let config = PortfolioConfig::new(BacktestConfig::zero_cost())
        .allocation(AllocationMode::CustomWeights(weights));

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    assert_eq!(result.symbols["B"].metrics.total_return, 0.0);
}

#[derive(Clone)]
struct ScaleOutThenReverse;

impl Strategy for ScaleOutThenReverse {
    fn name(&self) -> &str {
        "Scale Out Then Reverse"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(match ctx.index {
            0 => Signal::long(ctx.timestamp(), ctx.close()),
            2 if ctx.has_position() => Signal::scale_out(ctx.timestamp(), ctx.close(), 1.0)?,
            2 => Signal::short(ctx.timestamp(), ctx.close()),
            _ => Signal::hold(),
        })
    }
}

fn assert_reversal_matches_single_engine<S: Strategy>(prices: &[f64], strategy: impl Fn() -> S) {
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .allow_short(true)
        .build()
        .unwrap();
    let candles = make_candles(prices);
    let single = BacktestEngine::new(config.clone())
        .run("X", &candles, strategy())
        .unwrap();
    let portfolio = PortfolioEngine::new(PortfolioConfig::new(config))
        .run(&[SymbolData::new("X", candles)], |_| strategy())
        .unwrap();

    let fills = |trades: &[crate::Trade]| {
        trades
            .iter()
            .map(|t| {
                (
                    t.side,
                    t.entry_timestamp,
                    t.entry_price,
                    t.exit_timestamp,
                    t.exit_price,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(single.trades.len(), 2);
    assert_eq!(fills(&portfolio.symbols["X"].trades), fills(&single.trades));
}

#[test]
fn an_exit_reversal_fills_like_the_single_symbol_engine() {
    assert_reversal_matches_single_engine(
        &[
            10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 11.0, 12.0, 13.0, 14.0, 13.0, 12.0, 11.0, 10.0,
            9.0, 8.0,
        ],
        || SmaCrossover::new(2, 3),
    );
}

#[test]
fn a_full_scale_out_reversal_fills_like_the_single_symbol_engine() {
    assert_reversal_matches_single_engine(&[10.0, 11.0, 12.0, 11.0, 10.0, 9.0], || {
        ScaleOutThenReverse
    });
}

struct ExitThenReenter;

impl Strategy for ExitThenReenter {
    fn name(&self) -> &str {
        "exit-then-reenter"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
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
    let candles: Vec<Candle> = (0..10)
        .map(|i| Candle::__new(i * 86400, 100.0, 101.0, 99.0, 100.0, 1_000.0, None, None))
        .collect();
    let portfolio = PortfolioEngine::new(PortfolioConfig::new(config))
        .run(&[SymbolData::new("X", candles)], |_| ExitThenReenter)
        .unwrap();

    assert_eq!(portfolio.symbols["X"].trades.len(), 1);
    assert_eq!(portfolio.symbols["X"].metrics.max_idle_secs, 4 * 86400);
    assert_eq!(portfolio.portfolio_metrics.max_idle_secs, 4 * 86400);
}

fn fill_bar_exit(fill_bar: (f64, f64, f64)) -> Option<(i64, f64)> {
    let mut candles = make_candles(&[100.0, 100.0, 100.0]);
    (candles[1].open, candles[1].high, candles[1].low) = fill_bar;
    let base = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .stop_loss_rate(0.05)
        .take_profit_rate(0.05)
        .close_at_end(false)
        .build()
        .unwrap();
    let result = PortfolioEngine::new(PortfolioConfig::new(base))
        .run(&[SymbolData::new("X", candles)], |_| FirstBarLongElseHold {
            enabled: true,
        })
        .unwrap();
    result.symbols["X"]
        .trades
        .first()
        .map(|t| (t.exit_timestamp, t.exit_price))
}

#[test]
fn an_entry_filled_at_the_open_tests_both_levels_on_its_fill_bar() {
    assert_eq!(
        fill_bar_exit((98.0, 99.0, 90.0)),
        Some((86_400, 98.0 * 0.95))
    );
    assert_eq!(
        fill_bar_exit((103.0, 110.0, 101.0)),
        Some((86_400, 103.0 * 1.05))
    );
    assert_eq!(fill_bar_exit((100.0, 110.0, 90.0)), Some((86_400, 95.0)));
}

#[derive(Clone)]
enum SignalLogCase {
    AlwaysLong,
    AlwaysExit,
    ExitWithWeakReentry,
}

impl Strategy for SignalLogCase {
    fn name(&self) -> &str {
        "Signal Log Case"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        let (ts, close) = (ctx.timestamp(), ctx.close());
        let weak = crate::signal::SignalStrength::clamped(0.1);
        Ok(match (self, ctx.has_position()) {
            (Self::AlwaysLong, _) => Signal::long(ts, close),
            (Self::AlwaysExit, _) => Signal::exit(ts, close),
            (Self::ExitWithWeakReentry, true) => Signal::exit(ts, close),
            (Self::ExitWithWeakReentry, false) if ctx.index == 0 => Signal::long(ts, close),
            (Self::ExitWithWeakReentry, false) => Signal::long(ts, close).with_strength(weak),
        })
    }
}

#[test]
fn portfolio_logs_the_same_signals_as_the_single_symbol_engine() {
    let candles = make_candles(&[100.0; 4]);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .min_signal_strength(0.5)
        .build()
        .unwrap();
    for case in [
        SignalLogCase::AlwaysLong,
        SignalLogCase::AlwaysExit,
        SignalLogCase::ExitWithWeakReentry,
    ] {
        let single = BacktestEngine::new(config.clone())
            .run("X", &candles, case.clone())
            .unwrap();
        let portfolio = PortfolioEngine::new(PortfolioConfig::new(config.clone()))
            .run(&[SymbolData::new("X", candles.clone())], |_| case.clone())
            .unwrap();
        let log = |signals: &[crate::SignalRecord]| -> Vec<(i64, SignalDirection, bool)> {
            let mut log: Vec<_> = signals
                .iter()
                .map(|s| (s.timestamp, s.direction, s.executed))
                .collect();
            log.sort_by_key(|&(ts, direction, _)| (ts, direction as u8));
            log
        };
        assert_eq!(
            portfolio.symbols["X"].metrics.total_signals,
            single.metrics.total_signals
        );
        assert_eq!(log(&portfolio.symbols["X"].signals), log(&single.signals));
    }
}

#[test]
fn portfolio_margin_interest_is_charged_on_the_debit_net_of_unreinvested_dividends() {
    let candles = make_candles(&[100.0; 10]);
    let dividends = vec![Dividend::__new(candles[4].timestamp, 5.0, None)];
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .max_leverage(2.0)
        .margin_interest_rate(0.10)
        .bars_per_year(252.0)
        .close_at_end(false)
        .build()
        .unwrap();
    let result = PortfolioEngine::new(PortfolioConfig::new(config))
        .run(
            &[SymbolData::new("X", candles).with_dividends(dividends)],
            |_| TimedLongStrategy {
                entry_idx: 0,
                exit_idx: usize::MAX,
            },
        )
        .unwrap();

    let quantity = result.symbols["X"]
        .open_position
        .as_ref()
        .expect("long stays open")
        .quantity;
    // Filled and first charged at bar 1; the dividend is held from bar 4.
    let mut cash = 10_000.0 - quantity * 100.0;
    let mut expected = 0.0;
    for bar in 1..10 {
        let unreinvested = if bar >= 4 { quantity * 5.0 } else { 0.0 };
        let fee = (-(cash + unreinvested)).max(0.0) * 0.10 / 252.0;
        cash -= fee;
        expected += fee;
    }
    let charged = result.portfolio_metrics.total_financing_cost;
    assert!((charged - expected).abs() < 1e-9, "{charged} != {expected}");
}

#[derive(Clone)]
struct LongAtQuotedPrice;

impl Strategy for LongAtQuotedPrice {
    fn name(&self) -> &str {
        "Long At Quoted Price"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == 0 {
            Signal::long(ctx.timestamp(), 105.0)
        } else {
            Signal::hold()
        })
    }
}

#[test]
fn an_executed_portfolio_entry_logs_the_signal_price() {
    let candles = make_candles(&[100.0; 3]);
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .build()
        .unwrap();
    let single = BacktestEngine::new(config.clone())
        .run("X", &candles, LongAtQuotedPrice)
        .unwrap();
    let portfolio = PortfolioEngine::new(PortfolioConfig::new(config))
        .run(&[SymbolData::new("X", candles)], |_| LongAtQuotedPrice)
        .unwrap();

    let entry = |signals: &[crate::SignalRecord]| -> (bool, f64) {
        let record = signals
            .iter()
            .find(|s| s.direction == SignalDirection::Long)
            .expect("entry signal is logged");
        (record.executed, record.price)
    };
    assert_eq!(entry(&single.signals), (true, 105.0));
    assert_eq!(entry(&portfolio.symbols["X"].signals), (true, 105.0));
}

#[test]
fn a_duplicate_timestamp_bar_is_processed_like_the_single_symbol_engine() {
    let flat = |ts: i64| Candle::__new(ts, 100.0, 100.0, 100.0, 100.0, 1_000.0, Some(100.0), None);
    let candles = vec![
        flat(0),
        Candle::__new(
            86_400,
            100.0,
            100.0,
            80.0,
            100.0,
            1_000.0,
            Some(100.0),
            None,
        ),
        flat(86_400),
        flat(172_800),
        flat(259_200),
    ];
    let config = BacktestConfig::builder()
        .commission_rate(0.0)
        .slippage_rate(0.0)
        .stop_loss_rate(0.05)
        .build()
        .unwrap();
    let single = BacktestEngine::new(config.clone())
        .run("X", &candles, FirstBarLongElseHold { enabled: true })
        .unwrap();
    let portfolio = PortfolioEngine::new(PortfolioConfig::new(config))
        .run(&[SymbolData::new("X", candles)], |_| FirstBarLongElseHold {
            enabled: true,
        })
        .unwrap();

    let exits = |trades: &[crate::Trade]| -> Vec<(i64, f64)> {
        trades
            .iter()
            .map(|t| (t.exit_timestamp, t.exit_price))
            .collect()
    };
    assert_eq!(exits(&portfolio.symbols["X"].trades), exits(&single.trades));
    assert_eq!(
        portfolio.portfolio_equity_curve.len(),
        single.equity_curve.len()
    );
}

#[test]
fn a_scale_in_keeps_the_symbol_within_max_symbol_fraction() {
    let data = vec![SymbolData::new("A", make_candles(&[100.0; 6]))];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    )
    .max_symbol_fraction(0.1);

    let result = PortfolioEngine::new(config)
        .run(&data, |_| LongThenScaleIn)
        .unwrap();

    let trades = &result.symbols["A"].trades;
    assert_eq!(trades.len(), 1);
    let value = trades[0].quantity * trades[0].entry_price;
    assert!(value <= 1_000.0 + 1e-9, "position value {value}");
}
