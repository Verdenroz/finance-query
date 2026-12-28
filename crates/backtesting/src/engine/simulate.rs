use crate::config::SizingContext;
use crate::error::{BacktestError, Result};
use crate::position::{Position, Trade};
use crate::result::{BacktestResult, EquityPoint, PerformanceMetrics, SignalRecord};
use crate::signal::{OrderType, PendingOrder, Signal, SignalDirection};
use crate::strategy::{IndicatorSeries, PositionExtremes, SlotSink, Strategy, StrategyContext};
use finance_query_types::{Candle, Dividend};

use super::exits::{check_sl_tp, post_fill_bar, update_position_extremes, update_trailing_hwm};
use super::sizing::SizingSeries;
use super::{BacktestEngine, htf_warmup, precompute};

impl BacktestEngine {
    // ── Core simulation ───────────────────────────────────────────────────────

    /// Internal simulation core. All public `run*` methods delegate here.
    ///
    /// Assumes `candles` and `dividends` are already known to be ascending:
    /// the public entry points check that via [`validate_series_order`]. Sweeps
    /// run thousands of simulations over one series, so the O(n) scan is hoisted
    /// to the boundary rather than repeated per candidate.
    ///
    /// [`validate_series_order`]: super::validate_series_order
    pub(crate) fn simulate<S: Strategy>(
        &self,
        symbol: &str,
        candles: &[Candle],
        strategy: S,
        dividends: &[Dividend],
    ) -> Result<BacktestResult> {
        self.simulate_from(symbol, candles, strategy, dividends, 0)
    }

