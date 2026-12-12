use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

indicator_ref! {
    /// Average Directional Index reference.
    AdxRef(period: usize) = adx[0];
}

/// Create an Average Directional Index reference.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
///
/// // Strong trend filter
/// let strong_trend = adx(14).above(25.0);
/// ```
#[inline]
pub fn adx(period: usize) -> AdxRef {
    AdxRef::new(period)
}

/// MACD configuration for building MACD-related references.
#[derive(Debug, Clone, Copy)]
pub struct MacdConfig {
    /// Fast EMA period
    pub fast: usize,
    /// Slow EMA period
    pub slow: usize,
    /// Signal line period
    pub signal: usize,
}

impl MacdConfig {
    /// Get the MACD line reference.
    pub fn line(&self) -> MacdLineRef {
        MacdLineRef::new(self.fast, self.slow, self.signal)
    }

    /// Get the MACD signal line reference.
    pub fn signal_line(&self) -> MacdSignalRef {
        MacdSignalRef::new(self.fast, self.slow, self.signal)
    }

    /// Get the MACD histogram reference.
    pub fn histogram(&self) -> MacdHistogramRef {
        MacdHistogramRef::new(self.fast, self.slow, self.signal)
    }
}

/// Create a MACD configuration.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
///
/// let m = macd(12, 26, 9);
/// let bullish = m.line().crosses_above(m.signal_line());
/// let histogram_positive = m.histogram().above(0.0);
/// ```
#[inline]
pub fn macd(fast: usize, slow: usize, signal: usize) -> MacdConfig {
    MacdConfig { fast, slow, signal }
}

indicator_ref! {
    /// MACD Line reference.
    MacdLineRef(fast: usize, slow: usize, signal: usize) = macd[0];
}

indicator_ref! {
    /// MACD Signal Line reference.
    MacdSignalRef(fast: usize, slow: usize, signal: usize) = macd[1];
}

indicator_ref! {
    /// MACD Histogram reference.
    MacdHistogramRef(fast: usize, slow: usize, signal: usize) = macd[2];
}

/// SuperTrend configuration.
#[derive(Debug, Clone, Copy)]
pub struct SupertrendConfig {
    pub period: usize,
    pub multiplier: f64,
}

impl SupertrendConfig {
    /// Get the SuperTrend value reference.
    pub fn value(&self) -> SupertrendValueRef {
        SupertrendValueRef::new(self.period, self.multiplier)
    }

    /// Get the SuperTrend uptrend indicator (1.0 = uptrend, 0.0 = downtrend).
    pub fn is_uptrend(&self) -> SupertrendIsUptrendRef {
        SupertrendIsUptrendRef::new(self.period, self.multiplier)
    }
}

/// Create a SuperTrend configuration.
#[inline]
pub fn supertrend(period: usize, multiplier: f64) -> SupertrendConfig {
    SupertrendConfig { period, multiplier }
}

indicator_ref! {
    /// SuperTrend value reference.
    SupertrendValueRef(period: usize, multiplier: f64) = supertrend[0];
}

indicator_ref! {
    /// SuperTrend uptrend indicator reference.
    /// Returns 1.0 for uptrend, 0.0 for downtrend.
    SupertrendIsUptrendRef(period: usize, multiplier: f64) = supertrend[1];
}

/// Aroon indicator configuration.
#[derive(Debug, Clone, Copy)]
pub struct AroonConfig {
    pub period: usize,
}

impl AroonConfig {
    /// Get the Aroon Up reference.
    pub fn up(&self) -> AroonUpRef {
        AroonUpRef::new(self.period)
    }

    /// Get the Aroon Down reference.
    pub fn down(&self) -> AroonDownRef {
        AroonDownRef::new(self.period)
    }
}

/// Create an Aroon indicator configuration.
#[inline]
pub fn aroon(period: usize) -> AroonConfig {
    AroonConfig { period }
}

indicator_ref! {
    /// Aroon Up reference.
    AroonUpRef(period: usize) = aroon[0];
}

indicator_ref! {
    /// Aroon Down reference.
    AroonDownRef(period: usize) = aroon[1];
}

/// Parabolic SAR configuration.
#[derive(Debug, Clone, Copy)]
pub struct ParabolicSarConfig {
    pub step: f64,
    pub max: f64,
}

/// Create a Parabolic SAR configuration.
#[inline]
pub fn parabolic_sar(step: f64, max: f64) -> ParabolicSarRef {
    ParabolicSarRef::new(step, max)
}

indicator_ref! {
    /// Parabolic SAR reference.
    ParabolicSarRef(step: f64, max: f64) = parabolic_sar[0];
}

indicator_ref! {
    /// Choppiness Index reference.
    ChoppinessIndexRef(period: usize) = choppiness_index[0];
}

/// Create a Choppiness Index reference.
#[inline]
pub fn choppiness_index(period: usize) -> ChoppinessIndexRef {
    ChoppinessIndexRef::new(period)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refs::{coppock_curve, true_range};

    #[test]
    fn test_macd_keys() {
        let m = macd(12, 26, 9);
        assert_eq!(m.line().key(), "macd_line_12_26_9");
        assert_eq!(m.signal_line().key(), "macd_signal_12_26_9");
        assert_eq!(m.histogram().key(), "macd_histogram_12_26_9");
    }

    #[test]
    fn test_supertrend_keys() {
        let st = supertrend(10, 3.0);
        assert_eq!(st.value().key(), "supertrend_value_10_3");
        assert_eq!(st.is_uptrend().key(), "supertrend_is_uptrend_10_3");
    }

    #[test]
    fn test_aroon_keys() {
        let ar = aroon(25);
        assert_eq!(ar.up().key(), "aroon_up_25");
        assert_eq!(ar.down().key(), "aroon_down_25");
    }

    #[test]
    fn test_other_keys() {
        assert_eq!(parabolic_sar(0.02, 0.2).key(), "psar_0.02_0.2");
        assert_eq!(true_range().key(), "true_range");
        assert_eq!(coppock_curve(10, 14, 11).key(), "coppock_10_14_11");
    }
}
