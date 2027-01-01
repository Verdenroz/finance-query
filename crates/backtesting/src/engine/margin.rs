use crate::config::BacktestConfig;
use crate::position::Position;
use crate::signal::Signal;
use finance_query_types::Candle;

use super::BacktestEngine;

/// Unsigned notional of the open position.
///
/// [`Position::current_value`] is negative for shorts, but margin rules are
/// written against the size of the borrowing, not its direction.
#[inline]
pub(super) fn gross_exposure(position: Option<&Position>, price: f64) -> f64 {
    position.map_or(0.0, |pos| pos.quantity * price)
}

/// Capital an entry may commit, including any margin loan.
#[inline]
pub(super) fn entry_buying_power(cash: f64, config: &BacktestConfig) -> f64 {
    cash.max(0.0) * config.max_leverage
}

/// Whether `cost` fits `buying_power`, absorbing the few ulps of rounding a
/// full-capital sizing can overshoot by.
#[inline]
pub(crate) fn within_buying_power(cost: f64, buying_power: f64) -> bool {
    cost <= buying_power * (1.0 + 4.0 * f64::EPSILON)
}

/// Whether an entry or scale-in tranche fits the buying-power ceiling.
///
/// A long commits its full value plus costs against the ceiling; a short
/// commits its notional but pays only the commission from cash.
#[inline]
pub(super) fn fits_buying_power(
    is_long: bool,
    value: f64,
    commission: f64,
    tax: f64,
    cash: f64,
    buying_power: f64,
) -> bool {
    if is_long {
        within_buying_power(value + commission + tax, buying_power)
    } else {
        commission <= cash && within_buying_power(value, buying_power)
    }
}

/// Capital a scale-in may add on top of an open position: the unused portion
/// of the exposure ceiling.
///
/// Measured against equity at every leverage, 1.0 included: a short credits its
/// proceeds to cash, so cash overstates what is available.
#[inline]
pub(super) fn add_buying_power(
    cash: f64,
    position: &Position,
    price: f64,
    config: &BacktestConfig,
) -> f64 {
    let equity = cash + position.current_value(price) + position.unreinvested_dividends;
    (equity * config.max_leverage - gross_exposure(Some(position), price)).max(0.0)
}

impl BacktestEngine {
    /// Charge one bar of borrowed-capital cost against cash and the position.
    ///
    /// Shorts pay to borrow the shares; a debit cash balance, net of the
    /// position's unreinvested dividends, pays margin interest. The fee is
    /// attributed to the position so it leaves via that trade's P&L rather
    /// than vanishing from cash.
    #[inline]
    pub(super) fn accrue_financing(
        &self,
        position: &mut Option<Position>,
        cash: &mut f64,
        candle: &Candle,
    ) {
        if self.config.short_borrow_rate <= 0.0 && self.config.margin_interest_rate <= 0.0 {
            return;
        }
        let Some(pos) = position.as_mut() else {
            return;
        };

        let per_bar = 1.0 / self.config.bars_per_year;
        let borrow = if pos.is_short() {
            pos.quantity * candle.close * self.config.short_borrow_rate * per_bar
        } else {
            0.0
        };
        let interest = (-(*cash + pos.unreinvested_dividends)).max(0.0)
            * self.config.margin_interest_rate
            * per_bar;

        let fee = borrow + interest;
        if fee > 0.0 {
            *cash -= fee;
            pos.accrue_financing_cost(fee);
        }
    }