    /// [`simulate`](Self::simulate) with `candles[..start]` as lookback only:
    /// indicators and the strategy context see those bars, while trading, the
    /// equity curve and every metric begin at `candles[start]`.
    pub(crate) fn simulate_from<S: Strategy>(
        &self,
        symbol: &str,
        candles: &[Candle],
        mut strategy: S,
        dividends: &[Dividend],
        start: usize,
    ) -> Result<BacktestResult> {
        let warmup = strategy.warmup_period().max(self.config.sizing_warmup());
        if candles.len() < warmup {
            return Err(BacktestError::insufficient_data(warmup, candles.len()));
        }

        // Pre-compute all required indicators (base timeframe + HTF stretched arrays)
        let indicators = precompute(candles, &strategy)?;
        let warmup = warmup.max(htf_warmup(&strategy, &indicators));

        let sink = SlotSink::new();
        strategy.setup(IndicatorSeries::new(&indicators, &sink))?;
        let slots = sink.take();

        let sizing_series = self.compute_sizing_series(candles);

        // Initialize state
        let mut equity = self.config.initial_capital;
        let mut cash = self.config.initial_capital;
        let mut position: Option<Position> = None;
        let mut trades: Vec<Trade> = Vec::new();
        let mut equity_curve: Vec<EquityPoint> = Vec::with_capacity(candles.len());
        let mut signals: Vec<SignalRecord> = Vec::new();
        let mut peak_equity = equity;
        let mut max_leverage_used = 0.0_f64;
        // Both hooks are no-ops on a default config, and the bar loop is hot
        // enough that the cross-module call to find that out is worth skipping.
        let financing_enabled =
            self.config.short_borrow_rate > 0.0 || self.config.margin_interest_rate > 0.0;
        let margin_enabled = self.config.max_leverage > 1.0 || self.config.allow_short;
        // High-water mark for the trailing stop: tracks peak price (longs) or
        // trough price (shorts) since entry. Reset to None when no position is open.
        let mut hwm: Option<f64> = None;
        // The same running scan widened to the four values trailing conditions
        // need. Owned by the position rather than by any one condition, so every
        // trailing condition on a position reads one shared value.
        let mut extremes: Option<PositionExtremes> = None;
        // Only strategies with a trailing condition read this, and folding it
        // per bar is pure overhead for every strategy that doesn't.
        let track_extremes = strategy.tracks_position_extremes();

        // Dividend processing pointer: dividends must be sorted by timestamp.
        // We advance this index forward as the simulation progresses in time.
        let mut div_idx: usize = 0;

        // Pending limit / stop orders placed by the strategy.
        // Checked each bar before strategy signal evaluation.
        let mut pending_orders: Vec<PendingOrder> = Vec::new();
        let mut ruined_at: Option<i64> = None;

        // Main simulation loop
        for i in start..candles.len() {
            let candle = &candles[i];

            if financing_enabled {
                self.accrue_financing(&mut position, &mut cash, candle);
            }

            let peak_before_bar = peak_equity;
            equity = Self::update_equity_and_curve(
                position.as_ref(),
                candle,
                cash,
                &mut peak_equity,
                &mut equity_curve,
            );

            if track_extremes {
                // Pending orders fill after this has run for their bar, so the
                // bar a limit/stop entry opened on would never be folded in.
                // Rebuilding from the entry bar on the first update after an
                // entry keeps this in step with the scan in `threshold.rs`.
                if extremes.is_none()
                    && let Some(pos) = position.as_ref()
                {
                    let entry =
                        candles[..=i].partition_point(|c| c.timestamp < pos.entry_timestamp);
                    extremes = PositionExtremes::since_entry(pos, &candles[entry..=i]);
                }
                update_position_extremes(position.as_ref(), &mut extremes, candle);
            }

            if let Some(pos) = position.as_ref() {
                let exposure = pos.quantity * candle.close;
                if equity > 0.0 && exposure > max_leverage_used * equity {
                    max_leverage_used = exposure / equity;
                }
            }

            // Check stop-loss / take-profit / trailing-stop on existing position.
            // The signal carries the intrabar fill price (stop/TP level with gap guard),
            // so we execute on the current bar at that price with no next-bar deferral needed.
            if position.is_some()
                && self.run_protective_exits(
                    &mut position,
                    &mut cash,
                    &mut trades,
                    &mut signals,
                    candle,
                    hwm,
                    margin_enabled,
                )
            {
                Self::resync_equity_point(
                    &mut equity_curve,
                    &mut peak_equity,
                    peak_before_bar,
                    cash,
                );
                hwm = None;
                extremes = None;
                if cash <= 0.0 {
                    self.stop_ruined(
                        (&mut position, &mut cash, &mut trades, &mut signals),
                        (&mut equity_curve, &mut peak_equity, peak_before_bar),
                        &candles[i..],
                    );
                    ruined_at = Some(candle.timestamp);
                    break;
                }
                if let Some(ex_bar) = candles.get(i + 1) {
                    credit_dividends(
                        &mut position,
                        ex_bar,
                        dividends,
                        &mut div_idx,
                        self.config.reinvest_dividends,
                    );
                }
                continue; // Skip strategy signal this bar
            }

            // A bad close marks equity at zero for one bar only; the next valid
            // close restates it.
            if equity <= 0.0 && candle.close.is_finite() && candle.close > 0.0 {
                self.stop_ruined(
                    (&mut position, &mut cash, &mut trades, &mut signals),
                    (&mut equity_curve, &mut peak_equity, peak_before_bar),
                    &candles[i..],
                );
                ruined_at = Some(candle.timestamp);
                break;
            }

            // Runs after check_sl_tp so the trail level it just used excludes
            // this bar's own high/low.
            update_trailing_hwm(position.as_ref(), &mut hwm, candle);

            // ── Pending limit / stop orders ───────────────────────────────
            // Check queued orders against the current bar before evaluating
            // the strategy. This preserves the realistic ordering where a
            // pending order placed on bar N can first fill on bar N+1.
            //
            // `retain_mut` preserves FIFO queue order (critical for correct
            // order matching) while avoiding the temporary index vec and the
            // ordering-destroying `swap_remove` used previously.
            let mut fill_bar: Option<Candle> = None;
            pending_orders.retain_mut(|order| {
                // Expire orders past their GTC lifetime. Strict `>`: exp=n grants
                // fill attempts on bars created_bar+1..=created_bar+n.
                if let Some(exp) = order.expires_in_bars
                    && i > order.created_bar + exp
                {
                    return false; // drop
                }

                // Cannot fill into an existing position, or if another
                // pending order already filled on this bar.
                if position.is_some() || fill_bar.is_some() {
                    return true; // keep
                }

                // Short orders require allow_short.
                if matches!(order.signal.direction, SignalDirection::Short)
                    && !self.config.allow_short
                {
                    return true; // keep (config could change via re-run)
                }

                // BuyStopLimit state machine: if the stop price is triggered
                // but the bar opens above the limit price the order can't fill
                // this bar. In reality the stop has already "activated" the
                // order, which now rests in the book as a plain limit order.
                // Downgrade so subsequent bars treat it as a BuyLimit.
                let upgrade_to_limit = match &order.order_type {
                    OrderType::BuyStopLimit {
                        stop_price,
                        limit_price,
                    } if candle.high >= *stop_price => {
                        let trigger_fill = candle.open.max(*stop_price);
                        if trigger_fill > *limit_price {
                            Some(*limit_price) // triggered, limit not reached
                        } else {
                            None // triggered and fillable — handled below
                        }
                    }
                    _ => None,
                };
                if let Some(new_limit) = upgrade_to_limit {
                    order.order_type = OrderType::BuyLimit {
                        limit_price: new_limit,
                    };
                    return true; // keep as plain BuyLimit; skip fill this bar
                }

                if let Some(fill_price) = order.order_type.try_fill(candle) {
                    let sizing =
                        self.build_sizing_context(i.saturating_sub(1), &sizing_series, &trades);
                    let executed = self.open_position_at_price(
                        &mut position,
                        &mut cash,
                        candle,
                        &order.signal,
                        fill_price,
                        order.order_type.limit_price(),
                        &sizing,
                    );
                    if executed {
                        let bar = post_fill_bar(&order.order_type, fill_price, candle);
                        // update_trailing_hwm already ran for this bar while the
                        // position was still None, so seed the fold here too.
                        hwm = position.as_ref().map(|p| {
                            if p.is_long() {
                                p.entry_price.max(bar.high)
                            } else {
                                p.entry_price.min(bar.low)
                            }
                        });
                        signals.push(SignalRecord {
                            timestamp: candle.timestamp,
                            price: fill_price,
                            direction: order.signal.direction,
                            strength: order.signal.strength.value(),
                            reason: order.signal.reason.clone(),
                            executed: true,
                            tags: order.signal.tags.clone(),
                        });
                        fill_bar = Some(bar);
                        return false; // drop — order filled
                    }
                }

                true // keep unfilled order
            });

            if let Some(bar) = fill_bar {
                // The bar-top accrual ran before this fill, and a market entry pays
                // for the bar it fills on.
                if financing_enabled {
                    self.accrue_financing(&mut position, &mut cash, candle);
                }

                // The bar-top snapshot ran before this fill, so a limit/stop entry
                // would otherwise go unmeasured until the next bar (never, on the
                // final bar). Equity is recomputed: the fill moved cash.
                if let Some(pos) = position.as_ref() {
                    equity = cash + pos.current_value(candle.close) + pos.unreinvested_dividends;
                    Self::resync_equity_point(
                        &mut equity_curve,
                        &mut peak_equity,
                        peak_before_bar,
                        equity,
                    );
                    let exposure = pos.quantity * candle.close;
                    if equity > 0.0 && exposure > max_leverage_used * equity {
                        max_leverage_used = exposure / equity;
                    }
                }

                let entry_price = position.as_ref().map(|p| p.entry_price);
                if self.run_protective_exits(
                    &mut position,
                    &mut cash,
                    &mut trades,
                    &mut signals,
                    &bar,
                    entry_price,
                    margin_enabled,
                ) {
                    Self::resync_equity_point(
                        &mut equity_curve,
                        &mut peak_equity,
                        peak_before_bar,
                        cash,
                    );
                    hwm = None;
                    extremes = None;
                    if cash <= 0.0 {
                        self.stop_ruined(
                            (&mut position, &mut cash, &mut trades, &mut signals),
                            (&mut equity_curve, &mut peak_equity, peak_before_bar),
                            &candles[i..],
                        );
                        ruined_at = Some(candle.timestamp);
                        break;
                    }
                    if let Some(ex_bar) = candles.get(i + 1) {
                        credit_dividends(
                            &mut position,
                            ex_bar,
                            dividends,
                            &mut div_idx,
                            self.config.reinvest_dividends,
                        );
                    }
                    continue;
                }
            }

            // The position is now the one held through this bar's close, before
            // any signal below queues a fill at the next open.
            if let Some(ex_bar) = candles.get(i + 1) {
                credit_dividends(
                    &mut position,
                    ex_bar,
                    dividends,
                    &mut div_idx,
                    self.config.reinvest_dividends,
                );
            }

            // Skip strategy signals during warmup period
            if i < warmup.saturating_sub(1) {
                continue;
            }

            // Build strategy context
            let ctx = StrategyContext {
                candles: &candles[..=i],
                index: i,
                position: position.as_ref(),
                equity,
                indicators: &indicators,
                slots: &slots,
                extremes: position.as_ref().and(extremes.as_ref()),
                indicator_index: None,
            };

            // Holds are skipped by reference: moving the Signal out of the Result
            // on every bar costs a 216-byte copy.
            let outcome = strategy.on_candle(&ctx);
            if outcome.as_ref().is_ok_and(Signal::is_hold) {
                continue;
            }
            let signal = outcome?;
            signal.check_order_side()?;

            // Check signal strength threshold
            if signal.strength.value() < self.config.min_signal_strength {
                signals.push(SignalRecord {
                    timestamp: signal.timestamp,
                    price: signal.price,
                    direction: signal.direction,
                    strength: signal.strength.value(),
                    reason: signal.reason.clone(),
                    executed: false,
                    tags: signal.tags.clone(),
                });
                continue;
            }

            // Market orders execute on next bar to avoid same-bar close-fill
            // bias.  Limit and stop entry orders are queued as PendingOrders
            // and fill on a subsequent bar when the price level is reached.
            // Non-Market directions other than Long/Short (Exit, ScaleIn,
            // ScaleOut) are always treated as market orders.
            let executed = self.dispatch_entry_signal(
                &signal,
                i,
                candles,
                &mut position,
                &mut cash,
                &mut trades,
                &sizing_series,
                &mut pending_orders,
            );

            if executed
                && position.is_some()
                && matches!(
                    signal.direction,
                    SignalDirection::Long | SignalDirection::Short
                )
            {
                hwm = position.as_ref().map(|p| p.entry_price);
                // Seeded on the next bar rather than from the entry price: the
                // extremes are bar highs/lows since entry, and the entry bar is
                // folded in at the top of the loop.
                extremes = None;
            }

            // Reset the trailing-stop HWM whenever a position is closed
            if executed && position.is_none() {
                hwm = None;
                extremes = None;

                // Re-evaluate strategy on the same bar after an exit so that
                // a crossover that simultaneously closes one side and triggers
                // the opposite entry is not lost.
                let ctx2 = StrategyContext {
                    candles: &candles[..=i],
                    index: i,
                    position: None,
                    equity,
                    indicators: &indicators,
                    slots: &slots,
                    extremes: None,
                    indicator_index: None,
                };
                let follow = strategy.on_candle(&ctx2)?;
                follow.check_order_side()?;
                if !follow.is_hold() && follow.strength.value() >= self.config.min_signal_strength {
                    let follow_executed = self.dispatch_entry_signal(
                        &follow,
                        i,
                        candles,
                        &mut position,
                        &mut cash,
                        &mut trades,
                        &sizing_series,
                        &mut pending_orders,
                    );
                    if follow_executed && position.is_some() {
                        hwm = position.as_ref().map(|p| p.entry_price);
                    }
                    signals.push(SignalRecord {
                        timestamp: follow.timestamp,
                        price: follow.price,
                        direction: follow.direction,
                        strength: follow.strength.value(),
                        reason: follow.reason,
                        executed: follow_executed,
                        tags: follow.tags,
                    });
                }
            }

            signals.push(SignalRecord {
                timestamp: signal.timestamp,
                price: signal.price,
                direction: signal.direction,
                strength: signal.strength.value(),
                reason: signal.reason,
                executed,
                tags: signal.tags,
            });
        }

        // Close any open position at end if configured
        if self.config.close_at_end
            && let Some(pos) = position.take()
            && let Some(last_candle) = candles.last()
        {
            let exit_price_slipped = self
                .config
                .apply_exit_slippage(last_candle.close, pos.is_long());
            let exit_price = self
                .config
                .apply_exit_spread(exit_price_slipped, pos.is_long());
            let exit_commission = self.config.calculate_commission(pos.quantity, exit_price);
            // Tax on buy orders only: short covers are buys
            let exit_tax = self
                .config
                .calculate_transaction_tax(exit_price * pos.quantity, !pos.is_long());

            let exit_signal = Signal::exit(last_candle.timestamp, last_candle.close)
                .with_reason("End of backtest");

            let trade = pos.close_with_tax(
                last_candle.timestamp,
                exit_price,
                exit_commission,
                exit_tax,
                exit_signal,
            );
            if trade.is_long() {
                cash += trade.exit_value() - exit_commission + trade.unreinvested_dividends;
            } else {
                cash -=
                    trade.exit_value() + exit_commission + exit_tax - trade.unreinvested_dividends;
            }
            trades.push(trade);

            Self::sync_terminal_equity_point(&mut equity_curve, last_candle.timestamp, cash);
        }

        // Final equity
        let final_equity = match (&position, candles.last()) {
            (Some(pos), Some(last_candle)) => {
                cash + pos.current_value(last_candle.close) + pos.unreinvested_dividends
            }
            _ => cash,
        };

        if let Some(last_candle) = candles.last() {
            Self::sync_terminal_equity_point(
                &mut equity_curve,
                last_candle.timestamp,
                final_equity,
            );
        }

        // Calculate metrics
        let executed_signals = signals.iter().filter(|s| s.executed).count();
        let mut metrics = PerformanceMetrics::calculate(
            &trades,
            &equity_curve,
            self.config.initial_capital,
            signals.len(),
            executed_signals,
            self.config.risk_free_rate,
            self.config.bars_per_year,
        );
        // A position left open reaches no trade, so its accrued costs, income,
        // and span since its last logged exit are folded in here.
        if let Some(ref pos) = position {
            metrics.add_open_position_totals(pos);
            if let (Some(first), Some(last)) = (candles.get(start), candles.last()) {
                metrics.add_open_position_time(pos, &trades, first.timestamp, last.timestamp);
                metrics.add_open_position_idle(&trades, &[(pos.entry_timestamp, last.timestamp)]);
            }
        }

        let start_timestamp = candles.get(start).map(|c| c.timestamp).unwrap_or(0);
        let end_timestamp = candles.last().map(|c| c.timestamp).unwrap_or(0);

        // Build diagnostics for likely misconfigurations
        let mut diagnostics = Vec::new();
        if let Some(timestamp) = ruined_at {
            diagnostics.push(format!(
                "Equity reached zero at {timestamp}: the open position was closed at that \
                 bar's close, equity was floored at zero and the run stopped."
            ));
        }
        if trades.is_empty() {
            if signals.is_empty() {
                diagnostics.push(
                    "No signals were generated. Check that the strategy's warmup \
                     period is shorter than the data length and that indicator \
                     conditions can be satisfied."
                        .into(),
                );
            } else {
                let short_signals = signals
                    .iter()
                    .filter(|s| matches!(s.direction, SignalDirection::Short))
                    .count();
                if short_signals > 0 && !self.config.allow_short {
                    diagnostics.push(format!(
                        "{short_signals} short signal(s) were generated but \
                         config.allow_short is false. Enable it with \
                         BacktestConfig::builder().allow_short(true)."
                    ));
                }
                diagnostics.push(format!(
                    "{} signal(s) generated but none executed. Check \
                     min_signal_strength ({}) and capital requirements.",
                    signals.len(),
                    self.config.min_signal_strength
                ));
            }
        }

        Ok(BacktestResult {
            symbol: symbol.to_string(),
            strategy_name: strategy.name().to_string(),
            config: self.config.clone(),
            start_timestamp,
            end_timestamp,
            initial_capital: self.config.initial_capital,
            final_equity,
            metrics,
            trades,
            equity_curve,
            signals,
            open_position: position,
            benchmark: None, // Populated by run_with_benchmark when a benchmark is supplied
            diagnostics,
            max_leverage_used,
        })
    }

