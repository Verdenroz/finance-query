//! Technical analysis indicators for financial data.
//!
//! This module provides common technical indicators used by traders and analysts.
//! All indicators work with time series price data from OHLCV candles.
//!
//! # Available Indicators
//!
//! ## Moving Averages
//! - [`sma`] - Simple Moving Average
//! - [`ema`] - Exponential Moving Average
//!
//! ## Momentum Oscillators
//! - [`rsi`] - Relative Strength Index
//!
//! ## Trend Indicators
//! - [`macd`] - Moving Average Convergence Divergence
//!
//! ## Volatility Indicators
//! - [`bollinger_bands`] - Bollinger Bands
//! - [`atr`] - Average True Range
//!
//! # Example
//!
//! ```no_run
//! use finance_query::{Ticker, Interval, TimeRange};
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let ticker = Ticker::new("AAPL").await?;
//! let chart = ticker.chart(Interval::OneDay, TimeRange::ThreeMonths).await?;
//!
//! // Use Chart extension methods (requires "indicators" feature)
//! let sma_20 = chart.sma(20);
//! let rsi_14 = chart.rsi(14)?;
//! let atr_14 = chart.atr(14)?;
//!
//! // Or call indicators directly
//! let closes: Vec<f64> = chart.candles.iter().map(|c| c.close).collect();
//! let ema_12 = finance_query::indicators::ema(&closes, 12)?;
//! # Ok(())
//! # }
//! ```

mod accumulation_distribution;
mod adx;
mod alma;
mod aroon;
mod atr;
mod awesome_oscillator;
mod balance_of_power;
mod bollinger;
mod cci;
mod chaikin_oscillator;
mod choppiness_index;
mod cmf;
mod cmo;
mod coppock_curve;
mod custom;
#[cfg(feature = "dataframe")]
mod dataframe;
mod dema;
mod donchian_channels;
mod elder_ray;
mod ema;
mod fibonacci_retracement;
mod heikin_ashi;
mod hma;
mod ichimoku;
mod keltner_channels;
mod keys;
#[cfg(test)]
mod loop_identity;
mod macd;
mod mcginley_dynamic;
mod mfi;
mod momentum;
mod obv;
mod parabolic_sar;
mod patterns;
mod pivot_points;
mod roc;
mod rsi;
mod sma;
mod stochastic;
mod stochastic_rsi;
mod supertrend;
mod tema;
mod true_range;
mod vwap;
mod vwma;
mod williams_r;
mod wma;
mod zigzag;

// Summary module for batch indicator calculations
pub mod summary;

// Re-export all indicators and patterns
pub use accumulation_distribution::accumulation_distribution;
pub use adx::adx;
pub use alma::alma;
pub use aroon::{AroonResult, aroon};
pub use atr::atr;
pub use awesome_oscillator::awesome_oscillator;
pub use balance_of_power::balance_of_power;
pub use bollinger::{BollingerBandsResult, bollinger_bands};
pub use cci::cci;
pub use chaikin_oscillator::chaikin_oscillator;
pub use choppiness_index::choppiness_index;
pub use cmf::cmf;
pub use cmo::cmo;
pub use coppock_curve::coppock_curve;
#[doc(hidden)]
pub use custom::SeriesMap;
pub use custom::{CustomIndicator, IndicatorInput, IndicatorOutput};
pub use dema::dema;
pub use donchian_channels::{DonchianChannelsResult, donchian_channels};
pub use elder_ray::{ElderRayResult, elder_ray};
pub use ema::ema;
pub use fibonacci_retracement::{FibonacciLevels, fibonacci_retracement};
pub use heikin_ashi::heikin_ashi;
#[doc(hidden)]
pub use heikin_ashi::heikin_ashi_raw;
pub use hma::hma;
pub use ichimoku::{IchimokuResult, ichimoku};
pub use keltner_channels::{KeltnerChannelsResult, keltner_channels};
pub use macd::{MacdResult, macd};
pub use mcginley_dynamic::mcginley_dynamic;
pub use mfi::mfi;
pub use momentum::momentum;
pub use obv::obv;
pub use parabolic_sar::parabolic_sar;
pub use patterns::{CandlePattern, PatternSentiment, patterns};
pub use pivot_points::{PivotPoints, fibonacci_pivot_points, pivot_points};
pub use roc::roc;
pub use rsi::rsi;
pub use sma::sma;
pub use stochastic::{StochasticResult, stochastic};
pub use stochastic_rsi::stochastic_rsi;
pub use supertrend::{SupertrendResult, supertrend};
pub use tema::tema;
pub use true_range::true_range;
pub use vwap::vwap;
pub use vwma::vwma;
pub use williams_r::williams_r;
pub use wma::wma;
pub use zigzag::{ZigZagPoint, zigzag, zigzag_confirmations};

