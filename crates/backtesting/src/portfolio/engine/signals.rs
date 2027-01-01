//! Per-bar strategy evaluation and signal dispatch (Step 2).

use std::collections::{BTreeMap, HashSet};

use crate::error::{BacktestError, Result};
use crate::result::SignalRecord;
use crate::signal::{OrderType, Signal, SignalDirection};
use crate::strategy::{Strategy, StrategyContext};

use super::super::config::PortfolioConfig;
use super::state::{
    BarKey, SymbolState, compute_buying_power, compute_portfolio_equity, symbol_state_mut,
};

/// A signal waiting for its symbol's next bar, where it fills at the open.
///
/// It fills when that bar comes up on the portfolio timeline, not when the
/// signal fires: on a mixed calendar other symbols trade in between, and
/// until then the account must not hold the fill's cash or position.
pub(super) struct QueuedOrder<'a> {
    pub(super) symbol: &'a str,
    pub(super) signal: Signal,
    /// The bar the signal fired on; the order fills at the open of the next.
    pub(super) signal_bar: BarKey,
    /// Portfolio equity at the signal bar's close, which sizes a scale-in.
    pub(super) portfolio_equity: f64,
}

impl QueuedOrder<'_> {
    pub(super) fn is_entry(&self) -> bool {
        matches!(
            self.signal.direction,
            SignalDirection::Long | SignalDirection::Short
        )
    }
}

pub(super) fn record(signal: Signal, price: f64, executed: bool) -> SignalRecord {
    SignalRecord {
        timestamp: signal.timestamp,
        price,
        direction: signal.direction,
        strength: signal.strength.value(),
        reason: signal.reason,
        executed,
        tags: signal.tags,
    }
}

/// Record a queued order whose symbol has no bar left to fill it on.
pub(super) fn record_unfilled<S: Strategy>(
    states: &mut BTreeMap<String, SymbolState<'_, S>>,
    order: QueuedOrder<'_>,
) -> Result<()> {
    let price = order.signal.price;
    symbol_state_mut(states, order.symbol)?
        .signals
        .push(record(order.signal, price, false));
    Ok(())
}

/// Run the symbol's strategy on one bar and return the signal to queue. A
/// `follow` run re-evaluates the bar flat after a signal that closes the
/// position, and like the single-symbol engine logs no signal below
/// `min_signal_strength`.
fn evaluate<S: Strategy>(
    config: &PortfolioConfig,
    sym: &str,
    state: &mut SymbolState<'_, S>,
    candle_idx: usize,
    follow: bool,
    portfolio_equity: f64,
) -> Result<Option<Signal>> {
    let held = !follow && state.position.is_some();
    let position = state.position.as_ref().filter(|_| held);
    let ctx = StrategyContext {
        candles: &state.candles[..=candle_idx],
        index: candle_idx,
        position,
        equity: portfolio_equity,
        indicators: state.indicators,
        slots: &state.slots,
        extremes: position.and(state.extremes.as_ref()),
        indicator_index: None,
    };

    let outcome = state.strategy.on_candle(&ctx);
    if outcome.as_ref().is_ok_and(Signal::is_hold) {
        return Ok(None);
    }
    let signal = outcome?;
    if signal.is_entry() && signal.order_type != OrderType::Market {
        return Err(BacktestError::invalid_param(
            "order_type",
            format!(
                "{sym}: the portfolio engine fills entries at the next open and does not support limit or stop orders"
            ),
        ));
    }
    if signal.strength.value() < config.base.min_signal_strength {
        if !follow {
            let price = signal.price;
            state.signals.push(record(signal, price, false));
        }
        return Ok(None);
    }

    // An exit without a position has nothing to close: log it unexecuted.
    if signal.direction == SignalDirection::Exit && !held {
        let price = signal.price;
        state.signals.push(record(signal, price, false));
        return Ok(None);
    }
    Ok(Some(signal))
}

