//! Backtest configuration.

mod builder;
mod costs;
mod sizing;

use serde::{Deserialize, Serialize};

use super::error::{BacktestError, Result};

pub use builder::BacktestConfigBuilder;
pub use costs::CommissionFn;
pub use sizing::PositionSizing;
pub(crate) use sizing::SizingContext;

pub(crate) const STOP_RATE_RANGE: &str = "must be greater than 0 and at most 1";
pub(crate) const PROFIT_RATE_RANGE: &str = "must be finite and greater than 0";

pub(crate) fn is_stop_rate(rate: f64) -> bool {
    rate > 0.0 && rate <= 1.0
}

pub(crate) fn is_profit_rate(rate: f64) -> bool {
    rate.is_finite() && rate > 0.0
}

/// The range every stop-loss and trailing-stop rate shares, whether it comes
/// from the config, a signal bracket, a condition or a JSON spec.
pub(crate) fn validated_stop_rate(param: &str, rate: f64) -> Result<f64> {
    if is_stop_rate(rate) {
        Ok(rate)
    } else {
        Err(BacktestError::invalid_param(param, STOP_RATE_RANGE))
    }
}

/// The range every take-profit rate shares. A long can gain more than 100%.
pub(crate) fn validated_profit_rate(param: &str, rate: f64) -> Result<f64> {
    if is_profit_rate(rate) {
        Ok(rate)
    } else {
        Err(BacktestError::invalid_param(param, PROFIT_RATE_RANGE))
    }
}