    // ── Simulation helpers ────────────────────────────────────────────────────

    /// Run the bar's stop-loss, take-profit and trailing-stop exits, then its
    /// margin call: a stop fills intrabar and the maintenance check reads the
    /// close, so a bar that trips both filled the stop first. Returns whether a
    /// position closed.
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn run_protective_exits(
        &self,
        position: &mut Option<Position>,
        cash: &mut f64,
        trades: &mut Vec<Trade>,
        signals: &mut Vec<SignalRecord>,
        candle: &Candle,
        hwm: Option<f64>,
        margin_enabled: bool,
    ) -> bool {
        let stop = position
            .as_ref()
            .and_then(|pos| check_sl_tp(pos, candle, hwm, &self.config));
        if let Some(signal) = stop
            && self.execute_exit(position, cash, trades, signals, candle, signal)
        {
            return true;
        }
        margin_enabled
            && self
                .check_margin_call(position.as_ref(), *cash, candle)
                .is_some_and(|signal| {
                    self.execute_exit(position, cash, trades, signals, candle, signal)
                })
    }

    /// Out of line so the bar loop stays small: only a bar that exits pays the call.
    #[inline(never)]
    fn execute_exit(
        &self,
        position: &mut Option<Position>,
        cash: &mut f64,
        trades: &mut Vec<Trade>,
        signals: &mut Vec<SignalRecord>,
        candle: &Candle,
        exit_signal: Signal,
    ) -> bool {
        let fill_price = exit_signal.price;
        let executed = self.close_position_at(
            position,
            cash,
            trades,
            candle,
            fill_price,
            exit_signal.order_type.limit_price(),
            &exit_signal,
        );
        signals.push(SignalRecord {
            timestamp: candle.timestamp,
            price: fill_price,
            direction: SignalDirection::Exit,
            strength: 1.0,
            reason: exit_signal.reason,
            executed,
            tags: exit_signal.tags,
        });
        executed
    }

