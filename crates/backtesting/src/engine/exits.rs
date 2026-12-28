use crate::config::BacktestConfig;
use crate::position::Position;
use crate::signal::{OrderType, Signal};
use crate::strategy::PositionExtremes;
use finance_query_types::Candle;

// The `#[inline]` markers below are load-bearing: `simulate`'s per-candle loop
// lives in a sibling module and `[profile.bench]` builds without LTO.

/// Check if stop-loss, take-profit, or trailing stop should trigger intrabar.
///
/// Uses `candle.low` / `candle.high` to detect breaches that occur during the
/// bar, not just at the close.  Returns an exit [`Signal`] whose `price` field
/// is the computed fill price: the level itself, or the open when the bar
/// opens through the level.
///
/// `hwm` is the intrabar high-water mark for longs (`candle.high` is
/// incorporated each bar) or the low-water mark for shorts.
///
/// When several levels trigger on one bar, priority follows the rule
/// documented on [`BacktestEngine`].
///
/// [`BacktestEngine`]: super::BacktestEngine
#[inline]
pub(crate) fn check_sl_tp(
    position: &Position,
    candle: &Candle,
    hwm: Option<f64>,
    config: &BacktestConfig,
) -> Option<Signal> {
    // Per-trade bracket overrides take precedence over config-level defaults.
    let sl_rate = position.bracket_stop_loss_rate.or(config.stop_loss_rate);
    let tp_rate = position
        .bracket_take_profit_rate
        .or(config.take_profit_rate);
    let trail_rate = position
        .bracket_trailing_stop_rate
        .or(config.trailing_stop_rate);

    let tp_price = tp_rate.map(|tp_rate| {
        if position.is_long() {
            position.entry_price * (1.0 + tp_rate)
        } else {
            position.entry_price * (1.0 - tp_rate)
        }
    });
    if let Some(tp_price) = tp_price {
        let opened_through = if position.is_long() {
            candle.open >= tp_price
        } else {
            candle.open <= tp_price
        };
        if opened_through {
            return Some(take_profit_exit(position, candle, candle.open, tp_price));
        }
    }

    // Trailing level from the water mark through the prior bar; this bar's own
    // high/low can't arm and fire its own trail.
    let trail_stop = trail_rate.zip(hwm).and_then(|(trail_rate, extreme)| {
        (extreme > 0.0).then(|| {
            let level = if position.is_long() {
                extreme * (1.0 - trail_rate)
            } else {
                extreme * (1.0 + trail_rate)
            };
            (extreme, level)
        })
    });

    let stop_price = sl_rate.map(|sl_rate| {
        if position.is_long() {
            position.entry_price * (1.0 - sl_rate)
        } else {
            position.entry_price * (1.0 + sl_rate)
        }
    });

    // A trail is a stop: the tighter of the two levels is the only one that fills.
    let trail_stop = trail_stop.filter(|&(_, level)| {
        stop_price.is_none_or(|stop_price| {
            if position.is_long() {
                level > stop_price
            } else {
                level < stop_price
            }
        })
    });
    let stop = match trail_stop {
        Some((extreme, level)) => Some((level, Some(extreme))),
        None => stop_price.map(|level| (level, None)),
    };

    // Stop: intrabar breach via low (long) or high (short)
    if let Some((level, extreme)) = stop {
        let triggered = if position.is_long() {
            candle.low <= level
        } else {
            candle.high >= level
        };
        if triggered {
            // if the bar already opened through the stop level, fill
            // at the open (slippage/gap) rather than the stop price.
            let fill_price = if position.is_long() {
                candle.open.min(level)
            } else {
                candle.open.max(level)
            };
            if let Some(extreme) = extreme {
                return Some(trailing_exit(position, candle, extreme, fill_price));
            }
            let unrealized_return = position.unrealized_return(fill_price);
            return Some(
                Signal::exit(candle.timestamp, fill_price).with_reason(format!(
                    "Stop-loss triggered ({:.1}%)",
                    unrealized_return * 100.0
                )),
            );
        }
    }

    // Take-profit: intrabar breach via high (long) or low (short)
    if let Some(tp_price) = tp_price {
        let triggered = if position.is_long() {
            candle.high >= tp_price
        } else {
            candle.low <= tp_price
        };
        if triggered {
            return Some(take_profit_exit(position, candle, tp_price, tp_price));
        }
    }

    None
}

