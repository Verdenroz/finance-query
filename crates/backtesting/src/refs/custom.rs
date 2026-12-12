//! References to user-defined indicator series.
//!
//! [`custom()`] wraps a closure and [`indicator()`] wraps a
//! [`CustomIndicator`]. Both compute once per run, before the bar loop, and
//! behave like any built-in reference afterwards. Their series are stored
//! under `custom:{key}`.

use finance_query_types::Candle;
use finance_query_types::indicators::{
    CustomIndicator, Indicator, IndicatorInput, IndicatorOutput, Result,
};

use std::collections::HashMap;
use std::sync::Arc;

use super::IndicatorRef;
use crate::error::{BacktestError, Result as BacktestResult};
use crate::indicator::{CustomSeries, SeriesSource};
use crate::strategy::StrategyContext;

/// Reference to a user-defined series.
///
/// Created by [`custom()`] or [`indicator()`].
#[derive(Clone)]
pub struct CustomRef {
    spec: CustomSeries,
}

impl CustomRef {
    /// Read one named output of a multi-output indicator, stored under
    /// `custom:{key}:{name}`.
    ///
    /// The run fails if the indicator has no output of that name.
    pub fn output(self, name: impl Into<String>) -> Self {
        Self {
            spec: self.spec.output(name),
        }
    }
}

impl IndicatorRef for CustomRef {
    fn key(&self) -> &str {
        self.spec.key()
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.spec.required_indicators()
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        vec![self.spec.clone()]
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        ctx.indicator(self.key())
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        ctx.indicator_prev(self.key())
    }
}

struct AliasSource {
    source_key: String,
    warmup: usize,
}

impl SeriesSource for AliasSource {
    fn compute(
        &self,
        _candles: &[Candle],
        computed: &HashMap<String, Vec<Option<f64>>>,
    ) -> BacktestResult<IndicatorOutput> {
        computed
            .get(&self.source_key)
            .cloned()
            .map(IndicatorOutput::from)
            .ok_or_else(|| {
                BacktestError::invalid_param("aliased", format!("no series '{}'", self.source_key))
            })
    }

    fn warmup_bars(&self) -> usize {
        self.warmup
    }
}

/// Reference to a built-in indicator read under a name of your choosing.
///
/// Created by [`aliased()`].
#[derive(Clone)]
pub struct AliasedRef {
    spec: CustomSeries,
    indicator: Indicator,
}

impl IndicatorRef for AliasedRef {
    fn key(&self) -> &str {
        self.spec.key()
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![self.indicator.clone()]
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        vec![self.spec.clone()]
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        ctx.indicator(self.key())
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        ctx.indicator_prev(self.key())
    }
}

/// Read the first output of a built-in indicator under `custom:{name}`.
///
/// Use it from a hand-written [`Strategy`](crate::Strategy) or condition that
/// wants its own series name instead of the indicator's canonical key.
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
/// use finance_query::indicators::Indicator;
///
/// let trend = aliased("my_ma", Indicator::sma(20));
/// assert_eq!(trend.key(), "custom:my_ma");
/// ```
pub fn aliased(name: impl AsRef<str>, indicator: Indicator) -> AliasedRef {
    let source = AliasSource {
        source_key: indicator.key(0).unwrap_or_default(),
        warmup: indicator.warmup_bars(),
    };
    AliasedRef {
        spec: CustomSeries::from_source(format!("custom:{}", name.as_ref()), Arc::new(source)),
        indicator,
    }
}

struct ClosureIndicator<F> {
    name: String,
    compute: F,
}

impl<F> CustomIndicator for ClosureIndicator<F>
where
    F: Fn(&[Candle]) -> Vec<Option<f64>> + Send + Sync + 'static,
{
    fn key(&self) -> String {
        self.name.clone()
    }

    fn compute(&self, input: &IndicatorInput<'_>) -> Result<IndicatorOutput> {
        Ok((self.compute)(input.candles()).into())
    }
}

/// Reference to a series computed by a closure over the full candle history.
///
/// `name` identifies the series: two refs with the same name are the same
/// series, so the closure runs once even when entry and exit both build the
/// ref. The series is stored under `custom:{name}`, which cannot collide with
/// a price ref or a combinator key. Reusing a name for a different closure is
/// not detected, so the first one built wins. The closure must return one value
/// per candle.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
///
/// let spread = custom("spread", |candles| {
///     candles.iter().map(|c| Some(c.high - c.low)).collect()
/// });
/// let wide = spread.above(2.0);
/// ```
pub fn custom<F>(name: impl Into<String>, compute: F) -> CustomRef
where
    F: Fn(&[Candle]) -> Vec<Option<f64>> + Send + Sync + 'static,
{
    indicator(ClosureIndicator {
        name: name.into(),
        compute,
    })
}

