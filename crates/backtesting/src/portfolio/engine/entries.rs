//! Priority-ordered entry fills (Step 3).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::engine::{BacktestEngine, within_buying_power};
use crate::error::Result;
use crate::position::{Position, PositionSide};
use crate::result::SignalRecord;
use crate::signal::SignalDirection;
use crate::strategy::Strategy;

use super::super::config::PortfolioConfig;
use super::signals::{QueuedOrder, record};
use super::state::{SymbolState, compute_buying_power, symbol_state, symbol_state_mut};

/// Open entries due on the current bar strongest-first against the shared
/// buying power, marked at `marks_ts`, the last bar closed before this one.
#[allow(clippy::too_many_arguments)]
pub(super) fn open_pending_entries<S: Strategy>(
    config: &PortfolioConfig,
    helper_engine: &BacktestEngine,
    states: &mut BTreeMap<String, SymbolState<'_, S>>,
    pending_entries: &mut Vec<QueuedOrder<'_>>,
    marks_ts: i64,
    initial_capital: f64,
    n_symbols: usize,
    cash: &mut f64,
) -> Result<()> {
    // --- Step 3: Open entry positions (highest strength first) ----------
    // Sort: strength desc, then symbol asc for determinism
    pending_entries.sort_by(|a, b| {
        b.signal
            .strength
            .value()
            .partial_cmp(&a.signal.strength.value())
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.symbol.cmp(b.symbol))
    });

    let open_positions_count: usize = states.values().filter(|s| s.position.is_some()).count();
    let mut positions_open = open_positions_count;

    for QueuedOrder {
        symbol: sym,
        signal,
        signal_ts,
        ..
    } in pending_entries.drain(..)
    {
        // ── Read phase ──────────────────────────────────────────────────
        // Scope the immutable borrow so it ends before the mutable write
        // phase. All values needed downstream are moved into owned bindings.
        //
        // Capture next bar's open to fill at next-bar open, avoiding
        // same-bar close-fill bias (mirrors single-symbol engine).
        let (has_position, signal_price, fill_open, fill_ts) = {
            let state = symbol_state(states, sym)?;
            let idx = state.ts_index[&signal_ts];
            let signal_price = state.candles[idx].close;
            let next = state.candles.get(idx + 1).map(|c| (c.open, c.timestamp));
            (
                state.position.is_some(),
                signal_price,
                next.map(|(o, _)| o),
                next.map(|(_, t)| t),
            )
        }; // immutable borrow on `states` ends here

        if has_position {
            let price = signal.price;
            symbol_state_mut(states, sym)?
                .signals
                .push(record(signal, price, false));
            continue;
        }

        // No next bar: signal unexecuted (last candle in series).
        let (Some(fill_open), Some(fill_ts)) = (fill_open, fill_ts) else {
            symbol_state_mut(states, sym)?.signals.push(SignalRecord {
                timestamp: signal.timestamp,
                price: signal.price,
                direction: signal.direction,
                strength: signal.strength.value(),
                reason: signal.reason,
                executed: false,
                tags: signal.tags,
            });
            continue;
        };

        // Capacity check: safe to mutate now that the immutable borrow is gone
        if let Some(max) = config.max_total_positions
            && positions_open >= max
        {
            symbol_state_mut(states, sym)?.signals.push(SignalRecord {
                timestamp: signal.timestamp,
                price: signal.price,
                direction: signal.direction,
                strength: signal.strength.value(),
                reason: signal.reason,
                executed: false,
                tags: signal.tags,
            });
            continue;
        }

        if signal.direction == SignalDirection::Short && !config.base.allow_short {
            symbol_state_mut(states, sym)?.signals.push(SignalRecord {
                timestamp: signal.timestamp,
                price: signal.price,
                direction: signal.direction,
                strength: signal.strength.value(),
                reason: signal.reason,
                executed: false,
                tags: signal.tags,
            });
            continue;
        }

        let is_long = signal.direction == SignalDirection::Long;
        let entry_price_slipped = config.base.apply_entry_slippage(fill_open, is_long);
        // Spread is applied after slippage so that entry_price already
        // embeds the half-spread cost; no extra spread term is needed in
        // the denominator below.
        let entry_price = config.base.apply_entry_spread(entry_price_slipped, is_long);

        // The active sizing scheme's fraction for this entry, from the
        // symbol's own series and closed trades as of the signal bar.
        let fraction = {
            let state = symbol_state(states, sym)?;
            let idx = state.ts_index[&signal_ts];
            let ctx = helper_engine.build_sizing_context(idx, &state.sizing_series, &state.trades);
            config.base.sizing_fraction(entry_price, &ctx)
        };

        let buying_power = compute_buying_power(*cash, states, marks_ts, config.base.max_leverage);
        let target_capital =
            config.allocation_target(sym, buying_power, initial_capital, n_symbols, fraction);

        if target_capital <= 0.0 {
            symbol_state_mut(states, sym)?.signals.push(SignalRecord {
                timestamp: signal.timestamp,
                price: signal.price,
                direction: signal.direction,
                strength: signal.strength.value(),
                reason: signal.reason,
                executed: false,
                tags: signal.tags,
            });
            continue;
        }

        // Compute a target quantity that is guaranteed to fit within
        // `target_capital` after all entry-side frictions are paid.
        //
        // Entry-side frictions:
        //   • flat commission: reserved upfront from effective_target
        //   • % commission: folded into denominator (entry only; exit
        //                        commission is paid from close proceeds)
        //   • half spread: already embedded in entry_price above
        //   • transaction tax: buy orders only (long entries); folded
        //                        into denominator because it scales with
        //                        quantity and cannot be subtracted upfront
        //
        // commission_fn replaces both commission terms and is fitted by
        // shrinking the quantity instead.
        let tax_friction = if is_long {
            config.base.transaction_tax_rate
        } else {
            0.0
        };
        let quantity = if config.base.commission_fn.is_some() {
            let unit_cost = entry_price * (1.0 + tax_friction);
            config
                .base
                .fit_to_commission(target_capital, unit_cost, entry_price, 1.0)
        } else {
            let effective_target = (target_capital - config.base.commission).max(0.0);
            effective_target / (entry_price * (1.0 + config.base.commission_rate + tax_friction))
        };
        let entry_comm = config.base.calculate_commission(quantity, entry_price);
        let entry_tax = config
            .base
            .calculate_transaction_tax(entry_price * quantity, is_long);
        let entry_cost = entry_price * quantity + entry_comm + entry_tax;

        // A short consumes buying power by its notional just like a
        // long, even though it credits cash instead of debiting it.
        if quantity <= 0.0 || !within_buying_power(entry_cost, buying_power) {
            symbol_state_mut(states, sym)?.signals.push(SignalRecord {
                timestamp: signal.timestamp,
                price: signal.price,
                direction: signal.direction,
                strength: signal.strength.value(),
                reason: signal.reason,
                executed: false,
                tags: signal.tags,
            });
            continue;
        }

        // ── Write phase: all immutable borrows of `states` are gone ────
        if is_long {
            *cash -= entry_cost;
        } else {
            *cash += entry_price * quantity - entry_comm;
        }
        let side = if is_long {
            PositionSide::Long
        } else {
            PositionSide::Short
        };

        let state = symbol_state_mut(states, sym)?;
        state.position = Some(Position::new_with_tax(
            side,
            fill_ts,
            entry_price,
            quantity,
            entry_comm,
            entry_tax,
            signal.clone(),
        ));
        state.hwm = Some(entry_price);
        state.extremes = None;
        state.signals.push(SignalRecord {
            timestamp: signal.timestamp,
            price: signal_price,
            direction: signal.direction,
            strength: signal.strength.value(),
            reason: signal.reason,
            executed: true,
            tags: signal.tags,
        });
        positions_open += 1;
    }
    Ok(())
}
