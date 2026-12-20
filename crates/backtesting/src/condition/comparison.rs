//! Comparison conditions for indicator references.
//!
//! This module provides conditions that compare indicator values
//! against thresholds or other indicators.

use crate::indicator::CustomSeries;
use crate::refs::{IndicatorRef, IntoRef};
use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::Condition;

// ============================================================================
// COMPARISONS
// ============================================================================

/// Sized exactly, since the engine builds one per signal.
fn describe(left: &str, op: &str, right: &str) -> String {
    let mut text = String::with_capacity(left.len() + op.len() + right.len() + 2);
    text.push_str(left);
    text.push(' ');
    text.push_str(op);
    text.push(' ');
    text.push_str(right);
    text
}

/// Condition: indicator is above another reference or a constant.
#[derive(Clone)]
pub struct Above<R1: IndicatorRef, R2: IndicatorRef> {
    indicator: R1,
    other: R2,
}

impl<R1: IndicatorRef, R2: IndicatorRef> Above<R1, R2> {
    /// Create a new Above condition against a reference or an `f64`
    /// constant.
    pub fn new<O: IntoRef<Ref = R2>>(indicator: R1, other: O) -> Self {
        Self {
            indicator,
            other: other.into_ref(),
        }
    }
}

impl<R1: IndicatorRef, R2: IndicatorRef> Condition for Above<R1, R2> {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        match (self.indicator.value(ctx), self.other.value(ctx)) {
            (Some(a), Some(b)) => a > b,
            _ => false,
        }
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        let mut indicators = self.indicator.required_indicators();
        indicators.extend(self.other.required_indicators());
        indicators
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        let mut specs = self.indicator.custom_indicators();
        specs.extend(self.other.custom_indicators());
        specs
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.indicator.series_keys(visit);
        self.other.series_keys(visit);
    }

    fn warmup_bars(&self) -> usize {
        self.indicator.warmup_bars().max(self.other.warmup_bars())
    }

    fn description(&self) -> String {
        describe(self.indicator.key(), ">", self.other.key())
    }
}

/// Condition: indicator is below another reference or a constant.
#[derive(Clone)]
pub struct Below<R1: IndicatorRef, R2: IndicatorRef> {
    indicator: R1,
    other: R2,
}

impl<R1: IndicatorRef, R2: IndicatorRef> Below<R1, R2> {
    /// Create a new Below condition against a reference or an `f64`
    /// constant.
    pub fn new<O: IntoRef<Ref = R2>>(indicator: R1, other: O) -> Self {
        Self {
            indicator,
            other: other.into_ref(),
        }
    }
}

impl<R1: IndicatorRef, R2: IndicatorRef> Condition for Below<R1, R2> {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        match (self.indicator.value(ctx), self.other.value(ctx)) {
            (Some(a), Some(b)) => a < b,
            _ => false,
        }
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        let mut indicators = self.indicator.required_indicators();
        indicators.extend(self.other.required_indicators());
        indicators
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        let mut specs = self.indicator.custom_indicators();
        specs.extend(self.other.custom_indicators());
        specs
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.indicator.series_keys(visit);
        self.other.series_keys(visit);
    }

    fn warmup_bars(&self) -> usize {
        self.indicator.warmup_bars().max(self.other.warmup_bars())
    }

    fn description(&self) -> String {
        describe(self.indicator.key(), "<", self.other.key())
    }
}

/// Condition: indicator crosses above another reference or a constant.
///
/// True when the indicator was at or below the other on the previous bar
/// (`prev <= other_prev`) and is strictly above it on the current bar
/// (`curr > other_curr`). The inclusive previous-bar test prevents missing a
/// crossover when the two touch exactly before separating.
#[derive(Clone)]
pub struct CrossesAbove<R1: IndicatorRef, R2: IndicatorRef> {
    indicator: R1,
    other: R2,
}

