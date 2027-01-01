//! Multi-symbol portfolio backtesting engine.

use indexmap::IndexMap;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::engine::{
    BacktestEngine, credit_dividends, htf_warmup, precompute, update_position_extremes,
    update_trailing_hwm, validate_series_order,
};
use crate::error::{BacktestError, Result};
use crate::result::EquityPoint;
use crate::signal::Signal;
use crate::strategy::{IndicatorSeries, SlotSink, Strategy};
use finance_query_types::indicators::SeriesMap;
use finance_query_types::{Candle, Dividend};

use super::config::{AllocationMode, PortfolioConfig};
use super::result::{AllocationSnapshot, PortfolioResult};

// ── Public types ──────────────────────────────────────────────────────────────

/// Input data for a single symbol in the portfolio backtest.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct SymbolData {
    /// Ticker symbol (e.g. `"AAPL"`)
    pub symbol: String,

    /// OHLCV candles sorted by timestamp ascending.
    pub candles: Vec<Candle>,

    /// Dividend history sorted by timestamp ascending.
    ///
    /// An empty vec disables dividend processing for this symbol.
    pub dividends: Vec<Dividend>,

    /// Bars in a trading year of this symbol's calendar, or `None` for the
    /// portfolio's [`BacktestConfig::bars_per_year`](crate::BacktestConfig::bars_per_year).
    /// Annualises the symbol's own metrics and prorates its short borrow fee;
    /// portfolio metrics and margin interest stay on the portfolio's value.
    pub bars_per_year: Option<f64>,
}

impl SymbolData {
    /// Convenience constructor with no dividends.
    pub fn new(symbol: impl Into<String>, candles: Vec<Candle>) -> Self {
        Self {
            symbol: symbol.into(),
            candles,
            dividends: vec![],
            bars_per_year: None,
        }
    }

    /// Attach dividends (sorted ascending by timestamp).
    pub fn with_dividends(mut self, dividends: Vec<Dividend>) -> Self {
        self.dividends = dividends;
        self
    }

    /// Annualise this symbol on its own calendar; see [`Self::bars_per_year`].
    pub fn with_bars_per_year(mut self, bars_per_year: f64) -> Self {
        self.bars_per_year = Some(bars_per_year);
        self
    }
}

/// Multi-symbol portfolio backtesting engine.
///
/// Runs all symbols on a shared capital pool, applying the configured
/// allocation strategy and position constraints simultaneously.
pub struct PortfolioEngine {
    config: PortfolioConfig,
}

impl PortfolioEngine {
    /// Create a new portfolio engine.
    pub fn new(config: PortfolioConfig) -> Self {
        Self { config }
    }

