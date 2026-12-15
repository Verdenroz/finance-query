//! User-defined indicators.

use indexmap::IndexMap;

use super::{Indicator, Result};
use crate::Candle;

/// Computed series by key, in insertion order, so a key can be resolved to a
/// position once and read by index afterwards.
#[doc(hidden)]
pub type SeriesMap = IndexMap<String, Vec<Option<f64>>, rustc_hash::FxBuildHasher>;

/// A user-defined indicator.
///
/// Compute it on a chart with `Chart::custom`, or hand it to the backtesting
/// engine, which computes it once per run on the full candle history. Output
/// values that are NaN or infinite are treated as `None` by the engine.
pub trait CustomIndicator: Send + Sync + 'static {
    /// Identity of the indicator, including its parameters (e.g. `kama_10`).
    ///
    /// Two indicators with the same key are treated as the same series: the
    /// engine computes the first one it sees and reuses it, so one rebuilt for
    /// the entry and the exit runs once. The key must therefore identify the
    /// computation, parameters included.
    fn key(&self) -> String;

    /// Compute the indicator over `input`.
    ///
    /// Every series returned must have exactly `input.candles().len()` entries,
    /// `None` where the value is not yet defined. Report a failure of your own
    /// with [`IndicatorError::custom`](super::IndicatorError::custom).
    fn compute(&self, input: &IndicatorInput<'_>) -> Result<IndicatorOutput>;

    /// Bars needed before the indicator produces its first value.
    ///
    /// Raises the warmup period of strategies built with the backtesting
    /// `StrategyBuilder` so the first signal is not read off an undefined
    /// value.
    fn warmup_bars(&self) -> usize {
        0
    }

    /// Built-in indicators this one reads through [`IndicatorInput::series`].
    ///
    /// A backtest computes them before this indicator, so
    /// `input.series("sma_20")` is populated when this returns
    /// `[Indicator::sma(20)]`.
    fn required_indicators(&self) -> Vec<Indicator> {
        Vec::new()
    }
}

impl CustomIndicator for Box<dyn CustomIndicator> {
    fn key(&self) -> String {
        (**self).key()
    }

    fn compute(&self, input: &IndicatorInput<'_>) -> Result<IndicatorOutput> {
        (**self).compute(input)
    }

    fn warmup_bars(&self) -> usize {
        (**self).warmup_bars()
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        (**self).required_indicators()
    }
}

/// What a [`CustomIndicator`] reads: the candles and the series computed
/// before it.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct IndicatorInput<'a> {
    candles: &'a [Candle],
    series: Option<&'a SeriesMap>,
}

impl<'a> IndicatorInput<'a> {
    /// Build an input from candles, with no computed series.
    pub fn new(candles: &'a [Candle]) -> Self {
        Self {
            candles,
            series: None,
        }
    }

    #[doc(hidden)]
    pub fn __with_series(candles: &'a [Candle], series: &'a SeriesMap) -> Self {
        Self {
            candles,
            series: Some(series),
        }
    }

    /// The candle history the indicator runs over.
    pub fn candles(&self) -> &'a [Candle] {
        self.candles
    }

    /// A series computed before this one, by key. Always `None` outside a
    /// backtest.
    pub fn series(&self, key: &str) -> Option<&'a [Option<f64>]> {
        self.series?.get(key).map(Vec::as_slice)
    }
}

type NamedSeries = Vec<(String, Vec<Option<f64>>)>;

/// The series a [`CustomIndicator`] produces: one unnamed series, or several
/// named ones.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct IndicatorOutput {
    primary: Option<Vec<Option<f64>>>,
    named: NamedSeries,
}

impl IndicatorOutput {
    /// Several named series, e.g. `[("upper", u), ("lower", l)]`.
    pub fn multi<N: Into<String>>(
        outputs: impl IntoIterator<Item = (N, Vec<Option<f64>>)>,
    ) -> Self {
        Self {
            primary: None,
            named: outputs.into_iter().map(|(n, v)| (n.into(), v)).collect(),
        }
    }

    /// The unnamed series, when the indicator produced one.
    pub fn primary(&self) -> Option<&[Option<f64>]> {
        self.primary.as_deref()
    }

    /// A named series.
    pub fn output(&self, name: &str) -> Option<&[Option<f64>]> {
        self.named
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_slice())
    }

    /// Every named series in the order produced.
    pub fn outputs(&self) -> impl Iterator<Item = (&str, &[Option<f64>])> {
        self.named.iter().map(|(n, v)| (n.as_str(), v.as_slice()))
    }

    /// Splits into the unnamed series and the named ones.
    pub fn into_parts(self) -> (Option<Vec<Option<f64>>>, NamedSeries) {
        (self.primary, self.named)
    }
}

impl From<Vec<Option<f64>>> for IndicatorOutput {
    fn from(values: Vec<Option<f64>>) -> Self {
        Self {
            primary: Some(values),
            named: Vec::new(),
        }
    }
}