/// Configuration for backtest execution.
///
/// Use `BacktestConfig::builder()` to construct with the builder pattern.
///
/// # Example
///
/// ```
/// use finance_query::backtesting::BacktestConfig;
///
/// let config = BacktestConfig::builder()
///     .initial_capital(50_000.0)
///     .commission_rate(0.001)
///     .slippage_rate(0.0005)
///     .allow_short(true)
///     .stop_loss_rate(0.05)
///     .take_profit_rate(0.10)
///     .build()
///     .unwrap();
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BacktestConfig {
    /// Initial portfolio capital in base currency
    pub initial_capital: f64,

    /// Commission per trade (flat fee)
    pub commission: f64,

    /// Commission as a fraction of trade value (0.01 = 1%)
    pub commission_rate: f64,

    /// Slippage as a fraction of price (0.01 = 1%)
    pub slippage_rate: f64,

    /// Position sizing: fraction of equity per trade (0.0 - 1.0)
    pub position_size_fraction: f64,

    /// Allow short selling
    pub allow_short: bool,

    /// Require signal strength threshold to trigger trades (0.0 - 1.0)
    pub min_signal_strength: f64,

    /// Stop-loss distance as a fraction (0.05 = 5%), greater than 0 and at most 1.
    /// Auto-exit if loss exceeds this.
    pub stop_loss_rate: Option<f64>,

    /// Take-profit distance as a fraction (0.10 = 10%), finite and greater than 0.
    /// Auto-exit if profit exceeds this.
    pub take_profit_rate: Option<f64>,

    /// Close any open position at end of backtest
    pub close_at_end: bool,

    /// Annual risk-free rate (0.0 - 1.0) subtracted in the Sharpe, Sortino and
    /// Martin ratios and in Jensen's alpha. Calmar uses the raw annualised
    /// return.
    ///
    /// Defaults to `0.0`. Use the current T-bill rate for accurate ratios
    /// (e.g. `0.05` for 5% annual). Converted to a per-period rate internally.
    /// Idle cash and short-sale proceeds earn nothing, so a positive rate
    /// lowers these ratios for a strategy that spends time out of the market.
    pub risk_free_rate: f64,

    /// Trailing stop distance as a fraction (0.01 = 1%), greater than 0 and at most 1.
    ///
    /// For long positions: tracks the peak (highest) price since entry and
    /// triggers an exit when the price drops this fraction below the peak.
    ///
    /// For short positions: tracks the trough (lowest) price since entry and
    /// triggers an exit when the price rises this fraction above the trough.
    ///
    /// Checked before strategy signals each bar, same as `stop_loss_rate` and
    /// `take_profit_rate`. Exit slippage is applied.
    pub trailing_stop_rate: Option<f64>,

    /// When `true`, dividend income received during a holding period is
    /// notionally reinvested: the income is included in the trade's P&L as
    /// if additional shares were purchased at the ex-date bar's open.
    ///
    /// When `false` (default), dividend income is simply added to P&L at close.
    /// In both cases the dividend amount is recorded on the `Trade` for reporting.
    pub reinvest_dividends: bool,

    /// Number of bars per calendar year.
    ///
    /// Annualises the per-bar Sharpe, Sortino, Monte Carlo Sharpe and
    /// benchmark metrics, and converts the annual risk-free, short borrow and
    /// margin interest rates to per-bar rates. `annualized_return` does not use
    /// it: it compounds over the equity curve's calendar span.
    ///
    /// Defaults to `252.0` (US equity daily bars). Set to `52.0` for weekly
    /// bars, `12.0` for monthly, or `252.0 * 7.0` (1764) for hourly bars.
    /// For an asset that trades around the clock, such as crypto, use `365.0`
    /// for daily bars and `8760.0` for hourly. `Ticker::backtest` and
    /// `Tickers::backtest` called without a config set it from the interval
    /// and the calendar the symbol trades.
    pub bars_per_year: f64,

    /// Bars per calendar year of the returns paired with a benchmark, which
    /// annualises tracking error, information ratio and Jensen's alpha.
    ///
    /// The pairs exist only on bars both series trade, so set it to the
    /// smaller of the two calendars' `bars_per_year`: 252 for daily crypto
    /// against an equity index. `None` (the default) uses [`bars_per_year`].
    /// `Ticker::backtest_with_benchmark` called without a config sets it.
    ///
    /// [`bars_per_year`]: Self::bars_per_year
    pub benchmark_bars_per_year: Option<f64>,

    // ── Broker simulation ────────────────────────────────────────────────────
    /// Symmetric bid-ask spread as a fraction of price (0.0 to 1.0).
    ///
    /// On each fill, half the spread widens the entry price adversely and
    /// half widens the exit price adversely (independent of [`slippage_rate`],
    /// which models directional market impact). For example, a `0.0002` spread
    /// (2 bps) costs 1 bp on entry and 1 bp on exit.
    ///
    /// Defaults to `0.0`.
    ///
    /// [`slippage_rate`]: Self::slippage_rate
    pub spread_rate: f64,

    /// Transaction tax as a fraction of trade value, applied on buy orders
    /// only (0.0 to 1.0).
    ///
    /// Models jurisdiction-specific purchase taxes such as the UK Stamp Duty
    /// Reserve Tax (0.5 %). Applied on:
    /// - Long entries (buying shares)
    /// - Short exits (covering the short, i.e. buying to close)
    ///
    /// Defaults to `0.0`.
    pub transaction_tax_rate: f64,

    /// Custom commission function `f(size, price) -> commission`.
    ///
    /// When `Some`, replaces the flat [`commission`] + fractional
    /// [`commission_rate`] fields. The function receives the fill quantity
    /// (`size`) and the fill price (`price`) and must return the total
    /// commission amount in the same currency as [`initial_capital`].
    ///
    /// Not serialized: reconstruct after deserialization if needed.
    ///
    /// [`commission`]: Self::commission
    /// [`commission_rate`]: Self::commission_rate
    /// [`initial_capital`]: Self::initial_capital
    #[serde(skip)]
    pub commission_fn: Option<CommissionFn>,

    /// Maximum gross exposure as a multiple of equity.
    ///
    /// `1.0` (the default) is a cash account: an entry can commit at most the
    /// available equity. Above `1.0` the shortfall is a margin loan, charged at
    /// [`margin_interest_rate`] and subject to [`maintenance_margin_rate`]. A
    /// short credits its proceeds to cash, so it pays [`short_borrow_rate`]
    /// rather than margin interest at any leverage.
    ///
    /// [`margin_interest_rate`]: Self::margin_interest_rate
    /// [`maintenance_margin_rate`]: Self::maintenance_margin_rate
    /// [`short_borrow_rate`]: Self::short_borrow_rate
    #[serde(default = "default_max_leverage")]
    pub max_leverage: f64,

    /// Equity floor as a fraction of gross exposure, below which the broker
    /// liquidates the position (0.0 - 1.0).
    ///
    /// Consulted for any levered position, and for a short at any leverage: a
    /// short's exposure grows as price rises while its equity falls, so it can
    /// breach the floor without a margin loan. An unlevered long cannot.
    ///
    /// [`max_leverage`]: Self::max_leverage
    #[serde(default = "default_maintenance_margin_rate")]
    pub maintenance_margin_rate: f64,

    /// Annual rate charged on the value of borrowed shares while a short
    /// position is open (0.0 - 1.0).
    ///
    /// Prorated per bar by [`bars_per_year`]. Defaults to `0.0`.
    ///
    /// [`bars_per_year`]: Self::bars_per_year
    #[serde(default)]
    pub short_borrow_rate: f64,

    /// Annual rate charged on a debit cash balance (0.0 - 1.0).
    ///
    /// A leveraged long drives cash negative; that shortfall, less dividends
    /// credited to open positions and not reinvested, is the margin loan.
    /// Prorated per bar by [`bars_per_year`]. Defaults to `0.0`, which
    /// makes leverage free and will flatter any leveraged strategy.
    ///
    /// [`bars_per_year`]: Self::bars_per_year
    #[serde(default)]
    pub margin_interest_rate: f64,

    /// Scheme used to size each entry.
    ///
    /// Defaults to [`PositionSizing::FixedFraction`], which commits
    /// [`position_size_fraction`] of equity. Every other scheme treats that field as
    /// a ceiling and sizes at or below it.
    ///
    /// [`position_size_fraction`]: Self::position_size_fraction
    #[serde(default)]
    pub position_sizing: PositionSizing,
}

