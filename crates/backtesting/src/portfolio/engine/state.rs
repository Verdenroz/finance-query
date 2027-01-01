//! Per-symbol simulation state and shared account arithmetic.

use std::collections::{BTreeMap, HashMap};

use crate::engine::SizingSeries;
use crate::error::{BacktestError, Result};
use crate::position::{Position, Trade};
use crate::result::{EquityPoint, SignalRecord};
use crate::strategy::{SlotTable, Strategy};
use finance_query_types::indicators::SeriesMap;
use finance_query_types::{Candle, Dividend};

/// A bar on the portfolio timeline: its timestamp and how many earlier bars
/// of the same symbol share that timestamp.
pub(super) type BarKey = (i64, usize);

/// Per-symbol simulation state (private to the engine).
pub(super) struct SymbolState<'m, S: Strategy> {
    pub(super) candles: Vec<Candle>,
    pub(super) dividends: Vec<Dividend>,
    /// First candle index at each timestamp.
    pub(super) ts_index: HashMap<i64, usize>,
    pub(super) indicators: &'m SeriesMap,
    pub(super) slots: SlotTable<'m>,
    pub(super) sizing_series: SizingSeries,
    pub(super) strategy: S,
    pub(super) warmup: usize,
    pub(super) position: Option<Position>,
    pub(super) hwm: Option<f64>,
    pub(super) extremes: Option<crate::strategy::PositionExtremes>,
    pub(super) track_extremes: bool,
    pub(super) div_idx: usize,
    pub(super) trades: Vec<Trade>,
    pub(super) signals: Vec<SignalRecord>,
    /// Cumulative realized P&L (net of commissions and dividends) from closed trades.
    pub(super) realized_pnl: f64,
    /// Per-symbol equity curve: sym_initial_capital + realized_pnl + open position unrealized P&L.
    pub(super) equity_curve: Vec<EquityPoint>,
    /// Running peak equity for per-symbol drawdown calculation.
    pub(super) sym_peak: f64,
    /// Peak gross exposure over portfolio equity, not over `sym_initial_capital`:
    /// entries draw on the shared cash pool, which the static sleeve baseline
    /// does not track.
    pub(super) sym_max_leverage: f64,
    /// Expected per-symbol capital allocation (derived from portfolio config at setup time).
    ///
    /// Used as the baseline for per-symbol equity, total_return, Sharpe, etc.
    /// so that metrics reflect the actual allocation rather than the full portfolio
    /// initial_capital.
    pub(super) sym_initial_capital: f64,
    pub(super) bars_per_year: f64,
    /// Name of the strategy used for this symbol (for reporting).
    pub(super) strategy_name: String,
}

impl<S: Strategy> SymbolState<'_, S> {
    /// Candle index of `bar`, or `None` when the symbol has no such bar.
    pub(super) fn bar_index(&self, (ts, occurrence): BarKey) -> Option<usize> {
        let idx = self.ts_index.get(&ts)? + occurrence;
        self.candles
            .get(idx)
            .filter(|c| c.timestamp == ts)
            .map(|_| idx)
    }

    /// Candle index of `bar`, which must be one of the symbol's bars.
    pub(super) fn index_of(&self, (ts, occurrence): BarKey) -> usize {
        self.ts_index[&ts] + occurrence
    }

    /// The key of every candle, in order.
    pub(super) fn bar_keys(&self) -> impl Iterator<Item = BarKey> + '_ {
        self.candles.iter().scan(None::<BarKey>, |prev, c| {
            let bar = match *prev {
                Some((ts, n)) if ts == c.timestamp => (ts, n + 1),
                _ => (c.timestamp, 0),
            };
            *prev = Some(bar);
            Some(bar)
        })
    }
}

/// Notional available to a new entry: equity times `max_leverage` minus
/// marked gross exposure, so aggregate exposure stays within the ceiling.
///
/// Equity includes unreinvested dividends, matching
/// [`compute_portfolio_equity`] and the single-symbol `add_buying_power`. At
/// 1x with only longs this is raw cash plus those dividends (value and
/// exposure cancel); a short reserves twice its marked notional, since its
/// sale proceeds sit in cash while its exposure consumes the same headroom.
pub(super) fn compute_buying_power<S: Strategy>(
    cash: f64,
    states: &BTreeMap<String, SymbolState<'_, S>>,
    bar: BarKey,
    max_leverage: f64,
) -> f64 {
    let (value, gross) = states
        .values()
        .filter_map(|s| {
            s.position.as_ref().and_then(|pos| {
                close_at_or_before(s, bar).map(|close| {
                    (
                        pos.current_value(close) + pos.unreinvested_dividends,
                        pos.quantity * close,
                    )
                })
            })
        })
        .fold((0.0, 0.0), |(v, g), (pv, pg)| (v + pv, g + pg));
    (cash + value) * max_leverage - gross
}

/// Compute total portfolio equity: cash + sum of all open position values.
pub(super) fn compute_portfolio_equity<S: Strategy>(
    cash: f64,
    states: &BTreeMap<String, SymbolState<'_, S>>,
    bar: BarKey,
) -> f64 {
    cash + states
        .values()
        .filter_map(|s| {
            s.position.as_ref().and_then(|pos| {
                close_at_or_before(s, bar)
                    .map(|close| pos.current_value(close) + pos.unreinvested_dividends)
            })
        })
        .sum::<f64>()
}

pub(super) fn last_valid_close<S: Strategy>(
    state: &SymbolState<'_, S>,
    bar: BarKey,
) -> Option<f64> {
    state.candles[..bars_through(state, bar)]
        .iter()
        .rev()
        .map(|c| c.close)
        .find(|close| close.is_finite() && *close > 0.0)
}

/// The close of `bar`, or of the symbol's last bar before it when the symbol
/// does not trade on it.
pub(super) fn close_at_or_before<S: Strategy>(
    state: &SymbolState<'_, S>,
    bar: BarKey,
) -> Option<f64> {
    state.candles[..bars_through(state, bar)]
        .last()
        .map(|c| c.close)
}

/// Number of the symbol's bars at or before `bar` on the timeline.
fn bars_through<S: Strategy>(state: &SymbolState<'_, S>, bar: BarKey) -> usize {
    match state.bar_index(bar) {
        Some(idx) => idx + 1,
        None => state.candles.partition_point(|c| c.timestamp <= bar.0),
    }
}

#[inline]
pub(super) fn symbol_state_mut<'a, 'm, S: Strategy>(
    states: &'a mut BTreeMap<String, SymbolState<'m, S>>,
    symbol: &str,
) -> Result<&'a mut SymbolState<'m, S>> {
    states
        .get_mut(symbol)
        .ok_or_else(|| BacktestError::position(format!("no simulation state for {symbol}")))
}

#[inline]
pub(super) fn symbol_state<'a, 'm, S: Strategy>(
    states: &'a BTreeMap<String, SymbolState<'m, S>>,
    symbol: &str,
) -> Result<&'a SymbolState<'m, S>> {
    states
        .get(symbol)
        .ok_or_else(|| BacktestError::position(format!("no simulation state for {symbol}")))
}