    /// Close any open position at the close of `candles[0]`, the bar equity ran
    /// out on, floor `cash` at zero (an account cannot lose more than it holds),
    /// restate the bar's equity point and hold every later bar at zero, so the
    /// curve keeps one point per bar.
    #[cold]
    #[inline(never)]
    fn stop_ruined(
        &self,
        (position, cash, trades, signals): (
            &mut Option<Position>,
            &mut f64,
            &mut Vec<Trade>,
            &mut Vec<SignalRecord>,
        ),
        (equity_curve, peak_equity, peak_before_bar): (&mut Vec<EquityPoint>, &mut f64, f64),
        candles: &[Candle],
    ) {
        let candle = &candles[0];
        if position.is_some() {
            let signal =
                Signal::exit(candle.timestamp, candle.close).with_reason("Equity exhausted");
            self.close_position_at(position, cash, trades, candle, candle.close, None, &signal);
            signals.push(SignalRecord {
                timestamp: candle.timestamp,
                price: candle.close,
                direction: SignalDirection::Exit,
                strength: 1.0,
                reason: signal.reason,
                executed: true,
                tags: signal.tags,
            });
        }
        *cash = cash.max(0.0);
        Self::resync_equity_point(equity_curve, peak_equity, peak_before_bar, *cash);
        let drawdown = if *peak_equity > 0.0 { 1.0 } else { 0.0 };
        equity_curve.extend(candles[1..].iter().map(|c| EquityPoint {
            timestamp: c.timestamp,
            equity: 0.0,
            drawdown,
        }));
    }

