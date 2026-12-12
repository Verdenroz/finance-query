use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

indicator_ref! {
    /// Simple Moving Average reference.
    SmaRef(period: usize) = sma[0];
}

/// Create a Simple Moving Average reference.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
///
/// let sma_20 = sma(20);
/// let golden_cross = sma(50).crosses_above(sma(200));
/// ```
#[inline]
pub fn sma(period: usize) -> SmaRef {
    SmaRef::new(period)
}

indicator_ref! {
    /// Exponential Moving Average reference.
    EmaRef(period: usize) = ema[0];
}

/// Create an Exponential Moving Average reference.
#[inline]
pub fn ema(period: usize) -> EmaRef {
    EmaRef::new(period)
}

indicator_ref! {
    /// Weighted Moving Average reference.
    WmaRef(period: usize) = wma[0];
}

/// Create a Weighted Moving Average reference.
#[inline]
pub fn wma(period: usize) -> WmaRef {
    WmaRef::new(period)
}

indicator_ref! {
    /// Double Exponential Moving Average reference.
    DemaRef(period: usize) = dema[0];
}

/// Create a Double Exponential Moving Average reference.
#[inline]
pub fn dema(period: usize) -> DemaRef {
    DemaRef::new(period)
}

indicator_ref! {
    /// Triple Exponential Moving Average reference.
    TemaRef(period: usize) = tema[0];
}

/// Create a Triple Exponential Moving Average reference.
#[inline]
pub fn tema(period: usize) -> TemaRef {
    TemaRef::new(period)
}

indicator_ref! {
    /// Hull Moving Average reference.
    HmaRef(period: usize) = hma[0];
}

/// Create a Hull Moving Average reference.
#[inline]
pub fn hma(period: usize) -> HmaRef {
    HmaRef::new(period)
}

indicator_ref! {
    /// Volume Weighted Moving Average reference.
    VwmaRef(period: usize) = vwma[0];
}

/// Create a Volume Weighted Moving Average reference.
#[inline]
pub fn vwma(period: usize) -> VwmaRef {
    VwmaRef::new(period)
}

indicator_ref! {
    /// McGinley Dynamic indicator reference.
    McginleyDynamicRef(period: usize) = mcginley_dynamic[0];
}

/// Create a McGinley Dynamic indicator reference.
#[inline]
pub fn mcginley_dynamic(period: usize) -> McginleyDynamicRef {
    McginleyDynamicRef::new(period)
}

/// ALMA (Arnaud Legoux Moving Average) configuration.
#[derive(Debug, Clone, Copy)]
pub struct AlmaConfig {
    pub period: usize,
    pub offset: f64,
    pub sigma: f64,
}

/// Create an ALMA configuration.
#[inline]
pub fn alma(period: usize, offset: f64, sigma: f64) -> AlmaRef {
    AlmaRef::new(period, offset, sigma)
}

indicator_ref! {
    /// ALMA reference.
    AlmaRef(period: usize, offset: f64, sigma: f64) = alma[0];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_moving_average_keys() {
        assert_eq!(sma(20).key(), "sma_20");
        assert_eq!(ema(12).key(), "ema_12");
        assert_eq!(wma(14).key(), "wma_14");
        assert_eq!(dema(21).key(), "dema_21");
        assert_eq!(tema(21).key(), "tema_21");
        assert_eq!(hma(9).key(), "hma_9");
        assert_eq!(vwma(20).key(), "vwma_20");
        assert_eq!(mcginley_dynamic(14).key(), "mcginley_14");
        assert_eq!(alma(9, 0.85, 6.0).key(), "alma_9_0.85_6");
    }

    #[test]
    fn test_required_indicators() {
        let sma_ref = sma(20);
        let indicators = sma_ref.required_indicators();
        assert_eq!(indicators.len(), 1);
        assert_eq!(indicators[0], Indicator::sma(20));
    }
}