/// Reference to a series computed by a [`CustomIndicator`].
///
/// Use this over [`custom()`] when the indicator has parameters, so a
/// [`GridSearch`](crate::GridSearch) factory can build it per candidate.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
/// use finance_query::indicators::{CustomIndicator, IndicatorInput, IndicatorOutput, Result};
///
/// struct Kama { period: usize }
///
/// impl CustomIndicator for Kama {
///     fn key(&self) -> String { format!("kama_{}", self.period) }
///     fn compute(&self, input: &IndicatorInput<'_>) -> Result<IndicatorOutput> { /* ... */ }
/// }
///
/// let above_kama = price().above(indicator(Kama { period: 10 }));
/// ```
pub fn indicator(indicator: impl CustomIndicator) -> CustomRef {
    CustomRef {
        spec: CustomSeries::new(indicator),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::condition::Condition;
    use crate::config::BacktestConfig;
    use crate::engine::BacktestEngine;
    use crate::refs::*;
    use crate::strategy::{Strategy, StrategyBuilder};
    use finance_query_types::indicators;

    fn wavy_candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let p = 100.0 + (i as f64 * 0.3).sin() * 8.0 + i as f64 * 0.05;
                Candle::__new(i as i64, p, p * 1.01, p * 0.99, p, 1000.0, Some(p), None)
            })
            .collect()
    }

    fn closure_sma(name: &str, period: usize) -> CustomRef {
        custom(name, move |candles| {
            let closes: Vec<f64> = candles.iter().map(|c| c.close).collect();
            indicators::sma(&closes, period).unwrap_or_default()
        })
    }

    #[test]
    fn closure_sma_trades_match_builtin_sma() {
        let candles = wavy_candles(300);
        let engine = BacktestEngine::new(BacktestConfig::default());

        let builtin = StrategyBuilder::new("builtin")
            .entry(price().crosses_above(sma(20)))
            .exit(price().crosses_below(sma(20)))
            .build();
        let custom = StrategyBuilder::new("custom")
            .entry(price().crosses_above(closure_sma("my_sma", 20)))
            .exit(price().crosses_below(closure_sma("my_sma", 20)))
            .build();

        let expected = engine.run("TEST", &candles, builtin).unwrap();
        let actual = engine.run("TEST", &candles, custom).unwrap();

        assert!(expected.trades.len() > 2);
        assert_eq!(expected.trades.len(), actual.trades.len());
        for (e, a) in expected.trades.iter().zip(&actual.trades) {
            assert_eq!(e.entry_timestamp, a.entry_timestamp);
            assert_eq!(e.exit_timestamp, a.exit_timestamp);
            assert_eq!(e.entry_price, a.entry_price);
        }
    }

    #[test]
    fn builder_collects_custom_series_from_every_leg() {
        let strategy = StrategyBuilder::new("legs")
            .regime_filter(closure_sma("regime", 5).above(0.0))
            .entry(closure_sma("entry", 5).above(0.0))
            .exit(closure_sma("exit", 5).above(0.0))
            .with_short(
                closure_sma("short_entry", 5).above(0.0),
                closure_sma("short_exit", 5).above(0.0),
            )
            .build();

        let keys: Vec<String> = strategy
            .custom_indicators()
            .iter()
            .map(|s| s.key().to_string())
            .collect();

        assert_eq!(
            keys,
            [
                "custom:entry",
                "custom:exit",
                "custom:short_entry",
                "custom:short_exit",
                "custom:regime"
            ]
        );
    }

    #[test]
    fn conditions_forward_custom_series() {
        let cond = closure_sma("fast", 5)
            .crosses_above(closure_sma("slow", 10))
            .and(closure_sma("gate", 3).above(0.0).not());

        let keys: Vec<String> = cond
            .custom_indicators()
            .iter()
            .map(|s| s.key().to_string())
            .collect();

        assert_eq!(keys, ["custom:fast", "custom:slow", "custom:gate"]);
    }

    #[test]
    fn warmup_covers_custom_indicator() {
        struct Slow;
        impl CustomIndicator for Slow {
            fn key(&self) -> String {
                "slow".into()
            }
            fn compute(&self, input: &IndicatorInput<'_>) -> Result<IndicatorOutput> {
                Ok(vec![Some(1.0); input.candles().len()].into())
            }
            fn warmup_bars(&self) -> usize {
                40
            }
        }
        let strategy = StrategyBuilder::new("warm")
            .entry(indicator(Slow).above(0.0))
            .exit(indicator(Slow).below(0.0))
            .build();

        assert_eq!(strategy.warmup_period(), 41);
    }
}
