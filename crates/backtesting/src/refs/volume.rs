use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

indicator_ref! {
    /// On-Balance Volume reference.
    ObvRef() = obv[0];
}

/// Create an On-Balance Volume reference.
#[inline]
pub fn obv() -> ObvRef {
    ObvRef::new()
}

indicator_ref! {
    /// Volume Weighted Average Price reference.
    VwapRef() = vwap[0];
}

/// Create a Volume Weighted Average Price reference.
#[inline]
pub fn vwap() -> VwapRef {
    VwapRef::new()
}

indicator_ref! {
    /// Chaikin Money Flow reference.
    CmfRef(period: usize) = cmf[0];
}

/// Create a Chaikin Money Flow reference.
#[inline]
pub fn cmf(period: usize) -> CmfRef {
    CmfRef::new(period)
}

indicator_ref! {
    /// Accumulation/Distribution reference.
    AccumulationDistributionRef() = accumulation_distribution[0];
}

/// Create an Accumulation/Distribution reference.
#[inline]
pub fn accumulation_distribution() -> AccumulationDistributionRef {
    AccumulationDistributionRef::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refs::{balance_of_power, chaikin_oscillator, mfi};

    #[test]
    fn test_volume_keys() {
        assert_eq!(obv().key(), "obv");
        assert_eq!(vwap().key(), "vwap");
        assert_eq!(mfi(14).key(), "mfi_14");
        assert_eq!(cmf(20).key(), "cmf_20");
        assert_eq!(chaikin_oscillator().key(), "chaikin_oscillator");
        assert_eq!(
            accumulation_distribution().key(),
            "accumulation_distribution"
        );
        assert_eq!(balance_of_power(Some(14)).key(), "balance_of_power_14");
        assert_eq!(balance_of_power(None).key(), "balance_of_power");
    }
}
