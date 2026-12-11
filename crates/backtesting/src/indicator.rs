//! User-defined indicator series.
//!
//! Implement [`CustomIndicator`] (or pass a closure to
//! [`custom`](crate::refs::custom)) and the engine computes the series once
//! per run, before the bar loop, next to the built-in indicators. A strategy
//! declares its series through `custom_indicators()` and reads them back with
//! [`StrategyContext::indicator`](crate::StrategyContext::indicator).

use std::collections::HashMap;
use std::sync::Arc;

use finance_query_types::Candle;
use finance_query_types::constants::Interval;

use crate::error::Result;

/// A user-defined single-output indicator series.
///
/// The engine calls [`compute`](Self::compute) once per run on the full candle
/// history, so an indicator may be recursive or look at any window without
/// paying for it on every bar. Output values that are NaN or infinite are
/// treated as `None`.
pub trait CustomIndicator: Send + Sync + 'static {
    /// Identity of the series, including its parameters (e.g. `kama_10`).
    ///
    /// Two indicators with the same key are treated as the same series: the
    /// engine computes the first one it sees and reuses it, so a series rebuilt
    /// for the entry and the exit runs once. The key must therefore identify
    /// the computation, parameters included. A key shared with a derived
    /// combinator series (`lag`, `highest`, `lowest`) is rejected with an
    /// error, as is a key that a built-in indicator requested by the same
    /// strategy already produces. Keys are otherwise not checked against
    /// built-ins the strategy does not request.
    fn key(&self) -> String;

    /// Compute the series over `candles`.
    ///
    /// The result must have exactly `candles.len()` entries, `None` where the
    /// value is not yet defined.
    fn compute(&self, candles: &[Candle]) -> Result<Vec<Option<f64>>>;

    /// Bars needed before the series produces its first value.
    ///
    /// Raises the warmup period of strategies built with
    /// [`StrategyBuilder`](crate::StrategyBuilder) so the first signal is not
    /// read off an undefined value. A hand-written [`Strategy`](crate::Strategy)
    /// keeps its own `warmup_period`, and a series used under
    /// [`htf()`](crate::refs::htf) reports no warmup.
    fn warmup_bars(&self) -> usize {
        0
    }
}

pub(crate) trait SeriesSource: Send + Sync {
    fn compute(
        &self,
        candles: &[Candle],
        computed: &HashMap<String, Vec<Option<f64>>>,
    ) -> Result<Vec<Option<f64>>>;

    fn warmup_bars(&self) -> usize;

    fn is_derived(&self) -> bool {
        false
    }
}

struct UserSeries<I>(I);

impl<I: CustomIndicator> SeriesSource for UserSeries<I> {
    fn compute(
        &self,
        candles: &[Candle],
        _computed: &HashMap<String, Vec<Option<f64>>>,
    ) -> Result<Vec<Option<f64>>> {
        self.0.compute(candles)
    }

    fn warmup_bars(&self) -> usize {
        self.0.warmup_bars()
    }
}

/// A series the engine computes before the bar loop.
///
/// Returned by `custom_indicators()` on strategies, conditions and indicator
/// references. Build one from a [`CustomIndicator`] with [`SeriesSpec::new`].
#[derive(Clone)]
pub struct SeriesSpec {
    key: String,
    source: Arc<dyn SeriesSource>,
    scope: Option<HtfScope>,
}

/// Where a series lives when it is computed on resampled candles.
#[derive(Clone)]
pub(crate) struct HtfScope {
    pub(crate) interval: Interval,
    pub(crate) utc_offset_secs: i64,
    pub(crate) base_key: String,
}

impl SeriesSpec {
    /// Wrap a custom indicator, keyed by [`CustomIndicator::key`].
    pub fn new(indicator: impl CustomIndicator) -> Self {
        Self {
            key: indicator.key(),
            source: Arc::new(UserSeries(indicator)),
            scope: None,
        }
    }

    pub(crate) fn from_source(key: String, source: Arc<dyn SeriesSource>) -> Self {
        Self {
            key,
            source,
            scope: None,
        }
    }

    /// Move the series onto resampled candles.
    ///
    /// The result is computed against the HTF candles under the original key,
    /// then stretched to the base timeframe under `htf_{interval}_{key}`, with
    /// the UTC offset in the key when it is not zero so one series can live
    /// under several calendars.
    pub(crate) fn scoped(self, interval: Interval, utc_offset_secs: i64) -> Self {
        let key = match utc_offset_secs {
            0 => format!("htf_{}_{}", interval.as_str(), self.key),
            offset => format!("htf_{}_utc{offset}_{}", interval.as_str(), self.key),
        };
        Self {
            key,
            scope: Some(HtfScope {
                interval,
                utc_offset_secs,
                base_key: self.key,
            }),
            source: self.source,
        }
    }

    pub(crate) fn scope(&self) -> Option<&HtfScope> {
        self.scope.as_ref()
    }

    /// The key the series is stored under while it is being computed.
    pub(crate) fn map_key(&self) -> &str {
        self.scope.as_ref().map_or(&self.key, |s| &s.base_key)
    }

    /// The key the computed series is stored under.
    pub fn key(&self) -> &str {
        &self.key
    }

    pub(crate) fn is_derived(&self) -> bool {
        self.source.is_derived()
    }

    pub(crate) fn compute(
        &self,
        candles: &[Candle],
        computed: &HashMap<String, Vec<Option<f64>>>,
    ) -> Result<Vec<Option<f64>>> {
        self.source.compute(candles, computed)
    }

    /// Warmup in base bars. A scoped series warms up in HTF bars, which a
    /// base-bar warmup period cannot express, so it reports none.
    pub fn warmup_bars(&self) -> usize {
        match self.scope {
            Some(_) => 0,
            None => self.source.warmup_bars(),
        }
    }
}