fn default_max_leverage() -> f64 {
    1.0
}

fn default_maintenance_margin_rate() -> f64 {
    0.25
}

impl Default for BacktestConfig {
    fn default() -> Self {
        Self {
            initial_capital: 10_000.0,
            commission: 0.0,
            commission_rate: 0.001,      // 0.1% per trade
            slippage_rate: 0.001,        // 0.1% slippage
            position_size_fraction: 1.0, // Use 100% of available capital
            allow_short: false,
            min_signal_strength: 0.0,
            stop_loss_rate: None,
            take_profit_rate: None,
            close_at_end: true,
            risk_free_rate: 0.0,
            trailing_stop_rate: None,
            reinvest_dividends: false,
            bars_per_year: 252.0,
            benchmark_bars_per_year: None,
            spread_rate: 0.0,
            transaction_tax_rate: 0.0,
            commission_fn: None,
            max_leverage: default_max_leverage(),
            maintenance_margin_rate: default_maintenance_margin_rate(),
            short_borrow_rate: 0.0,
            margin_interest_rate: 0.0,
            position_sizing: PositionSizing::default(),
        }
    }
}

impl BacktestConfig {
    /// Create a zero-cost configuration with no commission, slippage, spread, or tax.
    ///
    /// Useful for unit tests and frictionless benchmark comparisons.
    /// All other fields use the same defaults as [`BacktestConfig::default()`].
    pub fn zero_cost() -> Self {
        Self {
            commission: 0.0,
            commission_rate: 0.0,
            slippage_rate: 0.0,
            spread_rate: 0.0,
            transaction_tax_rate: 0.0,
            commission_fn: None,
            ..Default::default()
        }
    }

    /// Create a new builder
    pub fn builder() -> BacktestConfigBuilder {
        BacktestConfigBuilder::default()
    }

