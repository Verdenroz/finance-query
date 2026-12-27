//! Margin, financing, and sizing parity tests.

use crate::signal::{Signal, SignalDirection};
use crate::strategy::{Strategy, StrategyContext};
use crate::{BacktestConfig, PositionSizing};
use finance_query_types::indicators::Indicator;

use super::super::config::PortfolioConfig;
use super::tests::{FirstBarDirectionalEntry, FirstBarLongElseHold, make_candles};
use super::{PortfolioEngine, PortfolioResult, SymbolData};

#[derive(Clone)]
struct ShortThenScaleIn;

impl Strategy for ShortThenScaleIn {
    fn name(&self) -> &str {
        "Short Then Scale In"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == 0 {
            Signal::short(ctx.timestamp(), ctx.close())
        } else if ctx.has_position() {
            Signal::scale_in(ctx.timestamp(), ctx.close(), 1.0).unwrap()
        } else {
            Signal::hold()
        })
    }
}

#[test]
fn test_short_scale_in_cannot_exceed_portfolio_equity() {
    let prices = vec![100.0; 10];
    let data = vec![SymbolData::new("A", make_candles(&prices))];

    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .allow_short(true)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| ShortThenScaleIn)
        .unwrap();

    assert!(
        result.symbols["A"].max_leverage_used <= 1.0 + 1e-9,
        "repeated short scale-ins reached {:.3}x in an unlevered portfolio",
        result.symbols["A"].max_leverage_used,
    );
}

#[derive(Clone)]
struct LongAtBar {
    bar: usize,
}

impl Strategy for LongAtBar {
    fn name(&self) -> &str {
        "Long At Bar"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if ctx.index == self.bar && !ctx.has_position() {
            Signal::long(ctx.timestamp(), ctx.close())
        } else {
            Signal::hold()
        })
    }
}

#[derive(Clone)]
struct FirstBarLongWithBracketStop;

impl Strategy for FirstBarLongWithBracketStop {
    fn name(&self) -> &str {
        "First Bar Long With Bracket Stop"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        if ctx.index == 0 && !ctx.has_position() {
            Signal::long(ctx.timestamp(), ctx.close()).stop_loss(0.05)
        } else {
            Ok(Signal::hold())
        }
    }
}

#[test]
fn test_per_trade_bracket_stop_fires_in_portfolio() {
    let data = vec![SymbolData::new(
        "A",
        make_candles(&[100.0, 100.0, 100.0, 95.2]),
    )];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarLongWithBracketStop)
        .unwrap();

    let sym = &result.symbols["A"];
    assert_eq!(
        sym.trades.len(),
        1,
        "the signal-level stop_loss bracket must produce a stop exit"
    );
    assert!((sym.trades[0].exit_price - 95.0).abs() < 1e-9);
}

#[test]
fn a_levered_entry_stopped_out_on_its_fill_bar_reports_its_leverage() {
    let mut candles = make_candles(&[100.0, 100.0, 100.0]);
    candles[1].low = 90.0;
    let data = vec![SymbolData::new("A", candles)];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .max_leverage(2.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarLongWithBracketStop)
        .unwrap();

    let sym = &result.symbols["A"];
    assert_eq!(sym.trades.len(), 1);
    assert_eq!(sym.trades[0].exit_timestamp, 86_400);
    assert_eq!(sym.max_leverage_used, 2.0);
}

#[test]
fn test_levered_entry_doubles_notional() {
    let data = vec![SymbolData::new("A", make_candles(&[100.0; 5]))];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .max_leverage(2.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    let sym = &result.symbols["A"];
    assert_eq!(sym.trades.len(), 1);
    assert!(
        (sym.trades[0].entry_quantity - 200.0).abs() < 1.0,
        "expected a 2x notional fill, got {} shares",
        sym.trades[0].entry_quantity
    );
    assert!(
        (sym.max_leverage_used - 2.0).abs() < 0.05,
        "got {:.3}x",
        sym.max_leverage_used
    );
    assert!((result.final_equity - 10_000.0).abs() < 1e-6);
}

#[test]
fn test_portfolio_margin_call_liquidates_largest_first() {
    let data = vec![
        SymbolData::new("A", make_candles(&[100.0, 100.0, 40.0])),
        SymbolData::new("B", make_candles(&[100.0, 100.0, 40.0])),
    ];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .max_leverage(2.0)
            .position_size_fraction(0.5)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    let a = &result.symbols["A"];
    let b = &result.symbols["B"];
    assert_eq!(a.trades.len(), 1, "largest position should be liquidated");
    assert!(
        a.trades[0]
            .exit_signal
            .reason
            .as_deref()
            .unwrap_or_default()
            .contains("Margin call"),
    );
    assert!(a.open_position.is_none());
    assert!(
        b.open_position.is_some() && b.trades.is_empty(),
        "liquidation should stop once the requirement is met"
    );
}

#[test]
fn test_short_borrow_accrues_financing_in_portfolio() {
    let data = vec![SymbolData::new("A", make_candles(&[100.0; 5]))];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .allow_short(true)
            .short_borrow_rate(0.252)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarDirectionalEntry {
            direction: SignalDirection::Short,
        })
        .unwrap();

    // 100 shares shorted at 100: 0.252 / 252 = 0.1% per bar on 10,000
    // notional, accrued on bars 1..=4.
    let trade = &result.symbols["A"].trades[0];
    assert!(
        (trade.financing_cost - 40.0).abs() < 1e-6,
        "got {}",
        trade.financing_cost
    );
    let total_pnl: f64 = result
        .symbols
        .values()
        .flat_map(|r| r.trades.iter())
        .map(|t| t.pnl)
        .sum();
    assert!(
        (result.final_equity - (10_000.0 + total_pnl)).abs() < 1e-6,
        "final {} vs initial + pnl {}",
        result.final_equity,
        10_000.0 + total_pnl
    );
}

