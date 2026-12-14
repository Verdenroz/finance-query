use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

indicator_ref! {
    /// Relative Strength Index reference.
    RsiRef(period: usize) = rsi[0];
}

/// Create a Relative Strength Index reference.
///
/// # Example
///
/// ```ignore
/// use finance_query::backtesting::refs::*;
///
/// let oversold = rsi(14).below(30.0);
/// let overbought = rsi(14).above(70.0);
/// let exit_oversold = rsi(14).crosses_above(30.0);
/// ```
#[inline]
pub fn rsi(period: usize) -> RsiRef {
    RsiRef::new(period)
}

indicator_ref! {
    /// Commodity Channel Index reference.
    CciRef(period: usize) = cci[0];
}

/// Create a Commodity Channel Index reference.
#[inline]
pub fn cci(period: usize) -> CciRef {
    CciRef::new(period)
}

indicator_ref! {
    /// Williams %R reference.
    WilliamsRRef(period: usize) = williams_r[0];
}

/// Create a Williams %R reference.
#[inline]
pub fn williams_r(period: usize) -> WilliamsRRef {
    WilliamsRRef::new(period)
}

indicator_ref! {
    /// Chande Momentum Oscillator reference.
    CmoRef(period: usize) = cmo[0];
}

/// Create a Chande Momentum Oscillator reference.
#[inline]
pub fn cmo(period: usize) -> CmoRef {
    CmoRef::new(period)
}

indicator_ref! {
    /// Momentum indicator reference.
    MomentumRef(period: usize) = momentum[0];
}

/// Create a Momentum indicator reference.
#[inline]
pub fn momentum(period: usize) -> MomentumRef {
    MomentumRef::new(period)
}

indicator_ref! {
    /// Rate of Change reference.
    RocRef(period: usize) = roc[0];
}

/// Create a Rate of Change reference.
#[inline]
pub fn roc(period: usize) -> RocRef {
    RocRef::new(period)
}

/// Stochastic Oscillator configuration.
#[derive(Debug, Clone, Copy)]
pub struct StochasticConfig {
    k_period: usize,
    k_slow: usize,
    d_period: usize,
}

impl StochasticConfig {
    /// Get the %K line reference.
    pub fn k(&self) -> StochasticKRef {
        StochasticKRef::new(self.k_period, self.k_slow, self.d_period)
    }

    /// Get the %D line reference.
    pub fn d(&self) -> StochasticDRef {
        StochasticDRef::new(self.k_period, self.k_slow, self.d_period)
    }
}

/// Create a Stochastic Oscillator configuration.
#[inline]
pub fn stochastic(k_period: usize, k_slow: usize, d_period: usize) -> StochasticConfig {
    StochasticConfig {
        k_period,
        k_slow,
        d_period,
    }
}

indicator_ref! {
    /// Stochastic %K line reference.
    StochasticKRef(k_period: usize, k_slow: usize, d_period: usize) = stochastic[0];
}

indicator_ref! {
    /// Stochastic %D line reference.
    StochasticDRef(k_period: usize, k_slow: usize, d_period: usize) = stochastic[1];
}

/// Stochastic RSI configuration: entry point for building K or D line refs.
///
/// Use [`.k()`](StochasticRsiConfig::k) to reference the smoothed %K line and
/// [`.d()`](StochasticRsiConfig::d) for the %D signal line.  Both resolve
/// against the same underlying `StochasticRsi` indicator computation, so only
/// one indicator fetch is registered regardless of which lines you use.
///
/// # Example
/// ```ignore
/// let srsi = stochastic_rsi(14, 14, 3, 3);
///
/// // K crossing above D is a common bullish signal
/// StrategyBuilder::new("StochRSI K/D Cross")
///     .entry(srsi.k().crosses_above(srsi.d()))
///     .exit(srsi.k().crosses_below(srsi.d()))
///     .build()
/// ```
#[derive(Debug, Clone, Copy)]
pub struct StochasticRsiConfig {
    rsi_period: usize,
    stoch_period: usize,
    k_period: usize,
    d_period: usize,
}

impl StochasticRsiConfig {
    /// Reference to the smoothed %K line.
    pub fn k(&self) -> StochasticRsiRef {
        StochasticRsiRef::new(
            self.rsi_period,
            self.stoch_period,
            self.k_period,
            self.d_period,
        )
    }

