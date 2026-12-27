//! Portfolio-level curve, metric, and result-assembly helpers.

use std::collections::BTreeMap;

use indexmap::IndexMap;

use crate::config::BacktestConfig;
use crate::position::Trade;
use crate::result::{BacktestResult, EquityPoint, PerformanceMetrics};
use crate::strategy::Strategy;

use super::super::config::PortfolioConfig;
use super::super::result::{AllocationSnapshot, PortfolioResult};
use super::SymbolData;
use super::state::SymbolState;

/// Fraction of portfolio backtest time with at least one open position.
///
/// Uses allocation snapshots and timestamp deltas so overlapping symbol
/// positions count once (union exposure), not once per symbol/trade.
pub(super) fn compute_portfolio_time_in_market(allocation_history: &[AllocationSnapshot]) -> f64 {
    if allocation_history.len() < 2 {
        return 0.0;
    }

    let total_span = allocation_history.last().map(|s| s.timestamp).unwrap_or(0)
        - allocation_history.first().map(|s| s.timestamp).unwrap_or(0);

    if total_span <= 0 {
        return 0.0;
    }

    let mut exposed_secs: i64 = 0;
    for window in allocation_history.windows(2) {
        let current = &window[0];
        let next = &window[1];
        if !current.positions.is_empty() {
            exposed_secs += (next.timestamp - current.timestamp).max(0);
        }
    }

    (exposed_secs as f64 / total_span as f64).clamp(0.0, 1.0)
}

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

/// Assemble per-symbol results and aggregate portfolio metrics.
pub(super) fn build_portfolio_result<S: Strategy>(
    config: &PortfolioConfig,
    mut states: BTreeMap<String, SymbolState<'_, S>>,
    symbol_data: &[SymbolData],
    portfolio_equity_curve: Vec<EquityPoint>,
    allocation_history: Vec<AllocationSnapshot>,
    initial_capital: f64,
    final_equity: f64,
) -> PortfolioResult {
    // ── Build per-symbol BacktestResult ────────────────────────────────────
    let symbol_results: IndexMap<String, BacktestResult> = symbol_data
        .iter()
        .filter_map(|data| states.remove_entry(&data.symbol))
        .map(|(sym, state)| {
            // Per-symbol final equity: sym_initial_capital + all realized P&L + open position value.
            // sym_initial_capital is the expected allocation (not the full portfolio capital),
            // so return %, Sharpe, etc. correctly reflect per-symbol performance.
            let sym_final_equity = state
                .equity_curve
                .last()
                .map(|ep| ep.equity)
                .unwrap_or(state.sym_initial_capital);

            let exec_count = state.signals.iter().filter(|s| s.executed).count();
            let mut metrics = PerformanceMetrics::calculate(
                &state.trades,
                &state.equity_curve,
                state.sym_initial_capital,
                state.signals.len(),
                exec_count,
                config.base.risk_free_rate,
                state.bars_per_year,
            );

            if let (Some(pos), Some(first), Some(last)) =
                (&state.position, state.candles.first(), state.candles.last())
            {
                metrics.add_open_position_totals(pos);
                metrics.add_open_position_time(pos, &state.trades, first.timestamp, last.timestamp);
                metrics.add_open_position_idle(
                    &state.trades,
                    &[(pos.entry_timestamp, last.timestamp)],
                );
            }

            let start_ts = state.candles.first().map(|c| c.timestamp).unwrap_or(0);
            let end_ts = state.candles.last().map(|c| c.timestamp).unwrap_or(0);

            let result = BacktestResult {
                symbol: sym.clone(),
                strategy_name: state.strategy_name.clone(),
                config: BacktestConfig {
                    bars_per_year: state.bars_per_year,
                    ..config.base.clone()
                },
                start_timestamp: start_ts,
                end_timestamp: end_ts,
                initial_capital: state.sym_initial_capital,
                final_equity: sym_final_equity,
                metrics,
                trades: state.trades,
                equity_curve: state.equity_curve,
                signals: state.signals,
                open_position: state.position,
                benchmark: None,
                diagnostics: vec![],
                max_leverage_used: state.sym_max_leverage,
            };

            (sym, result)
        })
        .collect();

    // ── Aggregate portfolio metrics ────────────────────────────────────────
    let mut by_symbol: Vec<&BacktestResult> = symbol_results.values().collect();
    by_symbol.sort_by(|a, b| a.symbol.cmp(&b.symbol));
    let all_trades = chronological_trades(&by_symbol);

    let total_signals: usize = symbol_results.values().map(|r| r.signals.len()).sum();
    let executed_signals: usize = symbol_results
        .values()
        .flat_map(|r| r.signals.iter())
        .filter(|s| s.executed)
        .count();

    let mut portfolio_metrics = PerformanceMetrics::calculate(
        &all_trades,
        &portfolio_equity_curve,
        initial_capital,
        total_signals,
        executed_signals,
        config.base.risk_free_rate,
        config.base.bars_per_year,
    );
    portfolio_metrics.time_in_market = compute_portfolio_time_in_market(&allocation_history);
    let mut open_spans = Vec::new();
    for result in symbol_results.values() {
        if let Some(pos) = &result.open_position {
            portfolio_metrics.add_open_position_totals(pos);
            open_spans.push((pos.entry_timestamp, result.end_timestamp));
        }
    }
    portfolio_metrics.add_open_position_idle(&all_trades, &open_spans);

    PortfolioResult {
        symbols: symbol_results,
        portfolio_equity_curve,
        portfolio_metrics,
        initial_capital,
        final_equity,
        allocation_history,
    }
}

