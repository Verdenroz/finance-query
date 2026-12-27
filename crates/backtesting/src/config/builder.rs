//! Builder for [`BacktestConfig`].

use super::{BacktestConfig, CommissionFn, PositionSizing};
use crate::error::Result;

/// Builder for BacktestConfig
#[derive(Default)]
#[non_exhaustive]
pub struct BacktestConfigBuilder {
    config: BacktestConfig,
}

impl BacktestConfigBuilder {
    /// Set initial capital
    pub fn initial_capital(mut self, capital: f64) -> Self {
        self.config.initial_capital = capital;
        self
    }

    /// Set flat commission per trade
    pub fn commission(mut self, fee: f64) -> Self {
        self.config.commission = fee;
        self
    }

    /// Set commission as a fraction of trade value (0.01 = 1%)
    pub fn commission_rate(mut self, rate: f64) -> Self {
        self.config.commission_rate = rate;
        self
    }

    /// Set slippage as a fraction of price (0.01 = 1%)
    pub fn slippage_rate(mut self, rate: f64) -> Self {
        self.config.slippage_rate = rate;
        self
    }

    /// Set position size as fraction of available equity
    pub fn position_size_fraction(mut self, fraction: f64) -> Self {
        self.config.position_size_fraction = fraction;
        self
    }

    /// Allow or disallow short selling
    pub fn allow_short(mut self, allow: bool) -> Self {
        self.config.allow_short = allow;
        self
    }

    /// Set minimum signal strength threshold
    pub fn min_signal_strength(mut self, threshold: f64) -> Self {
        self.config.min_signal_strength = threshold;
        self
    }

    /// Set stop-loss distance as a fraction (auto-exit if loss exceeds this)
    pub fn stop_loss_rate(mut self, rate: f64) -> Self {
        self.config.stop_loss_rate = Some(rate);
        self
    }

    /// Set take-profit distance as a fraction (auto-exit if profit exceeds this)
    pub fn take_profit_rate(mut self, rate: f64) -> Self {
        self.config.take_profit_rate = Some(rate);
        self
    }

    /// Set whether to close open positions at end of backtest
    pub fn close_at_end(mut self, close: bool) -> Self {
        self.config.close_at_end = close;
        self
    }

    /// Set annual risk-free rate for Sharpe/Sortino/Calmar calculations (0.0 - 1.0)
    ///
    /// Use the current T-bill rate for accurate ratios (e.g. `0.05` for 5%).
    pub fn risk_free_rate(mut self, rate: f64) -> Self {
        self.config.risk_free_rate = rate;
        self
    }

    /// Set trailing stop distance as a fraction (0.01 = 1%).
    ///
    /// For longs: exits when price drops this fraction below its peak since entry.
    /// For shorts: exits when price rises this fraction above its trough since entry.
    pub fn trailing_stop_rate(mut self, rate: f64) -> Self {
        self.config.trailing_stop_rate = Some(rate);
        self
    }

    /// Enable or disable dividend reinvestment
    ///
    /// When `true`, dividend income is reinvested (added to P&L as additional hypothetical shares).
    pub fn reinvest_dividends(mut self, reinvest: bool) -> Self {
        self.config.reinvest_dividends = reinvest;
        self
    }

    /// Set the number of bars per calendar year for annualisation.
    ///
    /// Defaults to `252.0` (US equity daily bars). Common values:
    /// - `252.0`: daily US equity
    /// - `365.0`: daily, for an asset that trades every day such as crypto
    /// - `52.0`: weekly
    /// - `12.0`: monthly
    /// - `252.0 * 7.0` (1764): hourly, seven bars in a 6.5-hour trading day
    /// - `8760.0`: hourly, trading around the clock
    pub fn bars_per_year(mut self, n: f64) -> Self {
        self.config.bars_per_year = n;
        self
    }

    /// Set bars per year for the returns paired with a benchmark; see
    /// [`BacktestConfig::benchmark_bars_per_year`].
    pub fn benchmark_bars_per_year(mut self, n: f64) -> Self {
        self.config.benchmark_bars_per_year = Some(n);
        self
    }