    /// Compute current equity, track peak/drawdown, and append an equity curve point.
    ///
    /// Returns the updated equity value.
    fn update_equity_and_curve(
        position: Option<&Position>,
        candle: &Candle,
        cash: f64,
        peak_equity: &mut f64,
        equity_curve: &mut Vec<EquityPoint>,
    ) -> f64 {
        let equity = match position {
            Some(pos) => cash + pos.current_value(candle.close) + pos.unreinvested_dividends,
            None => cash,
        };
        if equity > *peak_equity {
            *peak_equity = equity;
        }
        let drawdown = if *peak_equity > 0.0 {
            (*peak_equity - equity) / *peak_equity
        } else {
            0.0
        };
        equity_curve.push(EquityPoint {
            timestamp: candle.timestamp,
            equity,
            drawdown,
        });
        equity
    }

    /// Resync the bar's already-pushed equity point to `equity` after a fill
    /// later in the bar: realized cash after an intrabar exit, so it isn't
    /// marked at a close price never traded through, or the new position
    /// marked at the close after a limit or stop entry.
    ///
    /// The bar-top snapshot may also have raised `peak_equity` to a value the
    /// account never held, so the peak reverts to the bar-entry value
    /// (`peak_before_bar`, the running max over every earlier point) or `equity`.
    fn resync_equity_point(
        equity_curve: &mut [EquityPoint],
        peak_equity: &mut f64,
        peak_before_bar: f64,
        equity: f64,
    ) {
        *peak_equity = peak_before_bar.max(equity);
        if let Some(last) = equity_curve.last_mut() {
            last.equity = equity;
            last.drawdown = if *peak_equity > 0.0 {
                (*peak_equity - equity) / *peak_equity
            } else {
                0.0
            };
        }
    }