/// Every symbol's trades ordered by exit, then entry, then symbol, so streaks
/// and idle gaps run across symbols in time order.
fn chronological_trades(by_symbol: &[&BacktestResult]) -> Vec<Trade> {
    let mut trades: Vec<Trade> = by_symbol
        .iter()
        .flat_map(|r| r.trades.iter().cloned())
        .collect();
    trades.sort_by_key(|t| (t.exit_timestamp, t.entry_timestamp));
    trades
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result::fixtures::{equity_point, make_result, make_trade_timed};

    fn result_with(symbol: &str, trades: Vec<Trade>) -> BacktestResult {
        BacktestResult {
            symbol: symbol.to_string(),
            ..make_result(trades, Vec::new())
        }
    }

    #[test]
    fn streaks_and_idle_time_follow_exit_order_across_symbols() {
        let aapl = result_with(
            "AAPL",
            vec![
                make_trade_timed(10.0, 0.01, 0, 10),
                make_trade_timed(10.0, 0.01, 30, 40),
            ],
        );
        let msft = result_with(
            "MSFT",
            vec![
                make_trade_timed(10.0, 0.01, 5, 20),
                make_trade_timed(-10.0, -0.01, 25, 30),
                make_trade_timed(-10.0, -0.01, 45, 50),
            ],
        );
        let trades = chronological_trades(&[&aapl, &msft]);
        let equity = [
            equity_point(0, 10_000.0, 0.0),
            equity_point(50, 10_000.0, 0.0),
        ];
        let m = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 5, 5, 0.0, 252.0);

        assert_eq!((m.max_consecutive_wins, m.max_consecutive_losses), (2, 1));
        assert_eq!(m.max_idle_secs, 5);
    }

    #[test]
    fn a_position_open_in_another_symbol_is_not_idle() {
        let a = result_with("A", vec![make_trade_timed(10.0, 0.01, 0, 10)]);
        let b = result_with("B", vec![make_trade_timed(10.0, 0.01, 50, 60)]);
        let c = result_with("C", vec![make_trade_timed(10.0, 0.01, 5, 100)]);
        let trades = chronological_trades(&[&a, &b, &c]);
        let equity = [
            equity_point(0, 10_000.0, 0.0),
            equity_point(100, 10_030.0, 0.0),
        ];
        let m = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 3, 3, 0.0, 252.0);

        assert_eq!(m.max_idle_secs, 0);
    }
}