    /// Liquidation signal when equity has fallen through the maintenance
    /// requirement.
    ///
    /// Equity is recomputed here rather than taken from the bar's opening
    /// snapshot, so the check sees this bar's financing accrual and dividend
    /// credit.
    #[inline]
    pub(super) fn check_margin_call(
        &self,
        position: Option<&Position>,
        cash: f64,
        candle: &Candle,
    ) -> Option<Signal> {
        let pos = position?;
        // A short's exposure grows as price rises while its equity falls, so it
        // can breach the requirement without ever having borrowed cash.
        if self.config.max_leverage <= 1.0 && !pos.is_short() {
            return None;
        }

        let gross = gross_exposure(Some(pos), candle.close);
        if gross <= 0.0 {
            return None;
        }

        let equity = cash + pos.current_value(candle.close) + pos.unreinvested_dividends;
        if equity < gross * self.config.maintenance_margin_rate {
            return Some(
                Signal::exit(candle.timestamp, candle.close)
                    .with_reason("Margin call: equity below maintenance margin requirement"),
            );
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::fixtures::{EnterLongHold, EnterShortHold, EnterShortScaleIn, make_candles};
    use crate::result::BacktestResult;
    use finance_query_types::Dividend;

    fn levered_config(max_leverage: f64) -> BacktestConfig {
        BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .max_leverage(max_leverage)
            .maintenance_margin_rate(0.25)
            .close_at_end(false)
            .build()
            .unwrap()
    }

    fn margin_calls(result: &BacktestResult) -> usize {
        result
            .trades
            .iter()
            .filter(|t| {
                t.exit_signal
                    .reason
                    .as_deref()
                    .is_some_and(|r| r.contains("Margin call"))
            })
            .count()
    }

    fn long_position(quantity: f64, entry_price: f64) -> Position {
        Position::new(
            crate::position::PositionSide::Long,
            0,
            entry_price,
            quantity,
            0.0,
            Signal::long(0, entry_price),
        )
    }

    #[test]
    fn test_add_buying_power_is_plain_cash_when_unlevered() {
        let config = BacktestConfig::default();
        let pos = long_position(50.0, 100.0);
        assert_eq!(add_buying_power(5_000.0, &pos, 100.0, &config), 5_000.0);
    }

    #[test]
    fn test_add_buying_power_is_unused_exposure_when_levered() {
        let config = levered_config(2.0);
        let pos = long_position(50.0, 100.0);
        assert_eq!(add_buying_power(5_000.0, &pos, 100.0, &config), 15_000.0);
    }

    #[test]
    fn test_add_buying_power_floors_at_zero_when_fully_committed() {
        let config = levered_config(2.0);
        let pos = long_position(300.0, 100.0);
        assert_eq!(add_buying_power(-20_000.0, &pos, 100.0, &config), 0.0);
    }

    #[test]
    fn test_margin_call_liquidates_a_levered_position_on_a_crash() {
        let candles = make_candles(&[100.0, 100.0, 100.0, 85.0, 85.0]);
        let result = BacktestEngine::new(levered_config(3.0))
            .run("TEST", &candles, EnterLongHold)
            .unwrap();

        assert_eq!(result.trades.len(), 1);
        assert_eq!(margin_calls(&result), 1);
        assert!(result.open_position.is_none());
        assert_eq!(result.trades[0].exit_timestamp, 3);
    }

    #[test]
    fn test_no_margin_call_at_default_leverage() {
        let candles = make_candles(&[100.0, 100.0, 100.0, 85.0, 85.0]);
        let result = BacktestEngine::new(levered_config(1.0))
            .run("TEST", &candles, EnterLongHold)
            .unwrap();

        assert_eq!(margin_calls(&result), 0);
        assert!(result.open_position.is_some());
    }

    #[test]
    fn test_margin_call_liquidates_a_levered_short_when_price_rises() {
        let candles = make_candles(&[100.0, 100.0, 100.0, 115.0, 115.0]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .max_leverage(3.0)
            .maintenance_margin_rate(0.25)
            .close_at_end(false)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterShortHold)
            .unwrap();

        assert_eq!(margin_calls(&result), 1);
        assert_eq!(result.trades[0].exit_timestamp, 3);
        assert!(result.open_position.is_none());
    }

    #[test]
    fn test_margin_call_liquidates_an_unlevered_short_when_price_rises() {
        let candles = make_candles(&[100.0, 100.0, 100.0, 180.0, 180.0]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .maintenance_margin_rate(0.25)
            .close_at_end(false)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterShortHold)
            .unwrap();

        assert_eq!(margin_calls(&result), 1);
        assert_eq!(result.trades[0].exit_timestamp, 3);
        assert!(result.open_position.is_none());
    }

    #[test]
    fn test_a_stop_that_fills_intrabar_outranks_the_margin_call() {
        let mut candles = make_candles(&[100.0, 100.0, 100.0, 96.0]);
        candles[3].low = 90.0;
        candles[3].close = 85.0;

        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .stop_loss_rate(0.05)
            .max_leverage(3.0)
            .maintenance_margin_rate(0.25)
            .close_at_end(false)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongHold)
            .unwrap();

        assert_eq!(margin_calls(&result), 0);
        assert!((result.trades[0].exit_price - 95.0).abs() < 1e-9);
    }

    #[test]
    fn test_margin_call_fill_pays_exit_slippage() {
        let candles = make_candles(&[100.0, 100.0, 100.0, 85.0, 85.0]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.01)
            .max_leverage(3.0)
            .maintenance_margin_rate(0.25)
            .close_at_end(false)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongHold)
            .unwrap();

        assert_eq!(margin_calls(&result), 1);
        assert!(result.trades[0].exit_price < candles[3].close);
    }

