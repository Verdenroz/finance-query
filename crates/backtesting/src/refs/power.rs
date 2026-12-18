use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

/// Elder Ray configuration for building Bull Power and Bear Power references.
#[derive(Debug, Clone, Copy)]
pub struct ElderRayConfig {
    period: usize,
}

impl ElderRayConfig {
    /// Get the Bull Power reference.
    pub fn bull_power(&self) -> ElderBullPowerRef {
        ElderBullPowerRef::new(self.period)
    }

    /// Get the Bear Power reference.
    pub fn bear_power(&self) -> ElderBearPowerRef {
        ElderBearPowerRef::new(self.period)
    }
}

/// Create an Elder Ray configuration.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
///
/// let bulls_in_control = elder_ray(13).bull_power().above(0.0);
/// ```
#[inline]
pub fn elder_ray(period: usize) -> ElderRayConfig {
    ElderRayConfig { period }
}

indicator_ref! {
    /// Elder Ray Bull Power reference.
    ElderBullPowerRef(period: usize) = elder_ray[0];
}

indicator_ref! {
    /// Elder Ray Bear Power reference.
    ElderBearPowerRef(period: usize) = elder_ray[1];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_power_keys() {
        let e = elder_ray(13);
        assert_eq!(e.bull_power().key(), "elder_ray_bull_power_13");
        assert_eq!(e.bear_power().key(), "elder_ray_bear_power_13");
    }
}