// Re-export summary types
pub use summary::{
    AroonData, BollingerBandsData, DonchianChannelsData, ElderRayData, IchimokuData,
    IndicatorsSummary, KeltnerChannelsData, MacdData, StochasticData, SupertrendData,
};

/// Error type for indicator calculations
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum IndicatorError {
    /// Not enough data points to calculate the indicator
    #[error("Insufficient data: need at least {need} data points, got {got}")]
    InsufficientData {
        /// Minimum number of data points required
        need: usize,
        /// Actual number of data points provided
        got: usize,
    },

    /// Input series passed to one calculation have different lengths
    #[error("Input series lengths must match")]
    LengthMismatch,

    /// A parameter is out of range or unsupported
    #[error("Invalid parameter '{param}': {reason}")]
    InvalidParameter {
        /// Parameter name
        param: String,
        /// Why the value was rejected
        reason: String,
    },

    /// Failure reported by a [`CustomIndicator`] implementation
    #[error("Custom indicator failed: {0}")]
    Custom(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl IndicatorError {
    /// Wrap a [`CustomIndicator`] author's own error, or a message string.
    pub fn custom(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        Self::Custom(error.into())
    }
}

/// Result type for indicator calculations
pub type Result<T> = std::result::Result<T, IndicatorError>;

// Out of line: inlining the error formatting slows the loops of the indicators it guards.
#[cold]
#[inline(never)]
pub(crate) fn invalid_parameter(param: &str, reason: std::fmt::Arguments<'_>) -> IndicatorError {
    IndicatorError::InvalidParameter {
        param: param.to_string(),
        reason: reason.to_string(),
    }
}

/// The last index of every `period`-bar window whose volumes are all zero.
///
/// Rolling volume sums leave rounding residue once the last traded bar leaves
/// the window, so volume-weighted indicators patch these windows afterwards.
/// Every run of `period` zeros covers a multiple of `period`, so checking only
/// those bars rules out most series before any run is tracked.
pub(crate) fn empty_volume_windows(
    volumes: &[f64],
    period: usize,
) -> impl Iterator<Item = usize> + '_ {
    let sampled_zero = volumes.iter().step_by(period).any(|&v| v == 0.0);
    let scanned = if sampled_zero { volumes } else { &[] };
    scanned
        .iter()
        .enumerate()
        .scan(0usize, move |run, (i, &v)| {
            *run = if v == 0.0 { *run + 1 } else { 0 };
            Some((*run >= period).then_some(i))
        })
        .flatten()
}

#[inline]
pub(crate) fn ensure_period(param: &str, period: usize) -> Result<()> {
    if period > 0 {
        return Ok(());
    }
    Err(invalid_parameter(
        param,
        format_args!("must be greater than 0"),
    ))
}

#[inline]
pub(crate) fn ensure_positive(param: &str, value: f64) -> Result<()> {
    if value.is_finite() && value > 0.0 {
        return Ok(());
    }
    Err(invalid_parameter(
        param,
        format_args!("must be finite and greater than 0, got {value}"),
    ))
}

/// Result of an indicator calculation
///
/// Different indicators return different types of data:
/// - Simple indicators (SMA, EMA, RSI, ATR) return a time series of values
/// - Complex indicators (MACD, Bollinger Bands) return multiple series
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum IndicatorResult {
    /// Single value time series (SMA, EMA, RSI, ATR, OBV, VWAP)
    Series(Vec<Option<f64>>),
    /// MACD result with three series
    Macd(MacdResult),
    /// Bollinger Bands with upper, middle, lower bands
    BollingerBands(BollingerBandsResult),
    /// Stochastic Oscillator result
    Stochastic(StochasticResult),
    /// Aroon result
    Aroon(AroonResult),
    /// SuperTrend result
    Supertrend(SupertrendResult),
    /// Ichimoku Cloud result
    Ichimoku(IchimokuResult),
    /// Elder Ray Index result
    ElderRay(ElderRayResult),
    /// Keltner Channels result
    KeltnerChannels(KeltnerChannelsResult),
    /// Donchian Channels result
    DonchianChannels(DonchianChannelsResult),
    /// Pivot Points result (standard or Fibonacci variant)
    PivotPoints(Vec<Option<PivotPoints>>),
    /// Heikin-Ashi transformed candles
    HeikinAshi(Vec<crate::Candle>),
    /// ZigZag swing points
    ZigZag(Vec<ZigZagPoint>),
    /// Fibonacci Retracement levels
    FibonacciRetracement(Vec<Option<FibonacciLevels>>),
}

/// Enum representing all available technical indicators.
///
/// Build one with its constructor (`Indicator::sma(20)`, `Indicator::macd(12, 26, 9)`).
/// Use it with `Ticker::indicator()` to calculate an indicator over a given
/// interval and time range.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Indicator {
    /// Simple Moving Average
    #[non_exhaustive]
    Sma {
        /// Averaging window
        period: usize,
    },
    /// Exponential Moving Average
    #[non_exhaustive]
    Ema {
        /// Smoothing period
        period: usize,
    },
    /// Relative Strength Index
    #[non_exhaustive]
    Rsi {
        /// Lookback period
        period: usize,
    },
    /// Moving Average Convergence Divergence
    #[non_exhaustive]
    Macd {
        /// Fast EMA period
        fast: usize,
        /// Slow EMA period
        slow: usize,
        /// Signal line EMA period
        signal: usize,
    },
    /// Bollinger Bands
    #[non_exhaustive]
    BollingerBands {
        /// SMA period
        period: usize,
        /// Standard deviation multiplier
        std_dev: f64,
    },
    /// Average True Range
    #[non_exhaustive]
    Atr {
        /// Lookback period
        period: usize,
    },
    /// On-Balance Volume
    #[non_exhaustive]
    Obv {},
    /// Volume Weighted Average Price
    #[non_exhaustive]
    Vwap {},
    /// Weighted Moving Average
    #[non_exhaustive]
    Wma {
        /// Lookback period
        period: usize,
    },
    /// Double Exponential Moving Average
    #[non_exhaustive]
    Dema {
        /// Lookback period
        period: usize,
    },
    /// Triple Exponential Moving Average
    #[non_exhaustive]
    Tema {
        /// Lookback period
        period: usize,
    },
    /// Hull Moving Average
    #[non_exhaustive]
    Hma {
        /// Lookback period
        period: usize,
    },
    /// Volume Weighted Moving Average
    #[non_exhaustive]
    Vwma {
        /// Lookback period
        period: usize,
    },
    /// Arnaud Legoux Moving Average
    #[non_exhaustive]
    Alma {
        /// Window period
        period: usize,
        /// Offset (typically 0.85)
        offset: f64,
        /// Sigma (typically 6.0)
        sigma: f64,
    },
    /// McGinley Dynamic
    #[non_exhaustive]
    McginleyDynamic {
        /// Lookback period
        period: usize,
    },
    /// Stochastic Oscillator
    #[non_exhaustive]
    Stochastic {
        /// %K period
        k_period: usize,
        /// %K slowing period
        k_slow: usize,
        /// %D period (SMA of %K)
        d_period: usize,
    },
    /// Stochastic RSI
    #[non_exhaustive]
    StochasticRsi {
        /// RSI period
        rsi_period: usize,
        /// Stochastic period applied to RSI
        stoch_period: usize,
        /// %K smoothing period
        k_period: usize,
        /// %D smoothing period
        d_period: usize,
    },
    /// Commodity Channel Index
    #[non_exhaustive]
    Cci {
        /// Lookback period
        period: usize,
    },
    /// Williams %R
    #[non_exhaustive]
    WilliamsR {
        /// Lookback period
        period: usize,
    },
    /// Rate of Change
    #[non_exhaustive]
    Roc {
        /// Lookback period
        period: usize,
    },
    /// Momentum
    #[non_exhaustive]
    Momentum {
        /// Lookback period
        period: usize,
    },
    /// Chande Momentum Oscillator
    #[non_exhaustive]
    Cmo {
        /// Lookback period
        period: usize,
    },
    /// Awesome Oscillator
    #[non_exhaustive]
    AwesomeOscillator {
        /// Fast SMA period
        fast: usize,
        /// Slow SMA period
        slow: usize,
    },
    /// Coppock Curve
    #[non_exhaustive]
    CoppockCurve {
        /// Long ROC period
        long_roc: usize,
        /// Short ROC period
        short_roc: usize,
        /// WMA smoothing period
        wma_period: usize,
    },
    /// Average Directional Index
    #[non_exhaustive]
    Adx {
        /// Lookback period
        period: usize,
    },
    /// Aroon
    #[non_exhaustive]
    Aroon {
        /// Lookback period
        period: usize,
    },
    /// Supertrend
    #[non_exhaustive]
    Supertrend {
        /// ATR period
        period: usize,
        /// ATR multiplier
        multiplier: f64,
    },
    /// Ichimoku Cloud
    #[non_exhaustive]
    Ichimoku {
        /// Conversion line period (Tenkan-sen)
        conversion: usize,
        /// Base line period (Kijun-sen)
        base: usize,
        /// Leading span B period (Senkou Span B)
        span_b: usize,
        /// Lagging span back-displacement (Chikou Span)
        lagging: usize,
        /// Forward displacement of the leading spans
        displacement: usize,
    },
    /// Parabolic SAR
    #[non_exhaustive]
    ParabolicSar {
        /// Acceleration factor step
        step: f64,
        /// Maximum acceleration factor
        max: f64,
    },
    /// Elder Ray Index
    #[non_exhaustive]
    ElderRay {
        /// Lookback period
        period: usize,
    },
    /// Keltner Channels
    #[non_exhaustive]
    KeltnerChannels {
        /// EMA period for the middle line
        period: usize,
        /// ATR period
        atr_period: usize,
        /// ATR multiplier for the bands
        multiplier: f64,
    },
    /// Donchian Channels
    #[non_exhaustive]
    DonchianChannels {
        /// Lookback period
        period: usize,
    },
    /// True Range
    #[non_exhaustive]
    TrueRange {},
    /// Choppiness Index
    #[non_exhaustive]
    ChoppinessIndex {
        /// Lookback period
        period: usize,
    },
    /// Money Flow Index
    #[non_exhaustive]
    Mfi {
        /// Lookback period
        period: usize,
    },
    /// Chaikin Money Flow
    #[non_exhaustive]
    Cmf {
        /// Lookback period
        period: usize,
    },
    /// Chaikin Oscillator
    #[non_exhaustive]
    ChaikinOscillator {},
    /// Accumulation/Distribution
    #[non_exhaustive]
    AccumulationDistribution {},
    /// Balance of Power
    #[non_exhaustive]
    BalanceOfPower {
        /// Smoothing period, or `None` for the raw per-bar value
        period: Option<usize>,
    },
    /// Standard (classic) Pivot Points, derived from the previous bar's high/low/close
    #[non_exhaustive]
    PivotPoints {},
    /// Fibonacci Pivot Points, derived from the previous bar's high/low/close
    #[non_exhaustive]
    FibonacciPivotPoints {},
    /// Heikin-Ashi candle transform
    #[non_exhaustive]
    HeikinAshi {},
    /// ZigZag with a reversal threshold
    #[non_exhaustive]
    ZigZag {
        /// Reversal threshold as a fraction (0.05 = 5%)
        deviation_rate: f64,
    },
    /// Fibonacci Retracement over a rolling lookback window
    #[non_exhaustive]
    FibonacciRetracement {
        /// Rolling window for the swing high and low
        period: usize,
    },
}