/// Evaluate each active strategy on the current bar. Every signal to act on
/// is pushed onto `orders` as a [`QueuedOrder`] that fills at the symbol's
/// next open. A signal that closes a position also re-runs the strategy flat on
/// the same bar, so a reversal keeps its entry.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_bar_signals<'a, S: Strategy>(
    config: &PortfolioConfig,
    states: &mut BTreeMap<String, SymbolState<'_, S>>,
    active_symbols: &[&'a String],
    exited_this_bar: &HashSet<String>,
    bar: BarKey,
    cash: f64,
    orders: &mut Vec<QueuedOrder<'a>>,
) -> Result<()> {
    // --- Step 2: Collect strategy signals --------------------------------

    for &sym in active_symbols {
        // Skip symbols that already auto-exited this bar
        if exited_this_bar.contains(sym) {
            continue;
        }

        // Scope the mutable borrow to extract candle_idx; `continue` propagates
        // to the enclosing `for` loop even from inside a plain block.
        let candle_idx = {
            let state = symbol_state_mut(states, sym)?;
            let idx = state.ts_index[&bar];
            if idx < state.warmup.saturating_sub(1) {
                continue;
            }
            idx
        }; // mutable borrow on `states` released here

        // Compute portfolio equity with an immutable borrow (no conflict now)
        let portfolio_equity = compute_portfolio_equity(cash, states, bar);

        // Re-acquire the mutable borrow for strategy evaluation and signal dispatch
        let state = symbol_state_mut(states, sym)?;

        let held = state.position.is_some();
        let Some(signal) = evaluate(config, sym, state, candle_idx, false, portfolio_equity)?
        else {
            continue;
        };
        let closes = match signal.direction {
            SignalDirection::Exit => true,
            SignalDirection::ScaleOut => signal.scale_fraction.is_some_and(|f| f >= 1.0),
            _ => false,
        };
        // An exit on the last bar never fills, so there is nothing to reverse.
        let follow = if closes && held && candle_idx + 1 < state.candles.len() {
            evaluate(config, sym, state, candle_idx, true, portfolio_equity)?
        } else {
            None
        };
        orders.extend(
            [Some(signal), follow]
                .into_iter()
                .flatten()
                .map(|signal| QueuedOrder {
                    symbol: sym,
                    signal,
                    signal_bar: bar,
                    portfolio_equity,
                }),
        );
    }

    Ok(())
}