    #[test]
    fn test_margin_call_accounts_for_the_current_bar_dividend() {
        let candles = make_candles(&[100.0, 100.0, 100.0, 85.0, 85.0]);
        let dividends = vec![Dividend::__new(3, 20.0, None)];
        let engine = BacktestEngine::new(levered_config(3.0));

        let without = engine.run("TEST", &candles, EnterLongHold).unwrap();
        let with = engine
            .run_with_dividends("TEST", &candles, EnterLongHold, &dividends)
            .unwrap();

        assert_eq!(margin_calls(&without), 1);
        assert_eq!(margin_calls(&with), 0);
    }

    #[test]
    fn test_short_borrow_cost_accrues_and_reduces_pnl() {
        let candles = make_candles(&[100.0; 20]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .short_borrow_rate(0.10)
            .bars_per_year(252.0)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterShortHold)
            .unwrap();

        assert!(result.metrics.total_financing_cost > 0.0);
        assert!((result.trades[0].pnl + result.trades[0].financing_cost).abs() < 1e-9);
    }

    #[test]
    fn test_margin_interest_accrues_on_a_levered_long() {
        let candles = make_candles(&[100.0; 20]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .max_leverage(2.0)
            .margin_interest_rate(0.10)
            .bars_per_year(252.0)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongHold)
            .unwrap();

        assert!(result.metrics.total_financing_cost > 0.0);
        assert!(result.trades[0].pnl < 0.0);
    }

    #[test]
    fn test_max_leverage_used_reports_the_exposure_actually_taken() {
        let candles = make_candles(&[100.0; 20]);

        let flat = BacktestEngine::new(levered_config(2.0))
            .run("TEST", &candles, EnterLongHold)
            .unwrap();
        assert!((flat.max_leverage_used - 2.0).abs() < 0.01);

        let half = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .position_size_fraction(0.5)
            .max_leverage(2.0)
            .close_at_end(false)
            .build()
            .unwrap();
        let partial = BacktestEngine::new(half)
            .run("TEST", &candles, EnterLongHold)
            .unwrap();
        assert!((partial.max_leverage_used - 1.0).abs() < 0.01);
    }

    #[test]
    fn a_levered_entry_stopped_out_on_its_fill_bar_reports_its_leverage() {
        let mut candles = make_candles(&[100.0, 100.0, 100.0]);
        candles[1].low = 90.0;
        let config = BacktestConfig {
            stop_loss_rate: Some(0.05),
            ..levered_config(2.0)
        };
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongHold)
            .unwrap();