impl Indicator {
    /// Simple Moving Average.
    pub fn sma(period: usize) -> Self {
        Self::Sma { period }
    }

    /// Exponential Moving Average.
    pub fn ema(period: usize) -> Self {
        Self::Ema { period }
    }

    /// Relative Strength Index.
    pub fn rsi(period: usize) -> Self {
        Self::Rsi { period }
    }

    /// Moving Average Convergence Divergence.
    pub fn macd(fast: usize, slow: usize, signal: usize) -> Self {
        Self::Macd { fast, slow, signal }
    }

    /// Bollinger Bands.
    pub fn bollinger_bands(period: usize, std_dev: f64) -> Self {
        Self::BollingerBands { period, std_dev }
    }

    /// Average True Range.
    pub fn atr(period: usize) -> Self {
        Self::Atr { period }
    }

    /// On-Balance Volume.
    pub fn obv() -> Self {
        Self::Obv {}
    }

    /// Volume Weighted Average Price.
    pub fn vwap() -> Self {
        Self::Vwap {}
    }

    /// Weighted Moving Average.
    pub fn wma(period: usize) -> Self {
        Self::Wma { period }
    }

    /// Double Exponential Moving Average.
    pub fn dema(period: usize) -> Self {
        Self::Dema { period }
    }

    /// Triple Exponential Moving Average.
    pub fn tema(period: usize) -> Self {
        Self::Tema { period }
    }