/// The part of a pending entry's fill bar that trades after the fill, as the
/// candle [`check_sl_tp`] tests on that bar with the water mark at the entry.
///
/// A fill at the open leaves the whole bar after it. A limit fills on the way
/// against the position, so the bar's favourable extreme may come before the
/// fill and is cut to the fill price or the close, which always follows the
/// fill: the target is tested only against the close. A stop entry
/// fills on the way toward the target, so a target the bar reaches trades
/// after the fill, while the adverse extreme may come either side of it and is
/// assumed to follow: the stop-loss fills first.
pub(crate) fn post_fill_bar(order_type: &OrderType, fill_price: f64, candle: &Candle) -> Candle {
    let mut bar = candle.clone();
    bar.open = fill_price;
    if fill_price == candle.open {
        return bar;
    }
    match order_type {
        OrderType::BuyLimit { .. } => bar.high = fill_price.max(candle.close),
        OrderType::SellLimit { .. } => bar.low = fill_price.min(candle.close),
        // Cutting the adverse extreme to the fill price here skips the stop-loss
        // a stop entry's fill bar may have reached before the fill.
        OrderType::BuyStop { .. }
        | OrderType::SellStop { .. }
        | OrderType::BuyStopLimit { .. }
        | OrderType::Market => {}
    }
    bar
}

/// The part of `pos`'s entry bar `candle` that trades after the fill, as
/// [`post_fill_bar`] cuts it.
pub(crate) fn post_entry_bar(pos: &Position, candle: &Candle) -> Candle {
    let order = match &pos.entry_signal.order_type {
        // A stop-limit that cannot fill on its entry bar was resting as its limit.
        OrderType::BuyStopLimit { limit_price, .. }
            if pos.entry_signal.order_type.try_fill(candle).is_none() =>
        {
            OrderType::BuyLimit {
                limit_price: *limit_price,
            }
        }
        order => order.clone(),
    };
    let Some(fill_price) = order.try_fill(candle) else {
        return candle.clone();
    };
    post_fill_bar(&order, fill_price, candle)
}

/// Exit at `fill_price` for a trailing stop whose water mark is `extreme`.
fn trailing_exit(position: &Position, candle: &Candle, extreme: f64, fill_price: f64) -> Signal {
    let adverse_move_rate = if position.is_long() {
        (extreme - fill_price) / extreme
    } else {
        (fill_price - extreme) / extreme
    };
    Signal::exit(candle.timestamp, fill_price).with_reason(format!(
        "Trailing stop triggered ({:.1}% adverse move)",
        adverse_move_rate * 100.0
    ))
}

/// A take-profit is a limit order at `tp_price`, so costs never fill it worse.
fn take_profit_exit(
    position: &Position,
    candle: &Candle,
    fill_price: f64,
    tp_price: f64,
) -> Signal {
    let order_type = if position.is_long() {
        OrderType::SellLimit {
            limit_price: tp_price,
        }
    } else {
        OrderType::BuyLimit {
            limit_price: tp_price,
        }
    };
    Signal {
        order_type,
        ..Signal::exit(candle.timestamp, fill_price).with_reason(format!(
            "Take-profit triggered ({:.1}%)",
            position.unrealized_return(fill_price) * 100.0
        ))
    }
}

// ── Shared helpers ─────────────────────────────────────────────────────────────