#[test]
fn a_symbol_borrows_and_annualises_on_its_own_calendar() {
    let data = vec![SymbolData::new("A", make_candles(&[100.0; 5])).with_bars_per_year(504.0)];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .allow_short(true)
            .short_borrow_rate(0.252)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap(),
    );

    let result = PortfolioEngine::new(config)
        .run(&data, |_| FirstBarDirectionalEntry {
            direction: SignalDirection::Short,
        })
        .unwrap();

    // 0.252 / 504 = 0.05% per bar on 10,000 notional, accrued on bars 1..=4.
    let symbol = &result.symbols["A"];
    assert!((symbol.trades[0].financing_cost - 20.0).abs() < 1e-6);
    assert_eq!(symbol.config.bars_per_year, 504.0);
}

#[test]
fn test_volatility_sizing_shrinks_portfolio_entry() {
    let wild: Vec<f64> = (0..12)
        .map(|i| if i % 2 == 0 { 100.0 } else { 106.0 })
        .collect();
    let run = |sizing: PositionSizing| {
        let data = vec![SymbolData::new("A", make_candles(&wild))];
        let config = PortfolioConfig::new(
            BacktestConfig::builder()
                .initial_capital(10_000.0)
                .commission_rate(0.0)
                .slippage_rate(0.0)
                .position_sizing(sizing)
                .build()
                .unwrap(),
        );
        PortfolioEngine::new(config)
            .run(&data, |_| LongAtBar { bar: 8 })
            .unwrap()
            .symbols["A"]
            .trades[0]
            .entry_quantity
    };

    let fixed = run(PositionSizing::FixedFraction);
    let vol_sized = run(PositionSizing::VolatilityTarget {
        target_vol: 0.005,
        lookback: 5,
    });
    assert!(
        vol_sized < fixed * 0.5,
        "vol-sized {vol_sized} vs fixed {fixed}"
    );
}

fn levered_pair_config() -> PortfolioConfig {
    PortfolioConfig::new(
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .max_leverage(2.0)
            .position_size_fraction(0.5)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap(),
    )
}

fn margin_calls(result: &crate::portfolio::PortfolioResult) -> usize {
    result
        .symbols
        .values()
        .flat_map(|s| &s.trades)
        .filter(|t| {
            t.exit_signal
                .reason
                .as_deref()
                .is_some_and(|r| r.contains("Margin call"))
        })
        .count()
}

#[test]
fn test_a_zero_close_on_one_symbol_does_not_liquidate_a_healthy_one() {
    let mut a = make_candles(&[100.0, 100.0, 100.0]);
    a[2].close = 0.0;
    let data = vec![
        SymbolData::new("A", a),
        SymbolData::new("B", make_candles(&[100.0, 100.0, 100.0])),
    ];

    let result = PortfolioEngine::new(levered_pair_config())
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    assert_eq!(margin_calls(&result), 0);
    assert!(result.symbols["B"].open_position.is_some());
}

#[test]
fn test_a_nan_close_on_one_symbol_does_not_hide_a_margin_call() {
    let mut b = make_candles(&[100.0, 100.0, 100.0]);
    b[2].close = f64::NAN;
    let data = vec![
        SymbolData::new("A", make_candles(&[100.0, 100.0, 1.0])),
        SymbolData::new("B", b),
    ];

    let result = PortfolioEngine::new(levered_pair_config())
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    assert_eq!(margin_calls(&result), 1);
}

fn run_with_flat_commission_fn(fee: f64, position_size_fraction: f64) -> PortfolioResult {
    let data = vec![SymbolData::new(
        "A",
        make_candles(&[100.0, 101.0, 102.0, 103.0, 104.0, 105.0]),
    )];
    let config = PortfolioConfig::new(
        BacktestConfig::builder()
            .slippage_rate(0.0)
            .position_size_fraction(position_size_fraction)
            .commission_fn(move |_, _| fee)
            .build()
            .unwrap(),
    );

    PortfolioEngine::new(config)
        .run(&data, |_| LongAtBar { bar: 1 })
        .unwrap()
}

#[test]
fn test_full_allocation_long_fits_custom_commission() {
    let result = run_with_flat_commission_fn(1.0, 1.0);

    let trades = &result.symbols["A"].trades;
    assert_eq!(trades.len(), 1);
    assert!(trades[0].entry_price * trades[0].quantity + 1.0 <= result.initial_capital);
}

#[test]
fn test_commission_above_the_allocation_opens_nothing() {
    let result = run_with_flat_commission_fn(6_000.0, 0.5);

    assert!(result.symbols["A"].trades.is_empty());
}

#[test]
fn test_margin_call_never_exits_a_symbol_without_a_bar() {
    let data = vec![
        SymbolData::new("A", make_candles(&[100.0, 100.0, 100.0, 100.0, 60.0])),
        SymbolData::new(
            "B",
            make_candles(&[100.0, 100.0, 100.0, 100.0, 100.0, 1.0, 1.0]),
        ),
    ];
    let a_timestamps: Vec<i64> = data[0].candles.iter().map(|c| c.timestamp).collect();

    let result = PortfolioEngine::new(levered_pair_config())
        .run(&data, |_| FirstBarLongElseHold { enabled: true })
        .unwrap();

    assert!(margin_calls(&result) > 0);
    for trade in &result.symbols["A"].trades {
        assert!(
            a_timestamps.contains(&trade.exit_timestamp),
            "A exited at {}, where it has no bar",
            trade.exit_timestamp,
        );
    }
}