    /// Hull Moving Average.
    pub fn hma(period: usize) -> Self {
        Self::Hma { period }
    }

    /// Volume Weighted Moving Average.
    pub fn vwma(period: usize) -> Self {
        Self::Vwma { period }
    }

    /// Arnaud Legoux Moving Average.
    pub fn alma(period: usize, offset: f64, sigma: f64) -> Self {
        Self::Alma {
            period,
            offset,
            sigma,
        }
    }

    /// McGinley Dynamic.
    pub fn mcginley_dynamic(period: usize) -> Self {
        Self::McginleyDynamic { period }
    }

    /// Stochastic Oscillator.
    pub fn stochastic(k_period: usize, k_slow: usize, d_period: usize) -> Self {
        Self::Stochastic {
            k_period,
            k_slow,
            d_period,
        }
    }

    /// Stochastic RSI.
    pub fn stochastic_rsi(
        rsi_period: usize,
        stoch_period: usize,
        k_period: usize,
        d_period: usize,
    ) -> Self {
        Self::StochasticRsi {
            rsi_period,
            stoch_period,
            k_period,
            d_period,
        }
    }

    /// Commodity Channel Index.
    pub fn cci(period: usize) -> Self {
        Self::Cci { period }
    }

    /// Williams %R.
    pub fn williams_r(period: usize) -> Self {
        Self::WilliamsR { period }
    }