/// Fill a queued exit or scale order at the open of its symbol's bar that
/// follows the signal, the bar now on the timeline.
///
/// A scale-in is checked against the buying power marked at `marks_bar`, the
/// last close, with the cash left after every fill before it on this bar.
pub(super) fn fill_order<S: Strategy>(
    config: &PortfolioConfig,
    states: &mut BTreeMap<String, SymbolState<'_, S>>,
    order: QueuedOrder<'_>,
    marks_bar: BarKey,
    cash: &mut f64,
) -> Result<()> {
    let QueuedOrder {
        symbol,
        signal,
        signal_bar,
        portfolio_equity,
    } = order;
    let buying_power = if signal.direction == SignalDirection::ScaleIn {
        compute_buying_power(*cash, states, marks_bar, config.base.max_leverage)
    } else {
        0.0
    };
    let state = symbol_state_mut(states, symbol)?;
    let candle_idx = state.ts_index[&signal_bar];
    let fill_candle = state.candles.get(candle_idx + 1).cloned();

    match signal.direction {
        SignalDirection::Exit => {
            // A margin call while the order waited may have closed it already.
            let (Some(pos), Some(fill_candle)) = (state.position.take(), fill_candle) else {
                let price = signal.price;
                state.signals.push(record(signal, price, false));
                return Ok(());
            };
            let exit_price_slipped = config
                .base
                .apply_exit_slippage(fill_candle.open, pos.is_long());
            let exit_price = config
                .base
                .apply_exit_spread(exit_price_slipped, pos.is_long());
            let exit_comm = config.base.calculate_commission(pos.quantity, exit_price);
            let exit_tax = config
                .base
                .calculate_transaction_tax(exit_price * pos.quantity, !pos.is_long());
            let trade = pos.close_with_tax(
                fill_candle.timestamp,
                exit_price,
                exit_comm,
                exit_tax,
                signal.clone(),
            );
            if trade.is_long() {
                *cash += trade.exit_value() - exit_comm + trade.unreinvested_dividends;
            } else {
                *cash -= trade.exit_value() + exit_comm + exit_tax - trade.unreinvested_dividends;
            }
            state.realized_pnl += trade.pnl;
            state.trades.push(trade);
            state.hwm = None;
            state.extremes = None;
            let price = signal.price;
            state.signals.push(record(signal, price, true));
        }
        SignalDirection::ScaleIn => {
            let fraction = signal.scale_fraction.unwrap_or(0.0).clamp(0.0, 1.0);
            let executed = fraction > 0.0
                && state
                    .position
                    .as_mut()
                    .zip(fill_candle.as_ref())
                    .is_some_and(|(pos, fill_candle)| {
                        let is_long = pos.is_long();
                        let fill_price = config.base.apply_entry_spread(
                            config.base.apply_entry_slippage(fill_candle.open, is_long),
                            is_long,
                        );
                        if fill_price <= 0.0 {
                            return false;
                        }
                        let symbol_cap = config
                            .max_symbol_fraction
                            .map_or(f64::MAX, |f| config.base.initial_capital * f);
                        let add_value = (portfolio_equity * fraction)
                            .min(symbol_cap - pos.quantity * fill_price);
                        let add_qty = add_value / fill_price;
                        let commission = config.base.calculate_commission(add_qty, fill_price);
                        let entry_tax = config.base.calculate_transaction_tax(add_value, is_long);
                        // Both directions consume buying power by
                        // the added notional plus costs.
                        let total_cost = add_value + commission + entry_tax;
                        if add_qty <= 0.0 || total_cost > buying_power {
                            return false;
                        }
                        if is_long {
                            *cash -= add_value + commission + entry_tax;
                        } else {
                            *cash += add_value - commission;
                        }
                        pos.scale_in(fill_price, add_qty, commission, entry_tax);
                        true
                    });
            let price = signal.price;
            state.signals.push(record(signal, price, executed));
        }
        SignalDirection::ScaleOut => {
            let fraction = signal.scale_fraction.unwrap_or(0.0).clamp(0.0, 1.0);
            let executed = match (fraction > 0.0, fill_candle) {
                (true, Some(fill_candle)) => match state.position.take() {
                    Some(mut pos) => {
                        let is_long = pos.is_long();
                        let exit_price = config.base.apply_exit_spread(
                            config.base.apply_exit_slippage(fill_candle.open, is_long),
                            is_long,
                        );
                        let qty_to_close = if fraction >= 1.0 {
                            pos.quantity
                        } else {
                            pos.quantity * fraction
                        };
                        let commission = config.base.calculate_commission(qty_to_close, exit_price);
                        let exit_tax = config
                            .base
                            .calculate_transaction_tax(exit_price * qty_to_close, !is_long);
                        let trade = if fraction >= 1.0 {
                            state.hwm = None;
                            state.extremes = None;
                            pos.close_with_tax(
                                fill_candle.timestamp,
                                exit_price,
                                commission,
                                exit_tax,
                                signal.clone(),
                            )
                        } else {
                            let trade = pos.close_fraction(
                                fraction,
                                fill_candle.timestamp,
                                exit_price,
                                commission,
                                exit_tax,
                                signal.clone(),
                            );
                            state.position = Some(pos);
                            trade
                        };
                        if trade.is_long() {
                            *cash += trade.exit_value() - commission + trade.unreinvested_dividends;
                        } else {
                            *cash -= trade.exit_value() + commission + exit_tax
                                - trade.unreinvested_dividends;
                        }
                        state.realized_pnl += trade.pnl;
                        state.trades.push(trade);
                        true
                    }
                    None => false,
                },
                _ => false,
            };
            let price = signal.price;
            state.signals.push(record(signal, price, executed));
        }
        SignalDirection::Long | SignalDirection::Short | SignalDirection::Hold => {}
    }
    Ok(())
}