    /// Validate configuration parameters
    pub fn validate(&self) -> Result<()> {
        if !self.initial_capital.is_finite() || self.initial_capital <= 0.0 {
            return Err(BacktestError::invalid_param(
                "initial_capital",
                "must be finite and positive",
            ));
        }

        if !self.commission.is_finite() || self.commission < 0.0 {
            return Err(BacktestError::invalid_param(
                "commission",
                "must be finite and cannot be negative",
            ));
        }

        if !(0.0..=1.0).contains(&self.commission_rate) {
            return Err(BacktestError::invalid_param(
                "commission_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        if !(0.0..=1.0).contains(&self.slippage_rate) {
            return Err(BacktestError::invalid_param(
                "slippage_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        if !(self.position_size_fraction > 0.0 && self.position_size_fraction <= 1.0) {
            return Err(BacktestError::invalid_param(
                "position_size_fraction",
                "must be between 0.0 (exclusive) and 1.0 (inclusive)",
            ));
        }

        if !(0.0..=1.0).contains(&self.min_signal_strength) {
            return Err(BacktestError::invalid_param(
                "min_signal_strength",
                "must be between 0.0 and 1.0",
            ));
        }

        if let Some(rate) = self.stop_loss_rate {
            validated_stop_rate("stop_loss_rate", rate)?;
        }

        if let Some(rate) = self.take_profit_rate {
            validated_profit_rate("take_profit_rate", rate)?;
        }

        if !(0.0..=1.0).contains(&self.risk_free_rate) {
            return Err(BacktestError::invalid_param(
                "risk_free_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        if let Some(rate) = self.trailing_stop_rate {
            validated_stop_rate("trailing_stop_rate", rate)?;
        }

        if !self.bars_per_year.is_finite() || self.bars_per_year <= 0.0 {
            return Err(BacktestError::invalid_param(
                "bars_per_year",
                "must be finite and positive (e.g. 252 for daily, 52 for weekly)",
            ));
        }

        if let Some(bars_per_year) = self.benchmark_bars_per_year
            && !(bars_per_year.is_finite() && bars_per_year > 0.0)
        {
            return Err(BacktestError::invalid_param(
                "benchmark_bars_per_year",
                "must be finite and positive",
            ));
        }

        if !(0.0..=1.0).contains(&self.spread_rate) {
            return Err(BacktestError::invalid_param(
                "spread_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        if !(0.0..=1.0).contains(&self.transaction_tax_rate) {
            return Err(BacktestError::invalid_param(
                "transaction_tax_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        if !self.max_leverage.is_finite() || self.max_leverage < 1.0 {
            return Err(BacktestError::invalid_param(
                "max_leverage",
                "must be finite and at least 1.0",
            ));
        }

        if !(0.0..=1.0).contains(&self.maintenance_margin_rate) {
            return Err(BacktestError::invalid_param(
                "maintenance_margin_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        if (self.max_leverage > 1.0 || self.allow_short)
            && self.max_leverage * self.maintenance_margin_rate >= 1.0
        {
            return Err(BacktestError::invalid_param(
                "max_leverage",
                "leverage times maintenance_margin_rate must be below 1.0, or a \
                 full-size entry (levered, or short at any leverage) is \
                 liquidated on the bar after it opens",
            ));
        }

        if !(0.0..=1.0).contains(&self.short_borrow_rate) {
            return Err(BacktestError::invalid_param(
                "short_borrow_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        if !(0.0..=1.0).contains(&self.margin_interest_rate) {
            return Err(BacktestError::invalid_param(
                "margin_interest_rate",
                "must be between 0.0 and 1.0",
            ));
        }

        self.validate_position_sizing()?;

        Ok(())
    }

    fn validate_position_sizing(&self) -> Result<()> {
        match self.position_sizing {
            PositionSizing::FixedFraction => {}
            PositionSizing::Atr {
                risk_fraction,
                atr_period,
                atr_multiple,
            } => {
                if !(0.0..=1.0).contains(&risk_fraction) {
                    return Err(BacktestError::invalid_param(
                        "position_sizing.risk_fraction",
                        "must be between 0.0 and 1.0",
                    ));
                }
                if atr_period == 0 {
                    return Err(BacktestError::invalid_param(
                        "position_sizing.atr_period",
                        "must be at least 1",
                    ));
                }
                if !atr_multiple.is_finite() || atr_multiple <= 0.0 {
                    return Err(BacktestError::invalid_param(
                        "position_sizing.atr_multiple",
                        "must be finite and positive",
                    ));
                }
            }
            PositionSizing::VolatilityTarget {
                target_vol,
                lookback,
            } => {
                if !(0.0..=1.0).contains(&target_vol) {
                    return Err(BacktestError::invalid_param(
                        "position_sizing.target_vol",
                        "must be between 0.0 and 1.0",
                    ));
                }
                if lookback < 2 {
                    return Err(BacktestError::invalid_param(
                        "position_sizing.lookback",
                        "must be at least 2",
                    ));
                }
            }
            PositionSizing::FractionalKelly {
                kelly_fraction,
                lookback_trades,
            } => {
                if !(0.0..=1.0).contains(&kelly_fraction) {
                    return Err(BacktestError::invalid_param(
                        "position_sizing.kelly_fraction",
                        "must be between 0.0 and 1.0",
                    ));
                }
                if lookback_trades == 0 {
                    return Err(BacktestError::invalid_param(
                        "position_sizing.lookback_trades",
                        "must be at least 1",
                    ));
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = BacktestConfig::default();
        assert_eq!(config.initial_capital, 10_000.0);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_leverage_rejected_when_it_cannot_survive_its_own_entry() {
        let levered = |leverage: f64, maintenance: f64| {
            BacktestConfig::builder()
                .max_leverage(leverage)
                .maintenance_margin_rate(maintenance)
                .build()
        };

        assert!(levered(5.0, 0.25).is_err());
        assert!(levered(4.0, 0.25).is_err());
        assert!(levered(3.0, 0.25).is_ok());
        assert!(levered(1.0, 1.0).is_ok());

        assert!(
            BacktestConfig::builder()
                .max_leverage(1.0)
                .maintenance_margin_rate(1.0)
                .allow_short(true)
                .build()
                .is_err()
        );
    }

    #[test]
    fn test_position_sizing_validation_failures() {
        let sizing = |s: PositionSizing| BacktestConfig::builder().position_sizing(s).build();

        assert!(
            sizing(PositionSizing::Atr {
                risk_fraction: 0.02,
                atr_period: 0,
                atr_multiple: 2.0,
            })
            .is_err()
        );
        assert!(
            sizing(PositionSizing::Atr {
                risk_fraction: -0.01,
                atr_period: 14,
                atr_multiple: 2.0,
            })
            .is_err()
        );
        assert!(
            sizing(PositionSizing::Atr {
                risk_fraction: 0.02,
                atr_period: 14,
                atr_multiple: 0.0,
            })
            .is_err()
        );
        assert!(
            sizing(PositionSizing::VolatilityTarget {
                target_vol: 0.01,
                lookback: 1,
            })
            .is_err()
        );
        assert!(
            sizing(PositionSizing::FractionalKelly {
                kelly_fraction: 0.5,
                lookback_trades: 0,
            })
            .is_err()
        );
        assert!(
            sizing(PositionSizing::FractionalKelly {
                kelly_fraction: -0.5,
                lookback_trades: 20,
            })
            .is_err()
        );
        assert!(
            sizing(PositionSizing::Atr {
                risk_fraction: 0.02,
                atr_period: 14,
                atr_multiple: 2.0,
            })
            .is_ok()
        );
    }

    #[test]
    fn stop_rates_must_be_above_zero_and_at_most_one() {
        let build = |b: BacktestConfigBuilder| b.build();
        for rate in [0.0, -0.05, 1.5, f64::NAN, f64::INFINITY] {
            assert!(build(BacktestConfig::builder().stop_loss_rate(rate)).is_err());
            assert!(build(BacktestConfig::builder().trailing_stop_rate(rate)).is_err());
        }
        assert!(
            build(
                BacktestConfig::builder()
                    .stop_loss_rate(1.0)
                    .trailing_stop_rate(1.0)
            )
            .is_ok()
        );
    }

    #[test]
    fn take_profit_rate_must_be_finite_and_above_zero() {
        for rate in [0.0, -0.05, f64::NAN, f64::INFINITY] {
            assert!(
                BacktestConfig::builder()
                    .take_profit_rate(rate)
                    .build()
                    .is_err()
            );
        }
        assert!(
            BacktestConfig::builder()
                .take_profit_rate(1.5)
                .build()
                .is_ok()
        );
    }

    #[test]
    fn test_validation_failures() {
        assert!(
            BacktestConfig::builder()
                .initial_capital(-100.0)
                .build()
                .is_err()
        );

        assert!(
            BacktestConfig::builder()
                .commission_rate(1.5)
                .build()
                .is_err()
        );

        assert!(
            BacktestConfig::builder()
                .stop_loss_rate(2.0)
                .build()
                .is_err()
        );
    }

    #[test]
    fn test_risk_free_rate() {
        let config = BacktestConfig::builder()
            .risk_free_rate(0.05)
            .build()
            .unwrap();
        assert!((config.risk_free_rate - 0.05).abs() < f64::EPSILON);

        // Out-of-range should fail
        assert!(
            BacktestConfig::builder()
                .risk_free_rate(1.5)
                .build()
                .is_err()
        );
    }

    #[test]
    fn test_position_size_zero_rejected() {
        assert!(
            BacktestConfig::builder()
                .position_size_fraction(0.0)
                .build()
                .is_err()
        );
    }

    #[test]
    fn test_bars_per_year_validation() {
        // Default is 252
        let config = BacktestConfig::default();
        assert!((config.bars_per_year - 252.0).abs() < f64::EPSILON);
        assert!(config.validate().is_ok());

        // Valid custom value
        let config = BacktestConfig::builder()
            .bars_per_year(52.0)
            .build()
            .unwrap();
        assert!((config.bars_per_year - 52.0).abs() < f64::EPSILON);

        // Zero must be rejected
        assert!(
            BacktestConfig::builder()
                .bars_per_year(0.0)
                .build()
                .is_err()
        );

        // Negative must be rejected
        assert!(
            BacktestConfig::builder()
                .bars_per_year(-1.0)
                .build()
                .is_err()
        );
    }

    #[test]
    fn benchmark_bars_per_year_must_be_positive() {
        for bad in [0.0, -1.0, f64::NAN] {
            let built = BacktestConfig::builder()
                .benchmark_bars_per_year(bad)
                .build();
            assert!(built.is_err(), "{bad}");
        }
        let config = BacktestConfig::builder()
            .benchmark_bars_per_year(252.0)
            .build()
            .unwrap();
        assert_eq!(config.benchmark_bars_per_year, Some(252.0));
    }

    #[test]
    fn test_spread_validation() {
        assert!(BacktestConfig::builder().spread_rate(1.5).build().is_err());
        assert!(
            BacktestConfig::builder()
                .spread_rate(-0.01)
                .build()
                .is_err()
        );
        assert!(BacktestConfig::builder().spread_rate(0.0).build().is_ok());
        assert!(BacktestConfig::builder().spread_rate(1.0).build().is_ok());
    }

    #[test]
    fn test_transaction_tax_validation() {
        assert!(
            BacktestConfig::builder()
                .transaction_tax_rate(1.5)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .transaction_tax_rate(-0.001)
                .build()
                .is_err()
        );
    }

    #[test]
    fn test_margin_defaults_are_a_cash_account() {
        let config = BacktestConfig::default();
        assert_eq!(config.max_leverage, 1.0);
        assert_eq!(config.maintenance_margin_rate, 0.25);
        assert_eq!(config.short_borrow_rate, 0.0);
        assert_eq!(config.margin_interest_rate, 0.0);
        assert_eq!(config.position_sizing, PositionSizing::FixedFraction);
    }

    #[test]
    fn test_margin_field_validation() {
        assert!(BacktestConfig::builder().max_leverage(0.5).build().is_err());
        assert!(
            BacktestConfig::builder()
                .max_leverage(f64::NAN)
                .build()
                .is_err()
        );
        assert!(BacktestConfig::builder().max_leverage(3.0).build().is_ok());

        assert!(
            BacktestConfig::builder()
                .maintenance_margin_rate(1.5)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .short_borrow_rate(-0.01)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .margin_interest_rate(1.5)
                .build()
                .is_err()
        );
    }

    #[test]
    fn test_non_finite_fields_rejected() {
        assert!(
            BacktestConfig::builder()
                .initial_capital(f64::NAN)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .initial_capital(f64::INFINITY)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .commission(f64::NAN)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .commission(f64::INFINITY)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .position_size_fraction(f64::NAN)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .bars_per_year(f64::NAN)
                .build()
                .is_err()
        );
        assert!(
            BacktestConfig::builder()
                .bars_per_year(f64::INFINITY)
                .build()
                .is_err()
        );
    }

    #[test]
    fn test_config_without_margin_fields_deserializes_to_defaults() {
        let json = serde_json::json!({
            "initialCapital": 10_000.0,
            "commission": 0.0,
            "commissionRate": 0.001,
            "slippageRate": 0.001,
            "positionSizeFraction": 1.0,
            "maxPositions": 1,
            "allowShort": false,
            "minSignalStrength": 0.0,
            "stopLossRate": null,
            "takeProfitRate": null,
            "closeAtEnd": true,
            "riskFreeRate": 0.0,
            "trailingStopRate": null,
            "reinvestDividends": false,
            "barsPerYear": 252.0,
            "spreadRate": 0.0,
            "transactionTaxRate": 0.0,
        });
        let config: BacktestConfig = serde_json::from_value(json).unwrap();
        assert_eq!(config.max_leverage, 1.0);
        assert_eq!(config.maintenance_margin_rate, 0.25);
        assert_eq!(config.short_borrow_rate, 0.0);
        assert_eq!(config.margin_interest_rate, 0.0);
        assert_eq!(config.position_sizing, PositionSizing::FixedFraction);
    }

    #[test]
    fn test_zero_cost_clears_new_fields() {
        let config = BacktestConfig::zero_cost();
        assert_eq!(config.spread_rate, 0.0);
        assert_eq!(config.transaction_tax_rate, 0.0);
        assert!(config.commission_fn.is_none());
    }
}