    /// Rate of Change.
    pub fn roc(period: usize) -> Self {
        Self::Roc { period }
    }

    /// Momentum.
    pub fn momentum(period: usize) -> Self {
        Self::Momentum { period }
    }

    /// Chande Momentum Oscillator.
    pub fn cmo(period: usize) -> Self {
        Self::Cmo { period }
    }

    /// Awesome Oscillator.
    pub fn awesome_oscillator(fast: usize, slow: usize) -> Self {
        Self::AwesomeOscillator { fast, slow }
    }

    /// Coppock Curve.
    pub fn coppock_curve(long_roc: usize, short_roc: usize, wma_period: usize) -> Self {
        Self::CoppockCurve {
            long_roc,
            short_roc,
            wma_period,
        }
    }

    /// Average Directional Index.
    pub fn adx(period: usize) -> Self {
        Self::Adx { period }
    }

    /// Aroon.
    pub fn aroon(period: usize) -> Self {
        Self::Aroon { period }
    }

    /// Supertrend.
    pub fn supertrend(period: usize, multiplier: f64) -> Self {
        Self::Supertrend { period, multiplier }
    }

    /// Ichimoku Cloud.
    pub fn ichimoku(
        conversion: usize,
        base: usize,
        span_b: usize,
        lagging: usize,
        displacement: usize,
    ) -> Self {
        Self::Ichimoku {
            conversion,
            base,
            span_b,
            lagging,
            displacement,
        }
    }

    /// Parabolic SAR.
    pub fn parabolic_sar(step: f64, max: f64) -> Self {
        Self::ParabolicSar { step, max }
    }

    /// Elder Ray Index.
    pub fn elder_ray(period: usize) -> Self {
        Self::ElderRay { period }
    }

    /// Keltner Channels.
    pub fn keltner_channels(period: usize, atr_period: usize, multiplier: f64) -> Self {
        Self::KeltnerChannels {
            period,
            atr_period,
            multiplier,
        }
    }