    /// Reference to the %D signal line (SMA of %K).
    pub fn d(&self) -> StochasticRsiDRef {
        StochasticRsiDRef::new(
            self.rsi_period,
            self.stoch_period,
            self.k_period,
            self.d_period,
        )
    }
}

/// Create a Stochastic RSI configuration.
///
/// Returns a [`StochasticRsiConfig`] from which you can obtain
/// [`StochasticRsiConfig::k()`] or [`StochasticRsiConfig::d()`] refs.
/// Calling `stochastic_rsi(...).k()` is equivalent to the previous API that
/// returned `StochasticRsiRef` directly.
#[inline]
pub fn stochastic_rsi(
    rsi_period: usize,
    stoch_period: usize,
    k_period: usize,
    d_period: usize,
) -> StochasticRsiConfig {
    StochasticRsiConfig {
        rsi_period,
        stoch_period,
        k_period,
        d_period,
    }
}

indicator_ref! {
    /// Stochastic RSI %K line reference.
    StochasticRsiRef(rsi_period: usize, stoch_period: usize, k_period: usize, d_period: usize) = stochastic_rsi[0];
}

indicator_ref! {
    /// Stochastic RSI %D line reference (SMA of %K).
    StochasticRsiDRef(rsi_period: usize, stoch_period: usize, k_period: usize, d_period: usize) = stochastic_rsi[1];
}

indicator_ref! {
    /// Awesome Oscillator reference (uses default 5/34 periods).
    AwesomeOscillatorRef(fast: usize, slow: usize) = awesome_oscillator[0];
}

/// Create an Awesome Oscillator reference.
#[inline]
pub fn awesome_oscillator(fast: usize, slow: usize) -> AwesomeOscillatorRef {
    AwesomeOscillatorRef::new(fast, slow)
}

indicator_ref! {
    /// Coppock Curve reference.
    CoppockCurveRef(long_roc: usize, short_roc: usize, wma_period: usize) = coppock_curve[0];
}

/// Create a Coppock Curve reference. The conventional periods are (14, 11, 10).
#[inline]
pub fn coppock_curve(long_roc: usize, short_roc: usize, wma_period: usize) -> CoppockCurveRef {
    CoppockCurveRef::new(long_roc, short_roc, wma_period)
}

indicator_ref! {
    /// Money Flow Index reference.
    MfiRef(period: usize) = mfi[0];
}

/// Create a Money Flow Index reference.
#[inline]
pub fn mfi(period: usize) -> MfiRef {
    MfiRef::new(period)
}

indicator_ref! {
    /// Chaikin Oscillator reference.
    ChaikinOscillatorRef() = chaikin_oscillator[0];
}

/// Create a Chaikin Oscillator reference.
#[inline]
pub fn chaikin_oscillator() -> ChaikinOscillatorRef {
    ChaikinOscillatorRef::new()
}

indicator_ref! {
    /// Balance of Power reference.
    BalanceOfPowerRef(period: Option<usize>) = balance_of_power[0];
}

/// Create a Balance of Power reference.
#[inline]
pub fn balance_of_power(period: Option<usize>) -> BalanceOfPowerRef {
    BalanceOfPowerRef::new(period)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refs::choppiness_index;

    #[test]
    fn test_oscillator_keys() {
        assert_eq!(rsi(14).key(), "rsi_14");
        assert_eq!(cci(20).key(), "cci_20");
        assert_eq!(williams_r(14).key(), "williams_r_14");
        assert_eq!(cmo(14).key(), "cmo_14");
        // stochastic_rsi() returns StochasticRsiConfig; .k()/.d() give line refs
        assert_eq!(
            stochastic_rsi(14, 14, 3, 3).k().key(),
            "stochastic_rsi_k_14_14_3_3"
        );
        assert_eq!(
            stochastic_rsi(14, 14, 3, 3).d().key(),
            "stochastic_rsi_d_14_14_3_3"
        );
        assert_eq!(awesome_oscillator(5, 34).key(), "awesome_oscillator_5_34");
        assert_eq!(choppiness_index(14).key(), "choppiness_index_14");
    }

    #[test]
    fn test_stochastic_keys() {
        let stoch = stochastic(14, 3, 3);
        assert_eq!(stoch.k().key(), "stochastic_k_14_3_3");
        assert_eq!(stoch.d().key(), "stochastic_d_14_3_3");
    }
}