/// Update the trailing-stop high-water mark (peak for longs, trough for shorts).
///
/// Uses the candle's intrabar extreme (`high` for longs, `low` for shorts) so
/// that the trailing stop correctly reflects the best price reached during the bar,
/// not just the close.
///
/// Cleared to `None` when no position is open so it resets on next entry.
/// Also used by the portfolio engine.
/// Fold `candle` into the running extremes for the open position.
///
/// Cleared to `None` when no position is open so it resets on the next entry,
/// the same lifecycle as [`update_trailing_hwm`], which tracks the single value
/// the intrabar stop needs while this tracks the four the trailing conditions do.
#[inline]
pub(crate) fn update_position_extremes(
    position: Option<&Position>,
    extremes: &mut Option<PositionExtremes>,
    candle: &Candle,
) {
    if position.is_none() {
        *extremes = None;
        return;
    }
    match extremes {
        Some(e) => e.update(candle),
        None => *extremes = Some(PositionExtremes::new(candle)),
    }
}

#[inline]
pub(crate) fn update_trailing_hwm(
    position: Option<&Position>,
    hwm: &mut Option<f64>,
    candle: &Candle,
) {
    if let Some(pos) = position {
        *hwm = Some(match *hwm {
            None => {
                if pos.is_long() {
                    candle.high
                } else {
                    candle.low
                }
            }
            Some(prev) => {
                if pos.is_long() {
                    prev.max(candle.high)
                } else {
                    prev.min(candle.low) // trough for shorts
                }
            }
        });
    } else {
        *hwm = None;
    }
}

#[cfg(test)]
mod tests {
    use super::super::BacktestEngine;
    use crate::config::{BacktestConfig, BacktestConfigBuilder};
    use crate::engine::fixtures::*;

    fn entry_bar_high(signal: crate::signal::Signal, candle: &finance_query_types::Candle) -> f64 {
        let pos = crate::position::Position::new(
            crate::position::PositionSide::Long,
            candle.timestamp,
            100.0,
            1.0,
            0.0,
            signal,
        );
        super::post_entry_bar(&pos, candle).high
    }

    #[test]
    fn a_stop_limit_that_cannot_fill_on_its_entry_bar_is_cut_as_the_limit_it_rested_as() {
        let bar = make_candle_ohlc(1, 102.0, 108.0, 99.0, 104.0);
        let high = entry_bar_high(
            crate::signal::Signal::buy_stop_limit(0, 100.0, 105.0, 100.0),
            &bar,
        );
        assert_eq!(
            high, 104.0,
            "filled at the limit of 100 on the way down, then closed at 104"
        );
    }

    #[test]
    fn a_stop_limit_filled_on_its_trigger_keeps_the_bar_high() {
        let bar = make_candle_ohlc(1, 102.0, 112.0, 101.0, 108.0);
        let high = entry_bar_high(
            crate::signal::Signal::buy_stop_limit(0, 100.0, 105.0, 110.0),
            &bar,
        );
        assert_eq!(high, 112.0);
    }

    // ── Intrabar stop / take-profit tests ────────────────────────────────────

