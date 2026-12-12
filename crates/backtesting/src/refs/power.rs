use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

indicator_ref! {
    /// Bull Power reference.
    BullPowerRef(period: usize) = bull_bear_power[0];
}

/// Create a Bull Power reference.
#[inline]
pub fn bull_power(period: usize) -> BullPowerRef {
    BullPowerRef::new(period)
}

indicator_ref! {
    /// Bear Power reference.
    BearPowerRef(period: usize) = bull_bear_power[1];
}

/// Create a Bear Power reference.
#[inline]
pub fn bear_power(period: usize) -> BearPowerRef {
    BearPowerRef::new(period)
}

indicator_ref! {
    /// Elder Ray Bull Power reference.
    ElderBullPowerRef(period: usize) = elder_ray[0];
}

/// Create an Elder Ray Bull Power reference.
#[inline]
pub fn elder_bull_power(period: usize) -> ElderBullPowerRef {
    ElderBullPowerRef::new(period)
}

indicator_ref! {
    /// Elder Ray Bear Power reference.
    ElderBearPowerRef(period: usize) = elder_ray[1];
}

/// Create an Elder Ray Bear Power reference.
#[inline]
pub fn elder_bear_power(period: usize) -> ElderBearPowerRef {
    ElderBearPowerRef::new(period)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_power_keys() {
        assert_eq!(bull_power(13).key(), "bull_power_13");
        assert_eq!(bear_power(13).key(), "bear_power_13");
        assert_eq!(elder_bull_power(13).key(), "elder_bull_13");
        assert_eq!(elder_bear_power(13).key(), "elder_bear_13");
    }
}