    /// Dispatch a signal's order type: `Market` (and non-Long/Short directions)
    /// execute against the next bar's open; a Long/Short signal carrying a
    /// limit/stop order type is queued as a [`PendingOrder`] instead.
    #[allow(clippy::too_many_arguments)]
    fn dispatch_entry_signal(
        &self,
        signal: &Signal,
        i: usize,
        candles: &[Candle],
        position: &mut Option<Position>,
        cash: &mut f64,
        trades: &mut Vec<Trade>,
        sizing_series: &SizingSeries,
        pending_orders: &mut Vec<PendingOrder>,
    ) -> bool {
        match &signal.order_type {
            OrderType::Market => {
                if let Some(fill_candle) = candles.get(i + 1) {
                    // Only an entry reads the sizing context; exits and scale
                    // signals get a default so the Kelly window isn't rebuilt.
                    let sizing = match signal.direction {
                        SignalDirection::Long | SignalDirection::Short => {
                            self.build_sizing_context(i, sizing_series, trades)
                        }
                        _ => SizingContext::default(),
                    };
                    self.execute_signal(signal, fill_candle, position, cash, trades, &sizing)
                } else {
                    false
                }
            }
            _ if matches!(
                signal.direction,
                SignalDirection::Long | SignalDirection::Short
            ) =>
            {
                // Reject short orders immediately if shorts are disabled:
                // no point burning queue space for orders that can never fill.
                if matches!(signal.direction, SignalDirection::Short) && !self.config.allow_short {
                    false
                } else {
                    // Queue as a pending order; the signal record below will
                    // show executed: false (order placed but not yet filled).
                    pending_orders.push(PendingOrder {
                        order_type: signal.order_type.clone(),
                        expires_in_bars: signal.expires_in_bars,
                        created_bar: i,
                        signal: signal.clone(),
                    });
                    false
                }
            }
            _ => {
                // Non-market Exit / ScaleIn / ScaleOut: execute as market.
                if let Some(fill_candle) = candles.get(i + 1) {
                    let sizing = SizingContext::default();
                    self.execute_signal(signal, fill_candle, position, cash, trades, &sizing)
                } else {
                    false
                }
            }
        }
    }
}

/// Credit the dividends going ex on `ex_bar` to `position`, the position held
/// through the close of the bar before it.
///
/// A position opened at `ex_bar`'s open or later is not entitled, and one
/// closed at that open still is. Reinvested income buys at `ex_bar`'s open.
#[inline]
pub(crate) fn credit_dividends(
    position: &mut Option<Position>,
    ex_bar: &Candle,
    dividends: &[Dividend],
    div_idx: &mut usize,
    reinvest: bool,
) {
    while let Some(dividend) = dividends
        .get(*div_idx)
        .filter(|d| d.timestamp <= ex_bar.timestamp)
    {
        if let Some(pos) = position.as_mut() {
            let per_share = dividend.amount;
            let income = if pos.is_long() {
                per_share * pos.quantity
            } else {
                -(per_share * pos.quantity)
            };
            pos.credit_dividend(income, ex_bar.open, reinvest);
        }
        *div_idx += 1;
    }
}

#[cfg(test)]
#[path = "simulate_tests.rs"]
mod tests;