    fn bracket_exit_price(bar2: finance_query_types::Candle) -> f64 {
        let candles = vec![
            make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
            bar2,
        ];
        let config = BacktestConfig::builder()
            .stop_loss_rate(0.05)
            .take_profit_rate(0.10)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongBar0)
            .unwrap();
        result.trades[0].exit_price
    }

    #[test]
    fn a_bar_opening_through_the_target_fills_the_target_at_the_open() {
        const OPEN: f64 = 112.0;
        let target = 100.0 * (1.0 + 0.10);
        let stop = 100.0 * (1.0 - 0.05);
        let bar = make_candle_ohlc(2, OPEN, 115.0, 90.0, 100.0);
        assert!(OPEN > target && bar.low < stop);
        assert_eq!(bracket_exit_price(bar), OPEN);
    }

    #[test]
    fn a_bar_reaching_both_levels_from_between_them_fills_the_stop() {
        let stop = 100.0 * (1.0 - 0.05);
        let bar = make_candle_ohlc(2, 100.0, 115.0, 90.0, 100.0);
        assert_eq!(bracket_exit_price(bar), stop);
    }

    #[test]
    fn test_intrabar_stop_loss_fills_at_stop_price_not_next_open() {
        // Bar 0: open=100, high=101, low=99, close=100, entry signal fires, filled on bar 1.
        // Bar 1: open=100, high=100, low=100, close=100, entry fills at 100.
        // Bar 2: open=99, high=99, low=90, close=94, low(90) < stop(95); fill at min(open=99, stop=95) = 95.
        // With close-only detection, stop would not trigger here (close=94 > stop=95*... wait)
        // Actually close=94 < 95 so close-only WOULD trigger, but on the NEXT bar's open (bar 3).
        // With intrabar detection, it triggers on bar 2 itself and fills at stop_price=95.
        let candles = vec![
            make_candle_ohlc(0, 100.0, 101.0, 99.0, 100.0), // bar 0: entry signal
            make_candle_ohlc(1, 100.0, 102.0, 99.0, 100.0), // bar 1: entry fill at 100
            make_candle_ohlc(2, 99.0, 99.0, 90.0, 94.0),    // bar 2: low=90 < stop=95 → fill at 95
            make_candle_ohlc(3, 94.0, 95.0, 93.0, 94.0), // bar 3: would be next-bar fill in old code
        ];

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .stop_loss_rate(0.05) // 5% → stop at 100 * 0.95 = 95
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine.run("TEST", &candles, EnterLongBar0).unwrap();

        let sl_trade = result.trades.iter().find(|t| {
            t.exit_signal
                .reason
                .as_ref()
                .map(|r| r.contains("Stop-loss"))
                .unwrap_or(false)
        });
        assert!(sl_trade.is_some(), "expected a stop-loss trade");
        let trade = sl_trade.unwrap();

        // Fill must be at the stop price (95.0), not at bar 3's open (94.0).
        assert!(
            (trade.exit_price - 95.0).abs() < 1e-9,
            "expected exit at stop price 95.0, got {:.6}",
            trade.exit_price
        );
        // Exit must be recorded on bar 2's timestamp, not bar 3.
        assert_eq!(
            trade.exit_timestamp, 2,
            "exit should be on bar 2 (intrabar)"
        );
    }

    #[test]
    fn test_intrabar_stop_loss_gap_down_fills_at_open() {
        // Bar 1: entry at open=100.
        // Bar 2: open=92 (already below stop=95) → gap guard → fill at open=92.
        let candles = vec![
            make_candle_ohlc(0, 100.0, 101.0, 99.0, 100.0), // bar 0: entry signal
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0), // bar 1: entry fill at 100
            make_candle_ohlc(2, 92.0, 92.0, 90.0, 90.0),    // bar 2: gap below stop → fill at 92
        ];

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .stop_loss_rate(0.05) // stop at 95
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine.run("TEST", &candles, EnterLongBar0).unwrap();

        let sl_trade = result
            .trades
            .iter()
            .find(|t| {
                t.exit_signal
                    .reason
                    .as_ref()
                    .map(|r| r.contains("Stop-loss"))
                    .unwrap_or(false)
            })
            .expect("expected a stop-loss trade");

        // Gap-down: open (92) < stop (95) → fill at open.
        assert!(
            (sl_trade.exit_price - 92.0).abs() < 1e-9,
            "expected gap-down fill at 92.0, got {:.6}",
            sl_trade.exit_price
        );
    }

    #[test]
    fn test_intrabar_take_profit_fills_at_tp_price() {
        // Bar 1: entry at 100.
        // Bar 2: high=112 > tp=110 → fill at 110 (not next bar's open).
        let candles = vec![
            make_candle_ohlc(0, 100.0, 101.0, 99.0, 100.0),
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0), // entry fill
            make_candle_ohlc(2, 105.0, 112.0, 104.0, 111.0), // high > tp → fill at 110
            make_candle_ohlc(3, 112.0, 113.0, 111.0, 112.0), // would be next-bar fill in old code
        ];

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .take_profit_rate(0.10) // TP at 100 * 1.10 = 110
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine.run("TEST", &candles, EnterLongBar0).unwrap();

        let tp_trade = result
            .trades
            .iter()
            .find(|t| {
                t.exit_signal
                    .reason
                    .as_ref()
                    .map(|r| r.contains("Take-profit"))
                    .unwrap_or(false)
            })
            .expect("expected a take-profit trade");

        assert!(
            (tp_trade.exit_price - 110.0).abs() < 1e-9,
            "expected TP fill at 110.0, got {:.6}",
            tp_trade.exit_price
        );
        assert_eq!(
            tp_trade.exit_timestamp, 2,
            "exit should be on bar 2 (intrabar)"
        );
    }

    #[test]
    fn a_take_profit_fills_at_its_level_despite_slippage() {
        let candles = vec![
            make_candle_ohlc(0, 100.0, 101.0, 99.0, 100.0),
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(2, 105.0, 112.0, 104.0, 111.0),
        ];
        let config = BacktestConfig::builder()
            .take_profit_rate(0.10)
            .commission_rate(0.0)
            .slippage_rate(0.01)
            .build()
            .unwrap();

        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongBar0)
            .unwrap();

        // Entry slips to 101, so the target is 111.1; a limit sell fills there.
        let trade = &result.trades[0];
        assert!((trade.entry_price - 101.0).abs() < 1e-9);
        assert!(
            (trade.exit_price - 111.1).abs() < 1e-9,
            "{}",
            trade.exit_price
        );
    }

    // ── Per-trade bracket orders ─────────────────────────────────────────────

    // Each bracket type is tested for both Long and Short sides.
    // Long:  SL fires on low breach; TP fires on high breach; trail tracks HWM (peak).
    // Short: SL fires on high breach; TP fires on low breach; trail tracks LWM (trough).

    // ── Long stop-loss ────────────────────────────────────────────────────────

    #[test]
    fn test_per_trade_stop_loss_triggers_when_set() {
        // Bar 0: signal @ 100. Bar 1: fill @ open=100.
        // Bar 2: intrabar low=79.2. 5% stop = $95. low(79.2) <= 95 → stop fires.
        // Gap-down guard: fill = min(open=80, stop=95) = 80.
        let prices = [100.0, 100.0, 80.0, 80.0];
        let mut candles = make_candles(&prices);
        candles[2].low = 79.2;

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
                BracketLongStopLossStrategy { stop_rate: 0.05 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "stop-loss should have closed the position"
        );
        assert!(
            result.trades[0].pnl < 0.0,
            "stop-loss trade should be a loss"
        );
    }

    #[test]
    fn test_per_trade_stop_loss_overrides_config_none() {
        // Config has no stop-loss; per-trade bracket stop of 5% should still fire.
        let prices = [100.0, 100.0, 80.0, 80.0];
        let mut candles = make_candles(&prices);
        candles[2].low = 79.2;

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .close_at_end(false)
            .build()
            .unwrap();

        assert!(
            config.stop_loss_rate.is_none(),
            "config must not have a default stop-loss for this test"
        );

        let engine = BacktestEngine::new(config);
        let result = engine
            .run(
                "TEST",
                &candles,
                BracketLongStopLossStrategy { stop_rate: 0.05 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "per-trade bracket stop should fire even when config stop_loss_rate is None"
        );
    }

    #[test]
    fn test_per_trade_stop_loss_overrides_config_looser() {
        // Config has a loose 20% stop ($80); per-trade bracket stop of 5% ($95) fires first.
        // Bar 2 opens at $97 (above $95) and dips to $93 intrabar (no gap-down), so the
        // fill resolves to min(open=97, stop=95) = $95, proving it's the tighter bracket
        // that fired and not the config's $80 level.
        //
        //   5% stop  = $95 → triggers (low=93 ≤ 95), fill = min(97, 95) = 95
        //   20% stop = $80 → would NOT trigger (low=93 > 80)
        let prices = [100.0, 100.0, 97.0, 97.0];
        let mut candles = make_candles(&prices);
        candles[2].low = 93.0; // below 5% stop=95, above 20% stop=80

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .stop_loss_rate(0.20) // loose config default
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine
            .run(
                "TEST",
                &candles,
                BracketLongStopLossStrategy { stop_rate: 0.05 },
            )
            .unwrap();

        assert!(!result.trades.is_empty());
        let trade = &result.trades[0];
        // Exit at the 5% bracket level ($95), not the 20% config level ($80).
        assert!(
            trade.exit_price > 90.0,
            "expected exit near 5% bracket stop ($95), got {:.2}",
            trade.exit_price
        );
    }

    // ── Short stop-loss ───────────────────────────────────────────────────────

    #[test]
    fn test_per_trade_short_stop_loss_triggers_when_set() {
        // Bar 0: signal short @ 100. Bar 1: fill @ open=100.
        // Bar 2: intrabar high=112.5. 5% stop = $105. high(112.5) >= 105 → stop fires.
        // Gap-up guard: fill = max(open=112, stop=105) = 112.
        let prices = [100.0, 100.0, 112.0, 112.0];
        let mut candles = make_candles(&prices);
        candles[2].high = 112.5;

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine
            .run(
                "TEST",
                &candles,
                BracketShortStopLossStrategy { stop_rate: 0.05 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "short stop-loss should have closed the position"
        );
        assert!(
            result.trades[0].pnl < 0.0,
            "short stop-loss trade should be a loss (price rose against the short)"
        );
    }

    #[test]
    fn test_per_trade_short_stop_loss_overrides_config_none() {
        // Config has no stop-loss; per-trade bracket stop of 5% should still fire for shorts.
        let prices = [100.0, 100.0, 112.0, 112.0];
        let mut candles = make_candles(&prices);
        candles[2].high = 112.5;

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .close_at_end(false)
            .build()
            .unwrap();

        assert!(config.stop_loss_rate.is_none());

        let engine = BacktestEngine::new(config);
        let result = engine
            .run(
                "TEST",
                &candles,
                BracketShortStopLossStrategy { stop_rate: 0.05 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "per-trade bracket stop should fire for shorts even with no config stop-loss"
        );
    }

    #[test]
    fn test_per_trade_short_stop_loss_overrides_config_looser() {
        // Config has a loose 20% stop ($120); per-trade bracket stop of 5% ($105) fires first.
        // Bar 2 opens at $103 (below $105) and rises to $108 intrabar (no gap-up), so
        // the fill resolves to max(open=103, stop=105) = $105, not the config's $120.
        //
        //   5% stop  = $105 → triggers (high=108 ≥ 105), fill = max(103, 105) = 105
        //   20% stop = $120 → would NOT trigger (high=108 < 120)
        let prices = [100.0, 100.0, 103.0, 103.0];
        let mut candles = make_candles(&prices);
        candles[2].high = 108.0; // above 5% stop=105, below 20% stop=120

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .stop_loss_rate(0.20) // loose config default
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine
            .run(
                "TEST",
                &candles,
                BracketShortStopLossStrategy { stop_rate: 0.05 },
            )
            .unwrap();

        assert!(!result.trades.is_empty());
        let trade = &result.trades[0];
        // Exit at the 5% bracket level ($105), not the 20% config level ($120).
        assert!(
            trade.exit_price < 115.0,
            "expected exit near 5% bracket stop ($105), got {:.2}",
            trade.exit_price
        );
    }

    // ── Take-profit ───────────────────────────────────────────────────────────

    #[test]
    fn test_per_trade_take_profit_triggers() {
        // Bar 0: signal @ 100. Bar 1: fill @ open=100.
        // Bar 2: intrabar high=121.2. TP at 10% = $110. high(121.2) >= 110 → fires.
        // Gap-up guard: fill = max(open=120, tp=110) = 120.
        let prices = [100.0, 100.0, 120.0, 120.0];
        let mut candles = make_candles(&prices);
        candles[2].high = 121.2;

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
                BracketLongTakeProfitStrategy { tp_rate: 0.10 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "long take-profit should have fired"
        );
        assert!(
            result.trades[0].pnl > 0.0,
            "long take-profit trade should be profitable"
        );
    }

    #[test]
    fn test_per_trade_short_take_profit_triggers() {
        // Bar 0: signal short @ 100. Bar 1: fill @ open=100.
        // Bar 2: intrabar low=84.15. TP at 10% = $90. low(84.15) <= 90 → fires.
        // Gap-down guard: fill = min(open=85, tp=90) = 85.
        let prices = [100.0, 100.0, 85.0, 85.0];
        let mut candles = make_candles(&prices);
        candles[2].low = 84.15;

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine
            .run(
                "TEST",
                &candles,
                BracketShortTakeProfitStrategy { tp_rate: 0.10 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "short take-profit should have fired"
        );
        assert!(
            result.trades[0].pnl > 0.0,
            "short take-profit trade should be profitable (price fell in favor of short)"
        );
    }

    // ── Trailing stop ─────────────────────────────────────────────────────────

    #[test]
    fn test_per_trade_trailing_stop_triggers() {
        // Bar 0: signal @ 100.
        // Bar 1: fill @ open=100. HWM initialised to entry_price=100.
        // Bar 2: high=121.0 → HWM = max(100, 121) = 121. Trail stop = 121*(1-0.05) = 114.95.
        //        low=118.8 → 118.8 > 114.95 → no trigger.
        // Bar 3: low=108.9 → 108.9 <= 114.95 → trailing stop fires.
        //        fill = min(open=110, trail=114.95) = 110. pnl > 0.
        let prices = [100.0, 100.0, 120.0, 110.0, 110.0];
        let mut candles = make_candles(&prices);
        candles[2].high = 121.0;
        candles[3].low = 108.9; // below 5% trail from 121.0 (= 114.95)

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
                BracketLongTrailingStopStrategy { trail_rate: 0.05 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "long trailing stop should have fired"
        );
        assert!(
            result.trades[0].pnl > 0.0,
            "long trailing stop should exit in profit (entry $100, exit near $110)"
        );
    }

    #[test]
    fn test_per_trade_short_trailing_stop_triggers() {
        // Bar 0: signal short @ 100.
        // Bar 1: fill @ open=100. LWM (trough) initialised to entry_price=100.
        // Bar 2: price=80, low=79.2 → LWM = min(100, 79.2) = 79.2.
        //        Trail stop = 79.2*(1+0.05) = 83.16. high=80.8 → 80.8 < 83.16 → no trigger.
        // Bar 3: price=88, high=88.88 → 88.88 >= 83.16 → trailing stop fires.
        //        fill = max(open=88, trail=83.16) = 88. pnl > 0 (short from 100, exit at 88).
        let prices = [100.0, 100.0, 80.0, 88.0, 88.0];
        let mut candles = make_candles(&prices);
        candles[2].low = 79.2; // drives LWM to 79.2; trail stop = 79.2 * 1.05 = 83.16

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine
            .run(
                "TEST",
                &candles,
                BracketShortTrailingStopStrategy { trail_rate: 0.05 },
            )
            .unwrap();

        assert!(
            !result.trades.is_empty(),
            "short trailing stop should have fired"
        );
        assert!(
            result.trades[0].pnl > 0.0,
            "short trailing stop should exit in profit (entry $100, exit near $88)"
        );
    }

    #[test]
    fn trailing_stop_armed_by_same_bar_high_does_not_fire_on_same_bar_low() {
        // hwm is 100 going into this bar. Its own high (110) would arm a 5%
        // trail at 104.5, which its own low (99) would then breach, but the
        // trail must not exist until the *next* bar's check.
        let candles = vec![
            make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(2, 100.0, 110.0, 99.0, 109.0),
        ];

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .trailing_stop_rate(0.05)
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine.run("TEST", &candles, EnterLongHold).unwrap();

        assert!(
            result.trades.is_empty(),
            "a bar's own high must not arm a trail that its own low then fires"
        );
        assert!(result.open_position.is_some());
    }

    #[test]
    fn a_trail_the_bar_opens_through_fills_at_the_open_before_take_profit() {
        // Bar 2 lifts the water mark to 120, so the 5% trail sits at 114.
        // Bar 3 opens at 110, already through the trail, then rallies to the
        // 125 take-profit; the stop was hit first, at the open.
        let candles = vec![
            make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(2, 100.0, 120.0, 100.0, 118.0),
            make_candle_ohlc(3, 110.0, 126.0, 109.0, 125.0),
        ];

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .trailing_stop_rate(0.05)
            .take_profit_rate(0.25)
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine.run("TEST", &candles, EnterLongHold).unwrap();

        let trade = result.trades.first().expect("the trail should have fired");
        assert_eq!(trade.exit_price, 110.0);
        assert_eq!(trade.exit_timestamp, 3);
    }

    #[test]
    fn a_trail_the_bar_opens_through_fills_at_the_open_before_an_intrabar_stop_loss() {
        // Bar 2 lifts the water mark to 120, so the 5% trail sits at 114.
        // Bar 3 opens at 110, already through the trail but above the 95
        // stop-loss, then falls to 90; the trail was hit first, at the open.
        let candles = vec![
            make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(2, 100.0, 120.0, 100.0, 118.0),
            make_candle_ohlc(3, 110.0, 111.0, 90.0, 92.0),
        ];

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .trailing_stop_rate(0.05)
            .stop_loss_rate(0.05)
            .close_at_end(false)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let result = engine.run("TEST", &candles, EnterLongHold).unwrap();

        let trade = result.trades.first().expect("the trail should have fired");
        assert_eq!(trade.exit_price, 110.0);
        assert_eq!(trade.exit_timestamp, 3);
    }

    fn trailed_exit(bar3: finance_query_types::Candle, config: BacktestConfigBuilder) -> f64 {
        let candles = vec![
            make_candle_ohlc(0, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(1, 100.0, 100.0, 100.0, 100.0),
            make_candle_ohlc(2, 100.0, 120.0, 100.0, 118.0),
            bar3,
        ];
        let config = config
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .trailing_stop_rate(0.05)
            .close_at_end(false)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongHold)
            .unwrap();
        let trade = result.trades.first().expect("the trail should have fired");
        assert!(
            trade
                .exit_signal
                .reason
                .as_deref()
                .unwrap()
                .starts_with("Trailing stop")
        );
        trade.exit_price
    }

    #[test]
    fn a_trail_tighter_than_the_stop_loss_fills_first() {
        let bar = make_candle_ohlc(3, 116.0, 117.0, 90.0, 92.0);
        let config = BacktestConfig::builder().stop_loss_rate(0.05);
        assert_eq!(trailed_exit(bar, config), 120.0 * (1.0 - 0.05));
    }

    #[test]
    fn a_bar_reaching_the_trail_and_the_target_fills_the_trail() {
        let bar = make_candle_ohlc(3, 118.0, 126.0, 113.0, 120.0);
        let config = BacktestConfig::builder().take_profit_rate(0.25);
        assert_eq!(trailed_exit(bar, config), 120.0 * (1.0 - 0.05));
    }
}
