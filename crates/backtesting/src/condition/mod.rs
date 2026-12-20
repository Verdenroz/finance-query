//! Condition system for building strategy entry/exit rules.
//!
//! This module provides a composable way to define trading conditions
//! using indicator references and comparison operations.
//!
//! # Example
//!
//! ```ignore
//! use finance_query::backtesting::refs::*;
//! use finance_query::backtesting::condition::*;
//!
//! // Simple condition
//! let oversold = rsi(14).below(30.0);
//!
//! // Compound conditions
//! let entry = rsi(14).crosses_below(30.0)
//!     .and(price().above(sma(200)));
//!
//! let exit = rsi(14).crosses_above(70.0)
//!     .or(stop_loss(0.05));
//! ```

mod comparison;
mod composite;
mod threshold;

pub use comparison::*;
pub use composite::*;
pub use threshold::*;

use finance_query_types::constants::Interval;
use finance_query_types::indicators::Indicator;

use super::error::Result;
use super::indicator::CustomSeries;
use super::strategy::StrategyContext;

/// Drop repeated indicators, keeping the first occurrence of each.
pub(crate) fn dedup_indicators(indicators: Vec<Indicator>) -> Vec<Indicator> {
    let mut unique: Vec<Indicator> = Vec::with_capacity(indicators.len());
    for indicator in indicators {
        if !unique.contains(&indicator) {
            unique.push(indicator);
        }
    }
    unique
}

/// Describes an indicator that must be pre-computed on a resampled (HTF) candle series.
///
/// Returned by [`Condition::htf_requirements`] and processed by the engine to build
/// stretched arrays stored under `htf_key`, read with `ctx.indicator(key)`.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct HtfIndicatorSpec {
    /// Target higher timeframe interval.
    pub interval: Interval,
    /// Key under which the stretched value is stored (e.g. `"htf_1wk_sma_20"`).
    pub htf_key: String,
    /// Key the inner condition looks up (e.g. `"sma_20"`).
    pub base_key: String,
    /// Indicator to compute on the resampled HTF candles.
    pub indicator: Indicator,
    /// UTC offset in seconds for the exchange whose candles are being resampled.
    ///
    /// Passed to [`resample`] so that weekly/monthly bucket boundaries align with
    /// the exchange's local calendar rather than UTC. Use
    /// [`Region::utc_offset_secs`] to obtain the correct value, or `0` for UTC.
    ///
    /// [`resample`]: crate::resample::resample
    /// [`Region::utc_offset_secs`]: https://docs.rs/finance-query/latest/finance_query/enum.Region.html#method.utc_offset_secs
    pub utc_offset_secs: i64,
}