    /// Set symmetric bid-ask spread as a fraction of price (0.0 to 1.0).
    ///
    /// Half the spread is applied adversely on entry and half on exit,
    /// independent of [`slippage_rate`](BacktestConfig::slippage_rate).
    /// For example, `0.0002` represents a 2-basis-point spread (1 bp per side).
    pub fn spread_rate(mut self, rate: f64) -> Self {
        self.config.spread_rate = rate;
        self
    }

    /// Set the transaction tax as a fraction of trade value, applied on buys only.
    ///
    /// Models purchase taxes such as UK Stamp Duty (0.005 = 0.5 %). Applied on
    /// long entries and short covers; not applied on sells.
    pub fn transaction_tax_rate(mut self, rate: f64) -> Self {
        self.config.transaction_tax_rate = rate;
        self
    }

    /// Set a custom commission function `f(size, price) -> commission`.
    ///
    /// Replaces the flat [`commission`](BacktestConfig::commission) and
    /// fractional [`commission_rate`](BacktestConfig::commission_rate) fields.
    /// Use this to model broker-specific fee schedules.
    ///
    /// # Example
    ///
    /// ```
    /// use finance_query::backtesting::BacktestConfig;
    ///
    /// // $0.005 per share, minimum $1.00 per order
    /// let config = BacktestConfig::builder()
    ///     .commission_fn(|size, price| (size * 0.005_f64).max(1.00))
    ///     .build()
    ///     .unwrap();
    /// ```
    pub fn commission_fn<F>(mut self, f: F) -> Self
    where
        F: Fn(f64, f64) -> f64 + Send + Sync + 'static,
    {
        self.config.commission_fn = Some(CommissionFn::new(f));
        self
    }

    /// Set the maximum gross exposure as a multiple of equity.
    ///
    /// Values above `1.0` open a margin loan for the shortfall. Pair with
    /// [`margin_interest_rate`](Self::margin_interest_rate); left at zero,
    /// leverage costs nothing and inflates every levered result.
    pub fn max_leverage(mut self, leverage: f64) -> Self {
        self.config.max_leverage = leverage;
        self
    }

    /// Set the equity floor as a fraction of gross exposure (0.0 - 1.0).
    ///
    /// The engine liquidates the position when equity falls below it.
    /// Consulted for any levered position, and for a short at any leverage;
    /// an unlevered long is never checked.
    pub fn maintenance_margin_rate(mut self, rate: f64) -> Self {
        self.config.maintenance_margin_rate = rate;
        self
    }

    /// Set the annual borrow rate charged while a short position is open.
    pub fn short_borrow_rate(mut self, rate: f64) -> Self {
        self.config.short_borrow_rate = rate;
        self
    }

    /// Set the annual interest rate charged on a debit cash balance.
    pub fn margin_interest_rate(mut self, rate: f64) -> Self {
        self.config.margin_interest_rate = rate;
        self
    }

    /// Set the position sizing scheme.
    ///
    /// Schemes other than [`PositionSizing::FixedFraction`] size at or below
    /// [`position_size_fraction`](BacktestConfig::position_size_fraction), which stays the
    /// risk budget for the run.
    pub fn position_sizing(mut self, sizing: PositionSizing) -> Self {
        self.config.position_sizing = sizing;
        self
    }

    /// Build and validate the configuration
    pub fn build(self) -> Result<BacktestConfig> {
        self.config.validate()?;
        Ok(self.config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builder() {
        let config = BacktestConfig::builder()
            .initial_capital(50_000.0)
            .commission_rate(0.002)
            .allow_short(true)
            .stop_loss_rate(0.05)
            .take_profit_rate(0.10)
            .build()
            .unwrap();

        assert_eq!(config.initial_capital, 50_000.0);
        assert_eq!(config.commission_rate, 0.002);
        assert!(config.allow_short);
        assert_eq!(config.stop_loss_rate, Some(0.05));
        assert_eq!(config.take_profit_rate, Some(0.10));
    }

    #[test]
    fn test_trailing_stop() {
        let config = BacktestConfig::builder()
            .trailing_stop_rate(0.05)
            .build()
            .unwrap();
        assert_eq!(config.trailing_stop_rate, Some(0.05));

        // Out-of-range should fail
        assert!(
            BacktestConfig::builder()
                .trailing_stop_rate(1.5)
                .build()
                .is_err()
        );
    }
}