impl<R1: IndicatorRef, R2: IndicatorRef> CrossesAbove<R1, R2> {
    /// Create a new CrossesAbove condition against a reference or an `f64`
    /// constant.
    pub fn new<O: IntoRef<Ref = R2>>(indicator: R1, other: O) -> Self {
        Self {
            indicator,
            other: other.into_ref(),
        }
    }
}

impl<R1: IndicatorRef, R2: IndicatorRef> Condition for CrossesAbove<R1, R2> {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        match (
            self.indicator.value(ctx),
            self.other.value(ctx),
            self.indicator.prev_value(ctx),
            self.other.prev_value(ctx),
        ) {
            (Some(now), Some(other_now), Some(prev), Some(other_prev)) => {
                prev <= other_prev && now > other_now
            }
            _ => false,
        }
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        let mut indicators = self.indicator.required_indicators();
        indicators.extend(self.other.required_indicators());
        indicators
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        let mut specs = self.indicator.custom_indicators();
        specs.extend(self.other.custom_indicators());
        specs
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.indicator.series_keys(visit);
        self.other.series_keys(visit);
    }

    fn warmup_bars(&self) -> usize {
        self.indicator.warmup_bars().max(self.other.warmup_bars())
    }

    fn description(&self) -> String {
        describe(self.indicator.key(), "crosses above", self.other.key())
    }
}

/// Condition: indicator crosses below another reference or a constant.
///
/// True when the indicator was at or above the other on the previous bar
/// (`prev >= other_prev`) and is strictly below it on the current bar
/// (`curr < other_curr`). The inclusive previous-bar test prevents missing a
/// crossover when the two touch exactly before separating.
#[derive(Clone)]
pub struct CrossesBelow<R1: IndicatorRef, R2: IndicatorRef> {
    indicator: R1,
    other: R2,
}

impl<R1: IndicatorRef, R2: IndicatorRef> CrossesBelow<R1, R2> {
    /// Create a new CrossesBelow condition against a reference or an `f64`
    /// constant.
    pub fn new<O: IntoRef<Ref = R2>>(indicator: R1, other: O) -> Self {
        Self {
            indicator,
            other: other.into_ref(),
        }
    }
}

impl<R1: IndicatorRef, R2: IndicatorRef> Condition for CrossesBelow<R1, R2> {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        match (
            self.indicator.value(ctx),
            self.other.value(ctx),
            self.indicator.prev_value(ctx),
            self.other.prev_value(ctx),
        ) {
            (Some(now), Some(other_now), Some(prev), Some(other_prev)) => {
                prev >= other_prev && now < other_now
            }
            _ => false,
        }
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        let mut indicators = self.indicator.required_indicators();
        indicators.extend(self.other.required_indicators());
        indicators
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        let mut specs = self.indicator.custom_indicators();
        specs.extend(self.other.custom_indicators());
        specs
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.indicator.series_keys(visit);
        self.other.series_keys(visit);
    }

    fn warmup_bars(&self) -> usize {
        self.indicator.warmup_bars().max(self.other.warmup_bars())
    }

    fn description(&self) -> String {
        describe(self.indicator.key(), "crosses below", self.other.key())
    }
}

/// Condition: indicator is between two thresholds.
///
/// True when `low <= value <= high`.
#[derive(Clone)]
pub struct Between<R: IndicatorRef> {
    indicator: R,
    low: f64,
    high: f64,
}

impl<R: IndicatorRef> Between<R> {
    /// Create a new Between condition.
    pub fn new(indicator: R, low: f64, high: f64) -> Self {
        Self {
            indicator,
            low,
            high,
        }
    }
}

impl<R: IndicatorRef> Condition for Between<R> {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        self.indicator
            .value(ctx)
            .map(|v| (self.low..=self.high).contains(&v))
            .unwrap_or(false)
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.indicator.required_indicators()
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        self.indicator.custom_indicators()
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.indicator.series_keys(visit);
    }

    fn warmup_bars(&self) -> usize {
        self.indicator.warmup_bars()
    }

    fn description(&self) -> String {
        format!(
            "{:.2} <= {} <= {:.2}",
            self.low,
            self.indicator.key(),
            self.high
        )
    }
}