/// A condition that can be evaluated on each candle.
///
/// Conditions are the building blocks of trading strategies.
/// They can be combined using `and()`, `or()`, and `not()` operations.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::condition::Condition;
///
/// fn my_custom_condition(ctx: &StrategyContext) -> bool {
///     // Custom logic here
///     true
/// }
/// ```
pub trait Condition: Clone + Send + Sync + 'static {
    /// Evaluate the condition with the current strategy context.
    ///
    /// Returns `true` if the condition is met, `false` otherwise.
    fn evaluate(&self, ctx: &StrategyContext) -> bool;

    /// Get the indicators required by this condition.
    ///
    /// The backtest engine will pre-compute these indicators
    /// before running the strategy.
    fn required_indicators(&self) -> Vec<Indicator>;

    /// Calls `visit` with each key this condition reads from the engine's
    /// series map.
    ///
    /// The engine checks each one exists before the run, so a reference whose
    /// key no required indicator produces fails loudly instead of reading
    /// `None` on every bar. Defaults to none.
    fn series_keys(&self, _visit: &mut dyn FnMut(&str)) {}

    /// Get any higher-timeframe indicators required by this condition.
    ///
    /// The engine resamples candles to each unique interval, computes the
    /// listed indicators on the resampled data, and stores stretched
    /// (base-timeframe-length) arrays under the `htf_key` names, read with
    /// `ctx.indicator(key)`.  [`HtfCondition`](crate::refs::HtfCondition)
    /// implements this automatically; all other conditions return `vec![]`.
    fn htf_requirements(&self) -> Vec<HtfIndicatorSpec> {
        vec![]
    }

    /// Get the custom indicator series required by this condition.
    ///
    /// The engine computes each series once before the simulation loop and
    /// stores it under [`CustomSeries::key`]. Series must be listed after any
    /// series they are derived from.
    fn custom_indicators(&self) -> Vec<CustomSeries> {
        Vec::new()
    }

    /// Whether this condition reads [`StrategyContext::extremes`].
    ///
    /// The engine folds the running peak/trough per bar only when some condition
    /// says it needs it, so a strategy without a trailing condition pays nothing.
    /// A condition that returns `false` but reads `ctx.extremes` anyway still
    /// gets a correct answer. The read falls back to scanning from the entry
    /// bar, but pays the O(bars²) cost this flag exists to avoid.
    ///
    /// [`StrategyContext::extremes`]: crate::StrategyContext::extremes
    fn tracks_position_extremes(&self) -> bool {
        false
    }

    /// Check this condition's parameters before a run.
    ///
    /// The engine calls this once, before the first bar, for every condition
    /// in a [`StrategyBuilder`](crate::StrategyBuilder) strategy. Defaults to
    /// accepting any parameters.
    ///
    /// # Errors
    /// An invalid parameter stops the run and is returned from the engine.
    fn validate(&self) -> Result<()> {
        Ok(())
    }

    /// Bars of history this condition needs before every reference it reads
    /// has a value: one past the first bar where all of them are defined.
    ///
    /// The default covers the built-in and custom series it requires.
    /// Conditions over references that look back over candles on their own,
    /// such as `relative_volume`, report those references' warmup, so
    /// [`StrategyBuilder`](crate::StrategyBuilder) waits for them too.
    fn warmup_bars(&self) -> usize {
        let built_in = self
            .required_indicators()
            .iter()
            .map(Indicator::warmup_bars)
            .max()
            .unwrap_or(0);
        let custom = self
            .custom_indicators()
            .iter()
            .map(CustomSeries::warmup_bars)
            .max()
            .unwrap_or(0);
        built_in.max(custom)
    }

    /// Get a human-readable description of this condition.
    ///
    /// This is used for logging, debugging, and signal reporting.
    fn description(&self) -> String;

    /// Combine this condition with another using AND logic.
    ///
    /// The resulting condition is true only when both conditions are true.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let entry = rsi(14).below(30.0).and(price().above(sma(200)));
    /// ```
    fn and<C: Condition>(self, other: C) -> And<Self, C>
    where
        Self: Sized,
    {
        And::new(self, other)
    }

    /// Combine this condition with another using OR logic.
    ///
    /// The resulting condition is true when either condition is true.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let exit = rsi(14).above(70.0).or(stop_loss(0.05));
    /// ```
    fn or<C: Condition>(self, other: C) -> Or<Self, C>
    where
        Self: Sized,
    {
        Or::new(self, other)
    }

    /// Negate this condition.
    ///
    /// The resulting condition is true when this condition is false.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let not_overbought = rsi(14).above(70.0).not();
    /// ```
    fn not(self) -> Not<Self>
    where
        Self: Sized,
    {
        Not::new(self)
    }
}

/// A condition that always returns the same value.
///
/// Useful for testing or as a placeholder.
#[derive(Debug, Clone, Copy)]
pub struct ConstantCondition(bool);

impl ConstantCondition {
    /// Create a condition that always returns true.
    pub fn always_true() -> Self {
        Self(true)
    }

    /// Create a condition that always returns false.
    pub fn always_false() -> Self {
        Self(false)
    }
}

impl Condition for ConstantCondition {
    fn evaluate(&self, _ctx: &StrategyContext) -> bool {
        self.0
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn description(&self) -> String {
        if self.0 {
            "always true".to_string()
        } else {
            "always false".to_string()
        }
    }
}

/// Convenience function to create a condition that always returns true.
#[inline]
pub fn always_true() -> ConstantCondition {
    ConstantCondition::always_true()
}

/// Convenience function to create a condition that always returns false.
#[inline]
pub fn always_false() -> ConstantCondition {
    ConstantCondition::always_false()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constant_conditions() {
        assert_eq!(always_true().description(), "always true");
        assert_eq!(always_false().description(), "always false");
    }
}