    /// Donchian Channels.
    pub fn donchian_channels(period: usize) -> Self {
        Self::DonchianChannels { period }
    }

    /// True Range.
    pub fn true_range() -> Self {
        Self::TrueRange {}
    }

    /// Choppiness Index.
    pub fn choppiness_index(period: usize) -> Self {
        Self::ChoppinessIndex { period }
    }

    /// Money Flow Index.
    pub fn mfi(period: usize) -> Self {
        Self::Mfi { period }
    }

    /// Chaikin Money Flow.
    pub fn cmf(period: usize) -> Self {
        Self::Cmf { period }
    }

    /// Chaikin Oscillator.
    pub fn chaikin_oscillator() -> Self {
        Self::ChaikinOscillator {}
    }

    /// Accumulation/Distribution.
    pub fn accumulation_distribution() -> Self {
        Self::AccumulationDistribution {}
    }

    /// Balance of Power.
    pub fn balance_of_power(period: Option<usize>) -> Self {
        Self::BalanceOfPower { period }
    }

    /// Standard (classic) Pivot Points, derived from the previous bar's high/low/close.
    pub fn pivot_points() -> Self {
        Self::PivotPoints {}
    }

    /// Fibonacci Pivot Points, derived from the previous bar's high/low/close.
    pub fn fibonacci_pivot_points() -> Self {
        Self::FibonacciPivotPoints {}
    }

    /// Heikin-Ashi candle transform.
    pub fn heikin_ashi() -> Self {
        Self::HeikinAshi {}
    }

    /// ZigZag with a reversal threshold.
    pub fn zigzag(deviation_rate: f64) -> Self {
        Self::ZigZag { deviation_rate }
    }

    /// Fibonacci Retracement over a rolling lookback window.
    pub fn fibonacci_retracement(period: usize) -> Self {
        Self::FibonacciRetracement { period }
    }

