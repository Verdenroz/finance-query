use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

indicator_ref! {
    /// Average True Range reference.
    AtrRef(period: usize) = atr[0];
}

/// Create an Average True Range reference.
#[inline]
pub fn atr(period: usize) -> AtrRef {
    AtrRef::new(period)
}

indicator_ref! {
    /// True Range reference.
    TrueRangeRef() = true_range[0];
}

/// Create a True Range reference.
#[inline]
pub fn true_range() -> TrueRangeRef {
    TrueRangeRef::new()
}

/// Bollinger Bands configuration.
#[derive(Debug, Clone, Copy)]
pub struct BollingerBandsConfig {
    /// SMA period
    period: usize,
    /// Standard deviation multiplier
    std_dev: f64,
}

impl BollingerBandsConfig {
    /// Get the upper band reference.
    pub fn upper(&self) -> BollingerUpperRef {
        BollingerUpperRef::new(self.period, self.std_dev)
    }

    /// Get the middle band (SMA) reference.
    pub fn middle(&self) -> BollingerMiddleRef {
        BollingerMiddleRef::new(self.period, self.std_dev)
    }

    /// Get the lower band reference.
    pub fn lower(&self) -> BollingerLowerRef {
        BollingerLowerRef::new(self.period, self.std_dev)
    }
}

/// Create a Bollinger Bands configuration.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
///
/// let bb = bollinger_bands(20, 2.0);
/// let at_lower_band = price().below(bb.lower());
/// let at_upper_band = price().above(bb.upper());
/// ```
#[inline]
pub fn bollinger_bands(period: usize, std_dev: f64) -> BollingerBandsConfig {
    BollingerBandsConfig { period, std_dev }
}

indicator_ref! {
    /// Bollinger upper band reference.
    BollingerUpperRef(period: usize, std_dev: f64) = bollinger_bands[0];
}

indicator_ref! {
    /// Bollinger middle band reference.
    BollingerMiddleRef(period: usize, std_dev: f64) = bollinger_bands[1];
}

indicator_ref! {
    /// Bollinger lower band reference.
    BollingerLowerRef(period: usize, std_dev: f64) = bollinger_bands[2];
}

/// Donchian Channels configuration.
#[derive(Debug, Clone, Copy)]
pub struct DonchianChannelsConfig {
    period: usize,
}

impl DonchianChannelsConfig {
    /// Get the upper channel reference.
    pub fn upper(&self) -> DonchianUpperRef {
        DonchianUpperRef::new(self.period)
    }

    /// Get the middle channel reference.
    pub fn middle(&self) -> DonchianMiddleRef {
        DonchianMiddleRef::new(self.period)
    }

    /// Get the lower channel reference.
    pub fn lower(&self) -> DonchianLowerRef {
        DonchianLowerRef::new(self.period)
    }
}

/// Create a Donchian Channels configuration.
#[inline]
pub fn donchian_channels(period: usize) -> DonchianChannelsConfig {
    DonchianChannelsConfig { period }
}

indicator_ref! {
    /// Donchian upper channel reference.
    DonchianUpperRef(period: usize) = donchian_channels[0];
}

indicator_ref! {
    /// Donchian middle channel reference.
    DonchianMiddleRef(period: usize) = donchian_channels[1];
}

indicator_ref! {
    /// Donchian lower channel reference.
    DonchianLowerRef(period: usize) = donchian_channels[2];
}

/// Keltner Channels configuration.
#[derive(Debug, Clone, Copy)]
pub struct KeltnerChannelsConfig {
    period: usize,
    atr_period: usize,
    multiplier: f64,
}

impl KeltnerChannelsConfig {
    /// Get the upper channel reference.
    pub fn upper(&self) -> KeltnerUpperRef {
        KeltnerUpperRef::new(self.period, self.atr_period, self.multiplier)
    }

    /// Get the middle channel (EMA) reference.
    pub fn middle(&self) -> KeltnerMiddleRef {
        KeltnerMiddleRef::new(self.period, self.atr_period, self.multiplier)
    }

    /// Get the lower channel reference.
    pub fn lower(&self) -> KeltnerLowerRef {
        KeltnerLowerRef::new(self.period, self.atr_period, self.multiplier)
    }
}

/// Create a Keltner Channels configuration.
#[inline]
pub fn keltner_channels(
    period: usize,
    atr_period: usize,
    multiplier: f64,
) -> KeltnerChannelsConfig {
    KeltnerChannelsConfig {
        period,
        atr_period,
        multiplier,
    }
}

indicator_ref! {
    /// Keltner upper channel reference.
    KeltnerUpperRef(period: usize, atr_period: usize, multiplier: f64) = keltner_channels[0];
}

indicator_ref! {
    /// Keltner middle channel reference.
    KeltnerMiddleRef(period: usize, atr_period: usize, multiplier: f64) = keltner_channels[1];
}

indicator_ref! {
    /// Keltner lower channel reference.
    KeltnerLowerRef(period: usize, atr_period: usize, multiplier: f64) = keltner_channels[2];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bollinger_keys() {
        let bb = bollinger_bands(20, 2.0);
        assert_eq!(bb.upper().key(), "bollinger_bands_upper_20_2");
        assert_eq!(bb.middle().key(), "bollinger_bands_middle_20_2");
        assert_eq!(bb.lower().key(), "bollinger_bands_lower_20_2");
    }

    #[test]
    fn test_donchian_keys() {
        let dc = donchian_channels(20);
        assert_eq!(dc.upper().key(), "donchian_channels_upper_20");
        assert_eq!(dc.middle().key(), "donchian_channels_middle_20");
        assert_eq!(dc.lower().key(), "donchian_channels_lower_20");
    }

    #[test]
    fn test_keltner_keys() {
        let kc = keltner_channels(20, 10, 2.0);
        assert_eq!(kc.upper().key(), "keltner_channels_upper_20_10_2");
        assert_eq!(kc.middle().key(), "keltner_channels_middle_20_10_2");
        assert_eq!(kc.lower().key(), "keltner_channels_lower_20_10_2");
    }
}
