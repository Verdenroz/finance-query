//! User-defined indicator series.
//!
//! Implement [`CustomIndicator`] (or pass a closure to
//! [`custom`](crate::refs::custom)) and the engine computes the series once
//! per run, before the bar loop, next to the built-in indicators. A strategy
//! declares its series through `custom_indicators()` and reads them back with
//! [`StrategyContext::indicator`](crate::StrategyContext::indicator) under
//! `custom:{key}`, or `custom:{key}:{output}` for a named output.

use std::collections::HashMap;
use std::sync::Arc;

use finance_query_types::Candle;
use finance_query_types::constants::Interval;

use finance_query_types::indicators::{
    CustomIndicator, Indicator, IndicatorInput, IndicatorOutput,
};

use crate::error::Result;

pub(crate) trait SeriesSource: Send + Sync {
    fn compute(
        &self,
        candles: &[Candle],
        computed: &HashMap<String, Vec<Option<f64>>>,
    ) -> Result<IndicatorOutput>;

    fn warmup_bars(&self) -> usize;

    fn required_indicators(&self) -> Vec<Indicator> {
        Vec::new()
    }

    fn is_derived(&self) -> bool {
        false
    }
}

struct UserSeries<I>(I);

impl<I: CustomIndicator> SeriesSource for UserSeries<I> {
    fn compute(
        &self,
        candles: &[Candle],
        computed: &HashMap<String, Vec<Option<f64>>>,
    ) -> Result<IndicatorOutput> {
        Ok(self.0.compute(&IndicatorInput::new(candles, computed))?)
    }

    fn warmup_bars(&self) -> usize {
        self.0.warmup_bars()
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.0.required_indicators()
    }
}

/// A series the engine computes before the bar loop.
///
/// Returned by `custom_indicators()` on strategies, conditions and indicator
/// references. Build one from a [`CustomIndicator`] with [`CustomSeries::new`].
#[derive(Clone)]
pub struct CustomSeries {
    id: String,
    key: String,
    output: Option<String>,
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

impl CustomSeries {
    /// Wrap a custom indicator, stored under `custom:` plus
    /// [`CustomIndicator::key`].
    pub fn new(indicator: impl CustomIndicator) -> Self {
        Self::from_source(
            format!("custom:{}", indicator.key()),
            Arc::new(UserSeries(indicator)),
        )
    }

    pub(crate) fn from_source(key: String, source: Arc<dyn SeriesSource>) -> Self {
        Self {
            id: key.clone(),
            key,
            output: None,
            source,
            scope: None,
        }
    }

    /// Read one named output of a multi-output indicator, stored under the
    /// series key plus `:{name}`.
    pub fn output(self, name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            key: format!("{}:{name}", self.id),
            output: Some(name),
            ..self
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
            ..self
        }
    }

    /// Identity of the computation, shared by every output of one indicator.
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn output_name(&self) -> Option<&str> {
        self.output.as_deref()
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

    pub(crate) fn required_indicators(&self) -> Vec<Indicator> {
        self.source.required_indicators()
    }

    pub(crate) fn is_derived(&self) -> bool {
        self.source.is_derived()
    }

    pub(crate) fn compute(
        &self,
        candles: &[Candle],
        computed: &HashMap<String, Vec<Option<f64>>>,
    ) -> Result<IndicatorOutput> {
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