    /// Get the human-readable name of the indicator
    pub fn name(&self) -> &'static str {
        match self {
            Self::Sma { .. } => "Simple Moving Average",
            Self::Ema { .. } => "Exponential Moving Average",
            Self::Rsi { .. } => "Relative Strength Index",
            Self::Macd { .. } => "MACD",
            Self::BollingerBands { .. } => "Bollinger Bands",
            Self::Atr { .. } => "Average True Range",
            Self::Obv { .. } => "On-Balance Volume",
            Self::Vwap { .. } => "VWAP",
            Self::Wma { .. } => "Weighted Moving Average",
            Self::Dema { .. } => "Double Exponential Moving Average",
            Self::Tema { .. } => "Triple Exponential Moving Average",
            Self::Hma { .. } => "Hull Moving Average",
            Self::Vwma { .. } => "Volume Weighted Moving Average",
            Self::Alma { .. } => "Arnaud Legoux Moving Average",
            Self::McginleyDynamic { .. } => "McGinley Dynamic",
            Self::Stochastic { .. } => "Stochastic Oscillator",
            Self::StochasticRsi { .. } => "Stochastic RSI",
            Self::Cci { .. } => "Commodity Channel Index",
            Self::WilliamsR { .. } => "Williams %R",
            Self::Roc { .. } => "Rate of Change",
            Self::Momentum { .. } => "Momentum",
            Self::Cmo { .. } => "Chande Momentum Oscillator",
            Self::AwesomeOscillator { .. } => "Awesome Oscillator",
            Self::CoppockCurve { .. } => "Coppock Curve",
            Self::Adx { .. } => "Average Directional Index",
            Self::Aroon { .. } => "Aroon",
            Self::Supertrend { .. } => "Supertrend",
            Self::Ichimoku { .. } => "Ichimoku Cloud",
            Self::ParabolicSar { .. } => "Parabolic SAR",
            Self::ElderRay { .. } => "Elder Ray Index",
            Self::KeltnerChannels { .. } => "Keltner Channels",
            Self::DonchianChannels { .. } => "Donchian Channels",
            Self::TrueRange { .. } => "True Range",
            Self::ChoppinessIndex { .. } => "Choppiness Index",
            Self::Mfi { .. } => "Money Flow Index",
            Self::Cmf { .. } => "Chaikin Money Flow",
            Self::ChaikinOscillator { .. } => "Chaikin Oscillator",
            Self::AccumulationDistribution { .. } => "Accumulation/Distribution",
            Self::BalanceOfPower { .. } => "Balance of Power",
            Self::PivotPoints { .. } => "Pivot Points (Standard)",
            Self::FibonacciPivotPoints { .. } => "Pivot Points (Fibonacci)",
            Self::HeikinAshi { .. } => "Heikin-Ashi",
            Self::ZigZag { .. } => "ZigZag",
            Self::FibonacciRetracement { .. } => "Fibonacci Retracement",
        }
    }

    /// Number of bars up to and including the first bar where every output of
    /// this indicator is defined: the index of that bar plus one.
    ///
    /// Used by the backtesting engine to compute the warmup period of a
    /// strategy from the indicators it requests.
    ///
    /// # Examples
    ///
    /// ```
    /// use finance_query::indicators::Indicator;
    ///
    /// assert_eq!(Indicator::sma(20).warmup_bars(), 20);
    /// assert_eq!(Indicator::macd(12, 26, 9).warmup_bars(), 34);
    /// assert_eq!(Indicator::bollinger_bands(20, 2.0).warmup_bars(), 20);
    /// ```
    pub fn warmup_bars(&self) -> usize {
        match *self {
            Self::Sma { period } => period,
            Self::Ema { period } => period,
            Self::Rsi { period } => period.saturating_add(1),
            Self::Macd { fast, slow, signal } => {
                slow.max(fast).saturating_add(signal).saturating_sub(1)
            }
            Self::BollingerBands { period, .. } => period,
            Self::Atr { period } => period,
            Self::Obv { .. } => 1,
            Self::Vwap { .. } => 1,
            Self::Wma { period } => period,
            Self::Dema { period } => period.saturating_mul(2).saturating_sub(1),
            Self::Tema { period } => period.saturating_mul(3).saturating_sub(2),
            Self::Hma { period } => period
                .saturating_add((period as f64).sqrt() as usize)
                .saturating_sub(1),
            Self::Vwma { period } => period,
            Self::Alma { period, .. } => period,
            Self::McginleyDynamic { period } => period,
            Self::Stochastic {
                k_period,
                k_slow,
                d_period,
            } => k_period
                .saturating_add(k_slow)
                .saturating_add(d_period)
                .saturating_sub(2),
            Self::StochasticRsi {
                rsi_period,
                stoch_period,
                k_period,
                d_period,
            } => rsi_period
                .saturating_add(stoch_period)
                .saturating_add(k_period)
                .saturating_add(d_period)
                .saturating_sub(2),
            Self::Cci { period } => period,
            Self::WilliamsR { period } => period,
            Self::Roc { period } => period.saturating_add(1),
            Self::Momentum { period } => period.saturating_add(1),
            Self::Cmo { period } => period.saturating_add(1),
            Self::AwesomeOscillator { slow, .. } => slow,
            Self::CoppockCurve {
                long_roc,
                short_roc,
                wma_period,
            } => long_roc.max(short_roc).saturating_add(wma_period),
            Self::Adx { period } => period.saturating_mul(2),
            Self::Aroon { period } => period.saturating_add(1),
            Self::Supertrend { period, .. } => period,
            Self::Ichimoku {
                conversion,
                base,
                span_b,
                lagging,
                displacement,
            } => conversion
                .max(base)
                .max(span_b)
                .saturating_add(displacement)
                .max(lagging.saturating_add(1)),
            Self::ParabolicSar { .. } => 3,
            Self::ElderRay { period } => period,
            Self::KeltnerChannels {
                period, atr_period, ..
            } => period.max(atr_period),
            Self::DonchianChannels { period } => period,
            Self::TrueRange { .. } => 1,
            Self::ChoppinessIndex { period } => period.saturating_add(1),
            Self::Mfi { period } => period.saturating_add(1),
            Self::Cmf { period } => period,
            Self::ChaikinOscillator { .. } => 10,
            Self::AccumulationDistribution { .. } => 1,
            Self::BalanceOfPower { period } => period.unwrap_or(1),
            Self::PivotPoints { .. } => 2,
            Self::FibonacciPivotPoints { .. } => 2,
            Self::HeikinAshi { .. } => 1,
            Self::ZigZag { .. } => 2,
            Self::FibonacciRetracement { period } => period,
        }
    }
}