/// Condition: indicator equals a value (within tolerance).
#[derive(Clone)]
pub struct Equals<R: IndicatorRef> {
    indicator: R,
    value: f64,
    tolerance: f64,
}

impl<R: IndicatorRef> Equals<R> {
    /// Create a new Equals condition.
    pub fn new(indicator: R, value: f64, tolerance: f64) -> Self {
        Self {
            indicator,
            value,
            tolerance,
        }
    }
}

impl<R: IndicatorRef> Condition for Equals<R> {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        self.indicator
            .value(ctx)
            .map(|v| (v - self.value).abs() <= self.tolerance)
            .unwrap_or(false)
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.indicator.required_indicators()
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        self.indicator.custom_indicators()
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.indicator.series_keys(visit);
    }

    fn warmup_bars(&self) -> usize {
        self.indicator.warmup_bars()
    }

    fn description(&self) -> String {
        format!(
            "{} ≈ {:.2} (±{:.4})",
            self.indicator.key(),
            self.value,
            self.tolerance
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refs::{price, rsi, sma};
    use finance_query_types::Candle;
    use finance_query_types::indicators::SeriesMap;

    #[test]
    fn test_above_description() {
        let cond = Above::new(rsi(14), 70.0);
        assert_eq!(cond.description(), "rsi_14 > const_70");
    }

    #[test]
    fn test_below_description() {
        let cond = Below::new(rsi(14), 30.0);
        assert_eq!(cond.description(), "rsi_14 < const_30");
    }

    #[test]
    fn test_crosses_above_description() {
        let cond = CrossesAbove::new(rsi(14), 30.0);
        assert_eq!(cond.description(), "rsi_14 crosses above const_30");
    }

    #[test]
    fn test_crosses_below_description() {
        let cond = CrossesBelow::new(rsi(14), 70.0);
        assert_eq!(cond.description(), "rsi_14 crosses below const_70");
    }

    #[test]
    fn test_between_description() {
        let cond = Between::new(rsi(14), 30.0, 70.0);
        assert_eq!(cond.description(), "30.00 <= rsi_14 <= 70.00");
    }

    #[test]
    fn between_includes_both_bounds() {
        let candles = [Candle::__new(
            0, 100.0, 100.0, 100.0, 100.0, 1.0, None, None,
        )];
        let indicators = SeriesMap::default();
        let ctx = StrategyContext {
            candles: &candles,
            index: 0,
            position: None,
            equity: 0.0,
            indicators: &indicators,
            slots: Default::default(),
            extremes: None,
            indicator_index: None,
        };

        assert!(Between::new(price(), 100.0, 110.0).evaluate(&ctx));
        assert!(Between::new(price(), 90.0, 100.0).evaluate(&ctx));
        assert!(!Between::new(price(), 100.5, 110.0).evaluate(&ctx));
    }

    #[test]
    fn test_reference_descriptions() {
        assert_eq!(
            Above::new(sma(10), sma(20)).description(),
            "sma_10 > sma_20"
        );
        assert_eq!(
            Below::new(sma(10), sma(20)).description(),
            "sma_10 < sma_20"
        );
        assert_eq!(
            CrossesAbove::new(sma(50), sma(200)).description(),
            "sma_50 crosses above sma_200"
        );
    }

    #[test]
    fn test_required_indicators() {
        let cond = Above::new(rsi(14), 70.0);
        let indicators = cond.required_indicators();
        assert_eq!(indicators.len(), 1);
        assert_eq!(indicators[0].keys(), ["rsi_14"]);
    }

    #[test]
    fn test_cross_ref_required_indicators() {
        let cond = CrossesAbove::new(sma(10), sma(20));
        let indicators = cond.required_indicators();
        assert_eq!(indicators.len(), 2);
    }
}