    /// Run a portfolio backtest.
    ///
    /// `factory` is called once per symbol to create an independent strategy
    /// instance for that symbol. Use a closure that captures any shared
    /// parameters:
    ///
    /// ```ignore
    /// engine.run(&symbol_data, |sym| SmaCrossover::new(10, 50))
    /// ```
    ///
    /// Entry signals across symbols are ranked by strength (descending); ties
    /// broken alphabetically, giving deterministic results.
    ///
    /// # Errors
    /// Entries fill at the next bar's open only: a long or short signal with a
    /// limit or stop [`OrderType`](crate::OrderType) stops the run with
    /// [`BacktestError::InvalidParameter`].
    pub fn run<S, F>(&self, symbol_data: &[SymbolData], factory: F) -> Result<PortfolioResult>
    where
        S: Strategy,
        F: Fn(&str) -> S,
    {
        let n_symbols = symbol_data.len();
        self.config.validate(n_symbols)?;
        validate_symbol_data(&self.config, symbol_data)?;

        let initial_capital = self.config.base.initial_capital;

        // ── Build per-symbol state ─────────────────────────────────────────────
        let helper_engine = BacktestEngine::new(self.config.base.clone());

        let (strategies, maps): (Vec<S>, Vec<SeriesMap>) = symbol_data
            .iter()
            .map(|data| {
                let strategy = factory(&data.symbol);
                let warmup = strategy
                    .warmup_period()
                    .max(self.config.base.sizing_warmup());
                if data.candles.len() < warmup {
                    return Err(BacktestError::insufficient_data(warmup, data.candles.len()));
                }
                let indicators = precompute(&data.candles, &strategy)?;
                Ok((strategy, indicators))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .unzip();

        let sink = SlotSink::new();
        let mut states: BTreeMap<String, SymbolState<'_, S>> = BTreeMap::new();
        for ((data, mut strategy), indicators) in symbol_data.iter().zip(strategies).zip(&maps) {
            let warmup = strategy
                .warmup_period()
                .max(self.config.base.sizing_warmup())
                .max(htf_warmup(&strategy, indicators));
            let track_extremes = strategy.tracks_position_extremes();
            let strategy_name = strategy.name().to_string();
            strategy.setup(IndicatorSeries::new(indicators, &sink))?;
            let sizing_series = helper_engine.compute_sizing_series(&data.candles);
            let ts_index: HashMap<BarKey, usize> = data
                .candles
                .iter()
                .enumerate()
                .scan(None::<BarKey>, |prev, (i, c)| {
                    let bar = match *prev {
                        Some((ts, n)) if ts == c.timestamp => (ts, n + 1),
                        _ => (c.timestamp, 0),
                    };
                    *prev = Some(bar);
                    Some((bar, i))
                })
                .collect();

            // Pre-compute the expected per-symbol capital allocation so that
            // per-symbol equity, return %, and Sharpe are relative to the
            // actual amount deployed, not the full portfolio initial_capital.
            let sym_initial_capital = self.config.allocation_target(
                &data.symbol,
                initial_capital,
                initial_capital,
                n_symbols,
                self.config.base.position_size_fraction * self.config.base.max_leverage,
            );

            states.insert(
                data.symbol.clone(),
                SymbolState {
                    candles: data.candles.clone(),
                    dividends: data.dividends.clone(),
                    ts_index,
                    indicators,
                    slots: sink.take(),
                    sizing_series,
                    strategy,
                    warmup,
                    position: None,
                    hwm: None,
                    extremes: None,
                    track_extremes,
                    div_idx: 0,
                    trades: vec![],
                    signals: vec![],
                    realized_pnl: 0.0,
                    equity_curve: vec![],
                    sym_peak: sym_initial_capital,
                    sym_max_leverage: 0.0,
                    sym_initial_capital,
                    bars_per_year: data.bars_per_year.unwrap_or(self.config.base.bars_per_year),
                    strategy_name,
                },
            );
        }

        // ── Build master timeline (union of all symbol bars) ───────────────────
        let master_timeline: BTreeSet<BarKey> = states
            .values()
            .flat_map(|s| s.ts_index.keys().copied())
            .collect();

        // ── Shared portfolio state ─────────────────────────────────────────────
        let mut cash = initial_capital;
        let mut portfolio_equity_curve: Vec<EquityPoint> = Vec::new();
        let mut allocation_history: Vec<AllocationSnapshot> = Vec::new();
        let mut portfolio_peak = initial_capital;
        let financing_enabled =
            self.config.base.short_borrow_rate > 0.0 || self.config.base.margin_interest_rate > 0.0;
        let margin_enabled = self.config.base.max_leverage > 1.0 || self.config.base.allow_short;
        let per_bar = 1.0 / self.config.base.bars_per_year;

        let symbols: Vec<String> = states.keys().cloned().collect();
        let mut active_symbols: Vec<&String> = Vec::with_capacity(symbols.len());
        // Signals waiting for their symbol's next bar, and the last bar closed.
        let mut queued: Vec<QueuedOrder> = Vec::new();
        let mut due_entries: Vec<QueuedOrder> = Vec::new();
        let mut prev_bar: Option<BarKey> = None;

        // ── Main simulation loop ───────────────────────────────────────────────
        for &bar in &master_timeline {
            let timestamp = bar.0;
            active_symbols.clear();
            active_symbols.extend(
                symbols
                    .iter()
                    .filter(|sym| states[*sym].ts_index.contains_key(&bar)),
            );

            // --- Step 0: fill orders whose symbol trades on this bar ---------
            // At this bar's open: exits and scales first, then entries ranked
            // against the buying power marked at the last close.
            let mut i = 0;
            while i < queued.len() {
                let order = &queued[i];
                if !states[order.symbol].ts_index.contains_key(&bar) {
                    i += 1;
                } else if order.is_entry() {
                    due_entries.push(queued.remove(i));
                } else {
                    let order = queued.remove(i);
                    // An order waits at least one bar, so a last close exists.
                    let marks_bar = prev_bar.unwrap_or(order.signal_bar);
                    fill_order(&self.config, &mut states, order, marks_bar, &mut cash)?;
                }
            }
            if let Some(marks_bar) = prev_bar
                && !due_entries.is_empty()
            {
                open_pending_entries(
                    &self.config,
                    &helper_engine,
                    &mut states,
                    &mut due_entries,
                    marks_bar,
                    initial_capital,
                    n_symbols,
                    &mut cash,
                )?;
            }

            // Margin interest on a debit cash balance net of unreinvested
            // dividends, split across open positions by gross exposure so it
            // exits through their trades. Skipped when flat, matching the
            // single-symbol engine.
            if financing_enabled && self.config.base.margin_interest_rate > 0.0 {
                let dividends: f64 = states
                    .values()
                    .filter_map(|s| s.position.as_ref())
                    .map(|pos| pos.unreinvested_dividends)
                    .sum();
                let interest = (-(cash + dividends)).max(0.0)
                    * self.config.base.margin_interest_rate
                    * per_bar;
                if interest > 0.0 {
                    let grosses: Vec<(String, f64)> = states
                        .iter()
                        .filter_map(|(sym, s)| {
                            s.position.as_ref().and_then(|pos| {
                                close_at_or_before(s, bar)
                                    .map(|close| (sym.clone(), pos.quantity * close))
                            })
                        })
                        .collect();
                    let gross_total: f64 = grosses.iter().map(|(_, g)| g).sum();
                    if gross_total > 0.0 {
                        cash -= interest;
                        for (sym, gross) in grosses {
                            if let Some(pos) =
                                symbol_state_mut(&mut states, &sym)?.position.as_mut()
                            {
                                pos.accrue_financing_cost(interest * gross / gross_total);
                            }
                        }
                    }
                }
            }

            // --- Step 1: Update position values, dividends, trailing stops ----
            let mut auto_exits: Vec<(String, Signal)> = Vec::new();

            for &sym in &active_symbols {
                let state = symbol_state_mut(&mut states, sym)?;
                let candle_idx = state.ts_index[&bar];
                let close = state.candles[candle_idx].close;

                if financing_enabled
                    && let Some(pos) = state.position.as_mut()
                    && pos.is_short()
                {
                    let fee = pos.quantity
                        * close
                        * self.config.base.short_borrow_rate
                        * state.bars_per_year.recip();
                    if fee > 0.0 {
                        cash -= fee;
                        pos.accrue_financing_cost(fee);
                    }
                }

                let candle = &state.candles[candle_idx];

                if state.track_extremes {
                    update_position_extremes(state.position.as_ref(), &mut state.extremes, candle);
                }

                // Check SL/TP/trailing stop against the hwm as of the prior bar,
                // before this bar's own high/low is folded in below.
                if let Some(ref pos) = state.position
                    && let Some(exit_signal) =
                        check_sl_tp(pos, candle, state.hwm, &self.config.base)
                {
                    auto_exits.push((sym.clone(), exit_signal));
                }

                update_trailing_hwm(state.position.as_ref(), &mut state.hwm, candle);
            }

            // Sampled before the exits below, so a position opened at this bar's
            // open and stopped out on it still counts.
            let marked_equity = compute_portfolio_equity(cash, &states, bar);
            if marked_equity > 0.0 {
                for &sym in &active_symbols {
                    let state = symbol_state_mut(&mut states, sym)?;
                    if let Some(pos) = state.position.as_ref() {
                        let close = state.candles[state.ts_index[&bar]].close;
                        let leverage = pos.quantity * close / marked_equity;
                        state.sym_max_leverage = state.sym_max_leverage.max(leverage);
                    }
                }
            }

            // Process auto-exits (SL/TP/trailing) and execute on the current bar at the
            // fill price embedded in the signal (stop/TP level with gap guard).
            let mut exited_this_bar: HashSet<String> = HashSet::new();
            for (sym, exit_signal) in auto_exits {
                let state = symbol_state_mut(&mut states, &sym)?;
                let fill_price = exit_signal.price;
                if execute_forced_exit(
                    &self.config.base,
                    state,
                    &mut cash,
                    timestamp,
                    fill_price,
                    exit_signal,
                ) {
                    exited_this_bar.insert(sym);
                }
            }

            // Account-level maintenance check, after the stops so an intrabar
            // stop on the same bar outranks the liquidation. Positions close
            // at the bar's close, largest exposure first, until equity covers
            // the requirement. Only a symbol with a bar here can close, else the
            // liquidation waits. An unlevered long-only book is never checked.
            // A symbol whose close is not finite and positive is marked at its
            // last valid close.
            if margin_enabled {
                loop {
                    let mut equity = cash;
                    let mut gross_total = 0.0;
                    let mut any_short = false;
                    let mut largest: Option<(String, f64, f64)> = None;
                    for (sym, s) in &states {
                        if let Some(pos) = s.position.as_ref()
                            && let Some(close) = last_valid_close(s, bar)
                        {
                            equity += pos.current_value(close) + pos.unreinvested_dividends;
                            let gross = pos.quantity * close;
                            gross_total += gross;
                            any_short |= pos.is_short();
                            let replace = s.ts_index.contains_key(&timestamp)
                                && match &largest {
                                    Some((lsym, lgross, _)) => {
                                        gross > *lgross || (gross == *lgross && sym < lsym)
                                    }
                                    None => true,
                                };
                            if replace {
                                largest = Some((sym.clone(), gross, close));
                            }
                        }
                    }
                    let checked = self.config.base.max_leverage > 1.0 || any_short;
                    if !checked
                        || gross_total <= 0.0
                        || equity >= self.config.base.maintenance_margin_rate * gross_total
                    {
                        break;
                    }
                    let Some((sym, _, close)) = largest else {
                        break;
                    };
                    let exit_signal = Signal::exit(timestamp, close)
                        .with_reason("Margin call: equity below maintenance margin requirement");
                    let state = symbol_state_mut(&mut states, &sym)?;
                    execute_forced_exit(
                        &self.config.base,
                        state,
                        &mut cash,
                        timestamp,
                        close,
                        exit_signal,
                    );
                    exited_this_bar.insert(sym);
                }
            }

            // --- Record equity at this bar's close, before next-open fills -----
            let portfolio_equity = compute_portfolio_equity(cash, &states, bar);

            if portfolio_equity > portfolio_peak {
                portfolio_peak = portfolio_equity;
            }
            let drawdown = if portfolio_peak > 0.0 {
                (portfolio_peak - portfolio_equity) / portfolio_peak
            } else {
                0.0
            };

            portfolio_equity_curve.push(EquityPoint {
                timestamp,
                equity: portfolio_equity,
                drawdown,
            });

            // Record per-symbol equity curves for symbols active this bar
            for &sym in &active_symbols {
                let state = symbol_state_mut(&mut states, sym)?;
                let candle_idx = state.ts_index[&bar];
                let close = state.candles[candle_idx].close;
                let unrealized = state
                    .position
                    .as_ref()
                    .map(|pos| pos.unrealized_pnl(close))
                    .unwrap_or(0.0);
                let sym_equity = state.sym_initial_capital + state.realized_pnl + unrealized;
                if sym_equity > state.sym_peak {
                    state.sym_peak = sym_equity;
                }
                let sym_drawdown = if state.sym_peak > 0.0 {
                    (state.sym_peak - sym_equity) / state.sym_peak
                } else {
                    0.0
                };
                state.equity_curve.push(EquityPoint {
                    timestamp,
                    equity: sym_equity,
                    drawdown: sym_drawdown,
                });
            }

            // Record allocation snapshot
            let position_values: IndexMap<String, f64> = symbol_data
                .iter()
                .filter_map(|data| {
                    let s = states.get(&data.symbol)?;
                    let pos = s.position.as_ref()?;
                    let close = close_at_or_before(s, bar)?;
                    Some((
                        data.symbol.clone(),
                        pos.current_value(close) + pos.unreinvested_dividends,
                    ))
                })
                .collect();

            allocation_history.push(AllocationSnapshot {
                timestamp,
                cash,
                positions: position_values,
            });

            // Positions are now the ones held through this bar's close, before
            // any signal below queues a fill at the next open.
            for &sym in &active_symbols {
                let state = symbol_state_mut(&mut states, sym)?;
                if let Some(ex_bar) = state.candles.get(state.ts_index[&bar] + 1) {
                    credit_dividends(
                        &mut state.position,
                        ex_bar,
                        &state.dividends,
                        &mut state.div_idx,
                        self.config.base.reinvest_dividends,
                    );
                }
            }

            // --- Step 2: strategy signals queue to fill at each symbol's next open
            dispatch_bar_signals(
                &self.config,
                &mut states,
                &active_symbols,
                &exited_this_bar,
                bar,
                cash,
                &mut queued,
            )?;
            prev_bar = Some(bar);
        }

        // A symbol whose series ended before its order could fill.
        for order in queued {
            record_unfilled(&mut states, order)?;
        }

        // ── Close any remaining open positions at end ──────────────────────────
        if self.config.base.close_at_end {
            for state in states.values_mut() {
                if let Some(pos) = state.position.take() {
                    let last_candle = state.candles.last().ok_or_else(|| {
                        BacktestError::position("open position on a symbol without candles")
                    })?;
                    let exit_price_slipped = self
                        .config
                        .base
                        .apply_exit_slippage(last_candle.close, pos.is_long());
                    let exit_price = self
                        .config
                        .base
                        .apply_exit_spread(exit_price_slipped, pos.is_long());
                    let exit_comm = self
                        .config
                        .base
                        .calculate_commission(pos.quantity, exit_price);
                    let exit_tax = self
                        .config
                        .base
                        .calculate_transaction_tax(exit_price * pos.quantity, !pos.is_long());
                    let exit_signal = Signal::exit(last_candle.timestamp, last_candle.close)
                        .with_reason("End of backtest");
                    let trade = pos.close_with_tax(
                        last_candle.timestamp,
                        exit_price,
                        exit_comm,
                        exit_tax,
                        exit_signal,
                    );
                    if trade.is_long() {
                        cash += trade.exit_value() - exit_comm + trade.unreinvested_dividends;
                    } else {
                        cash -= trade.exit_value() + exit_comm + exit_tax
                            - trade.unreinvested_dividends;
                    }
                    state.realized_pnl += trade.pnl;
                    state.trades.push(trade);
                    state.hwm = None;
                    state.extremes = None;

                    let sym_equity = state.sym_initial_capital + state.realized_pnl;
                    sync_terminal_equity_point(
                        &mut state.equity_curve,
                        last_candle.timestamp,
                        sym_equity,
                    );
                }
            }
        }

        // ── Final equity ───────────────────────────────────────────────────────
        let final_equity: f64 = cash
            + states
                .values()
                .map(|s| {
                    s.position
                        .as_ref()
                        .zip(s.candles.last())
                        .map(|(pos, c)| pos.current_value(c.close) + pos.unreinvested_dividends)
                        .unwrap_or(0.0)
                })
                .sum::<f64>();

        if let Some(&(last_ts, _)) = master_timeline.last() {
            sync_terminal_equity_point(&mut portfolio_equity_curve, last_ts, final_equity);
        }

        Ok(build_portfolio_result(
            &self.config,
            states,
            symbol_data,
            portfolio_equity_curve,
            allocation_history,
            initial_capital,
            final_equity,
        ))
    }
}

/// Reject symbol data the run cannot simulate as given: a repeated symbol, an
/// empty or unsorted series, or custom weights that fund none of the symbols.
fn validate_symbol_data(config: &PortfolioConfig, symbol_data: &[SymbolData]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for data in symbol_data {
        if !seen.insert(data.symbol.as_str()) {
            return Err(BacktestError::invalid_param(
                "symbol_data",
                format!("duplicate symbol '{}'", data.symbol),
            ));
        }
        if data.candles.is_empty() {
            return Err(BacktestError::invalid_param(
                "candles",
                format!("no candles for '{}'", data.symbol),
            ));
        }
        validate_series_order(&data.candles, &data.dividends)?;
        if let Some(bars_per_year) = data.bars_per_year
            && !(bars_per_year.is_finite() && bars_per_year > 0.0)
        {
            return Err(BacktestError::invalid_param(
                "bars_per_year",
                format!("must be finite and positive for '{}'", data.symbol),
            ));
        }
    }
    if let AllocationMode::CustomWeights(weights) = &config.allocation
        && !seen
            .iter()
            .any(|sym| weights.get(*sym).is_some_and(|&w| w > 0.0))
    {
        return Err(BacktestError::invalid_param(
            "rebalance",
            "custom weights give no symbol in symbol_data a positive weight",
        ));
    }
    Ok(())
}

mod entries;
mod exits;
mod report;
mod signals;
mod state;

use self::entries::open_pending_entries;
use self::exits::execute_forced_exit;
use self::report::{build_portfolio_result, sync_terminal_equity_point};
use self::signals::{QueuedOrder, dispatch_bar_signals, fill_order, record_unfilled};
use self::state::{
    BarKey, SymbolState, close_at_or_before, compute_portfolio_equity, last_valid_close,
    symbol_state_mut,
};
use crate::engine::check_sl_tp;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_margin;