/// Helper function to extract the last non-None value from a vector.
///
/// Useful for converting historical indicator values to latest value only.
///
/// # Example
///
/// ```
/// use finance_query::indicators::last_value;
///
/// let values = vec![None, None, Some(10.0), Some(20.0)];
/// assert_eq!(last_value(&values), Some(20.0));
/// ```
pub fn last_value(values: &[Option<f64>]) -> Option<f64> {
    values.iter().rev().find_map(|&v| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ichimoku_warmup_covers_every_output() {
        let highs: Vec<f64> = (0..200).map(|i| 100.0 + (i % 13) as f64).collect();
        let lows: Vec<f64> = highs.iter().map(|h| h - 2.0).collect();
        let closes: Vec<f64> = highs.iter().map(|h| h - 1.0).collect();
        let indicator = Indicator::ichimoku(9, 60, 52, 26, 26);

        let result = ichimoku(&highs, &lows, &closes, 9, 60, 52, 26, 26).unwrap();
        let first_defined = |series: &[Option<f64>]| series.iter().position(Option::is_some);

        let warmup = indicator.warmup_bars();
        assert_eq!(warmup, 86);
        assert_eq!(first_defined(&result.base_line), Some(59));
        assert_eq!(first_defined(&result.leading_span_a), Some(85));
        assert_eq!(first_defined(&result.leading_span_b), Some(77));
        assert!(
            [
                &result.conversion_line,
                &result.base_line,
                &result.leading_span_a,
                &result.leading_span_b,
            ]
            .into_iter()
            .all(|series| first_defined(series).is_some_and(|i| i < warmup))
        );
    }

    #[test]
    fn coppock_warmup_uses_the_longer_roc() {
        let closes: Vec<f64> = (0..60).map(|i| 100.0 + (i % 7) as f64).collect();
        let indicator = Indicator::coppock_curve(5, 14, 10);

        let result = coppock_curve(&closes, 5, 14, 10).unwrap();
        let first_defined = result.iter().position(Option::is_some).unwrap();

        assert_eq!(indicator.warmup_bars(), first_defined + 1);
    }

    #[test]
    fn test_last_value() {
        assert_eq!(last_value(&[None, None, Some(1.0), Some(2.0)]), Some(2.0));
        assert_eq!(last_value(&[None, None, Some(1.0), None]), Some(1.0));
        assert_eq!(last_value(&[None, None, None]), None);
        assert_eq!(last_value(&[]), None);
    }

    #[test]
    fn empty_volume_windows_match_a_full_scan() {
        for period in 1..=6 {
            for start in 0..12 {
                for run in 0..10 {
                    let volumes: Vec<f64> = (0..20)
                        .map(|i| {
                            if (start..start + run).contains(&i) {
                                0.0
                            } else {
                                1.0
                            }
                        })
                        .collect();
                    let expected: Vec<usize> = (0..volumes.len())
                        .filter(|&i| {
                            i + 1 >= period && volumes[i + 1 - period..=i].iter().all(|&v| v == 0.0)
                        })
                        .collect();
                    let found: Vec<usize> = empty_volume_windows(&volumes, period).collect();
                    assert_eq!(
                        found,
                        expected,
                        "period {period}, zeros at {start}..{}",
                        start + run
                    );
                }
            }
        }
    }

    #[test]
    fn warmup_bars_saturates_on_usize_max_periods() {
        let m = usize::MAX;
        let indicators = [
            Indicator::rsi(m),
            Indicator::macd(m, m, m),
            Indicator::dema(m),
            Indicator::tema(m),
            Indicator::hma(m),
            Indicator::stochastic(m, m, m),
            Indicator::stochastic_rsi(m, m, m, m),
            Indicator::roc(m),
            Indicator::momentum(m),
            Indicator::cmo(m),
            Indicator::coppock_curve(m, m, m),
            Indicator::adx(m),
            Indicator::aroon(m),
            Indicator::ichimoku(m, m, m, m, m),
            Indicator::choppiness_index(m),
            Indicator::mfi(m),
        ];
        for indicator in indicators {
            assert!(indicator.warmup_bars() >= m - 2, "{indicator:?}");
        }
    }
}