        assert_eq!(result.trades.len(), 1);
        assert_eq!(result.trades[0].exit_timestamp, 1);
        assert_eq!(result.max_leverage_used, 2.0);
    }

    #[test]
    fn test_short_scale_in_cannot_breach_the_leverage_ceiling() {
        let candles = make_candles(&[100.0; 6]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .max_leverage(2.0)
            .maintenance_margin_rate(0.25)
            .close_at_end(false)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterShortScaleIn)
            .unwrap();

        let pos = result.open_position.expect("short stays open");
        assert!((pos.quantity - 200.0).abs() < 1e-9);
        assert!(result.max_leverage_used <= 2.0 + 1e-9);
    }

    #[test]
    fn test_short_scale_in_cannot_breach_the_default_ceiling() {
        let candles = make_candles(&[100.0; 6]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .close_at_end(false)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterShortScaleIn)
            .unwrap();

        let pos = result.open_position.expect("short stays open");
        assert!((pos.quantity - 100.0).abs() < 1e-9);
        assert!(result.max_leverage_used <= 1.0 + 1e-9);
    }

    #[test]
    fn test_max_leverage_used_accounts_for_the_current_bar_dividend() {
        let candles = make_candles(&[100.0, 100.0, 90.0, 90.0, 90.0, 90.0]);
        let dividends = vec![Dividend::__new(2, 5.0, None)];
        let engine = BacktestEngine::new(levered_config(2.0));

        let without = engine.run("TEST", &candles, EnterLongHold).unwrap();
        let with = engine
            .run_with_dividends("TEST", &candles, EnterLongHold, &dividends)
            .unwrap();

        let quantity = 2.0 * 10_000.0 / 100.0;
        let exposure = quantity * 90.0;
        let equity = 10_000.0 - quantity * (100.0 - 90.0);
        assert!((without.max_leverage_used - exposure / equity).abs() < 1e-9);
        let dividend = quantity * 5.0;
        assert!((with.max_leverage_used - exposure / (equity + dividend)).abs() < 1e-9);
    }

    #[test]
    fn test_financing_cost_counts_a_position_left_open() {
        let candles = make_candles(&[100.0; 20]);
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
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterLongHold)
            .unwrap();

        let accrued = result
            .open_position
            .as_ref()
            .expect("long stays open")
            .financing_cost_accrued;
        assert!(accrued > 0.0);
        assert_eq!(result.metrics.total_financing_cost, accrued);
    }

    #[test]
    fn test_no_financing_cost_at_default_rates() {
        let candles = make_candles(&[100.0; 20]);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .allow_short(true)
            .build()
            .unwrap();
        let result = BacktestEngine::new(config)
            .run("TEST", &candles, EnterShortHold)
            .unwrap();

        assert_eq!(result.metrics.total_financing_cost, 0.0);
    }

    #[test]
    fn test_accounting_invariant_holds_with_financing() {
        let candles = make_candles(&[100.0; 20]);

        for (allow_short, leverage) in [(true, 1.0), (false, 2.0)] {
            let config = BacktestConfig::builder()
                .initial_capital(10_000.0)
                .commission_rate(0.001)
                .allow_short(allow_short)
                .max_leverage(leverage)
                .short_borrow_rate(0.10)
                .margin_interest_rate(0.10)
                .close_at_end(true)
                .build()
                .unwrap();
            let engine = BacktestEngine::new(config);
            let result = if allow_short {
                engine.run("TEST", &candles, EnterShortHold).unwrap()
            } else {
                engine.run("TEST", &candles, EnterLongHold).unwrap()
            };

            let sum_pnl: f64 = result.trades.iter().map(|t| t.pnl).sum();
            let expected = 10_000.0 + sum_pnl;
            assert!(
                (result.final_equity - expected).abs() < 1e-6,
                "final_equity {:.6} != initial + sum(pnl) {expected:.6}",
                result.final_equity,
            );
        }
    }

    #[test]
    fn margin_interest_is_charged_on_the_debit_net_of_unreinvested_dividends() {
        let candles = make_candles(&[100.0; 10]);
        let dividends = vec![Dividend::__new(4, 5.0, None)];
        let config = BacktestConfig {
            margin_interest_rate: 0.10,
            bars_per_year: 252.0,
            ..levered_config(2.0)
        };
        let result = BacktestEngine::new(config)
            .run_with_dividends("TEST", &candles, EnterLongHold, &dividends)
            .unwrap();

        let quantity = result
            .open_position
            .as_ref()
            .expect("long stays open")
            .quantity;
        // Filled at bar 1's open and charged from bar 1; the dividend is held from bar 4.
        let mut cash = 10_000.0 - quantity * 100.0;
        let mut expected = 0.0;
        for bar in 1..10 {
            let unreinvested = if bar >= 4 { quantity * 5.0 } else { 0.0 };
            let fee = (-(cash + unreinvested)).max(0.0) * 0.10 / 252.0;
            cash -= fee;
            expected += fee;
        }
        assert!(
            (result.metrics.total_financing_cost - expected).abs() < 1e-9,
            "{} != {expected}",
            result.metrics.total_financing_cost
        );
    }
}
