//! Pre-built trading strategies.
//!
//! Ready-to-use strategy implementations that can be used directly with the backtest engine.
//! Each strategy implements the [`Strategy`] trait and can be customized via builder methods.
//!
//! Short signals are always emitted when the condition is met. Whether they are
//! *executed* is controlled solely by [`BacktestConfig::allow_short`](crate::BacktestConfig).
//!
//! # Available Strategies
//!
//! | Strategy | Description |
//! |----------|-------------|
//! | [`SmaCrossover`] | Dual SMA crossover (trend following) |
//! | [`RsiReversal`] | RSI mean reversion |
//! | [`MacdSignal`] | MACD line crossover |
//! | [`BollingerMeanReversion`] | Bollinger Bands mean reversion |
//! | [`SupertrendFollow`] | SuperTrend trend following |
//! | [`DonchianBreakout`] | Donchian channel breakout |
//!
//! # Example
//!
//! ```ignore
//! use finance_query::backtesting::{SmaCrossover, BacktestConfig};
//!
//! let strategy = SmaCrossover::new(10, 20);
//! let config = BacktestConfig::builder().allow_short(true).build().unwrap();
//! ```

use finance_query_types::indicators::Indicator;

use super::{IndicatorSeries, SeriesSlot, Signal, Strategy, StrategyContext};
use crate::error::{BacktestError, Result};
use crate::signal::SignalStrength;

/// SMA Crossover Strategy
///
/// Goes long when fast SMA crosses above slow SMA.
/// Exits when fast SMA crosses below slow SMA.
/// Emits short signals on bearish crossovers (execution gated by
/// [`BacktestConfig::allow_short`](crate::BacktestConfig)).
#[derive(Debug, Clone)]
pub struct SmaCrossover {
    /// Fast SMA period
    fast: usize,
    /// Slow SMA period
    slow: usize,
    fast_series: SeriesSlot,
    slow_series: SeriesSlot,
}

impl SmaCrossover {
    /// Create a new SMA crossover strategy.
    ///
    /// A run fails with [`BacktestError::InvalidParameter`] unless `fast` is
    /// less than `slow`.
    pub fn new(fast: usize, slow: usize) -> Self {
        Self {
            fast,
            slow,
            fast_series: SeriesSlot::new(Indicator::sma(fast).key(0).unwrap_or_default()),
            slow_series: SeriesSlot::new(Indicator::sma(slow).key(0).unwrap_or_default()),
        }
    }

    /// Fast SMA period
    pub fn fast(&self) -> usize {
        self.fast
    }

    /// Slow SMA period
    pub fn slow(&self) -> usize {
        self.slow
    }
}

impl Default for SmaCrossover {
    fn default() -> Self {
        Self::new(10, 20)
    }
}

impl Strategy for SmaCrossover {
    fn name(&self) -> &str {
        "SMA Crossover"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![Indicator::sma(self.fast), Indicator::sma(self.slow)]
    }

    fn setup(&mut self, indicators: IndicatorSeries<'_>) -> Result<()> {
        if self.fast >= self.slow {
            return Err(BacktestError::invalid_param(
                "fast",
                "must be less than slow",
            ));
        }
        self.fast_series.resolve(indicators);
        self.slow_series.resolve(indicators);
        Ok(())
    }

    fn warmup_period(&self) -> usize {
        self.slow.max(self.fast) + 1
    }

    fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
        let candle = ctx.current_candle();
        let i = ctx.index;
        if i == 0 {
            return Ok(Signal::hold());
        }

        let fast_vals = ctx.series(&self.fast_series);
        let slow_vals = ctx.series(&self.slow_series);
        let (Some(fast_vals), Some(slow_vals)) = (fast_vals, slow_vals) else {
            return Ok(Signal::hold());
        };

        let get = |vals: &[Option<f64>], idx: usize| vals.get(idx).and_then(|&v| v);
        let (Some(fn_), Some(sn), Some(fp), Some(sp)) = (
            get(fast_vals, i),
            get(slow_vals, i),
            get(fast_vals, i - 1),
            get(slow_vals, i - 1),
        ) else {
            return Ok(Signal::hold());
        };

        // Bullish crossover: fast crosses above slow
        if fp <= sp && fn_ > sn {
            if ctx.is_short() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_reason("SMA bullish crossover - close short"));
            }
            if !ctx.has_position() {
                return Ok(Signal::long(candle.timestamp, candle.close)
                    .with_reason("SMA bullish crossover"));
            }
        }

        // Bearish crossover: fast crosses below slow
        if fp >= sp && fn_ < sn {
            if ctx.is_long() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_reason("SMA bearish crossover - close long"));
            }
            if !ctx.has_position() {
                return Ok(Signal::short(candle.timestamp, candle.close)
                    .with_reason("SMA bearish crossover"));
            }
        }
        Ok(Signal::hold())
    }
}

/// RSI Reversal Strategy
///
/// Goes long when RSI crosses above oversold level.
/// Exits the long when RSI crosses back below the overbought level.
/// Emits short signals when RSI crosses below overbought (execution gated by
/// [`BacktestConfig::allow_short`](crate::BacktestConfig)).
#[derive(Debug, Clone)]
pub struct RsiReversal {
    /// RSI period
    period: usize,
    /// Oversold threshold (default 30)
    oversold: f64,
    /// Overbought threshold (default 70)
    overbought: f64,
    rsi_series: SeriesSlot,
}

impl RsiReversal {
    /// Create a new RSI reversal strategy
    pub fn new(period: usize) -> Self {
        Self {
            period,
            oversold: 30.0,
            overbought: 70.0,
            rsi_series: SeriesSlot::new(Indicator::rsi(period).key(0).unwrap_or_default()),
        }
    }

    /// Set custom oversold/overbought thresholds.
    ///
    /// A run fails with [`BacktestError::InvalidParameter`] unless
    /// `0 <= oversold < overbought <= 100`.
    pub fn with_thresholds(mut self, oversold: f64, overbought: f64) -> Self {
        self.oversold = oversold;
        self.overbought = overbought;
        self
    }

    /// RSI period
    pub fn period(&self) -> usize {
        self.period
    }

    /// Oversold threshold
    pub fn oversold(&self) -> f64 {
        self.oversold
    }

    /// Overbought threshold
    pub fn overbought(&self) -> f64 {
        self.overbought
    }
}

impl Default for RsiReversal {
    fn default() -> Self {
        Self::new(14)
    }
}

impl Strategy for RsiReversal {
    fn name(&self) -> &str {
        "RSI Reversal"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![Indicator::rsi(self.period)]
    }

    fn setup(&mut self, indicators: IndicatorSeries<'_>) -> Result<()> {
        if !(self.overbought.is_finite() && self.overbought <= 100.0) {
            return Err(BacktestError::invalid_param(
                "overbought",
                "must be finite and at most 100",
            ));
        }
        if !(0.0 <= self.oversold && self.oversold < self.overbought) {
            return Err(BacktestError::invalid_param(
                "oversold",
                "must be at least 0 and below overbought",
            ));
        }
        self.rsi_series.resolve(indicators);
        Ok(())
    }

    fn warmup_period(&self) -> usize {
        self.period + 2
    }

    fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
        let candle = ctx.current_candle();
        let i = ctx.index;

        let rsi_vals = ctx.series(&self.rsi_series);
        let Some(rsi_vals) = rsi_vals else {
            return Ok(Signal::hold());
        };
        let get = |idx: usize| rsi_vals.get(idx).and_then(|&v| v);
        let Some(rsi_val) = get(i) else {
            return Ok(Signal::hold());
        };
        let rsi_prev = if i > 0 { get(i - 1) } else { None };

        // Bullish: RSI crosses above oversold
        if let Some(prev) = rsi_prev
            && prev <= self.oversold
            && rsi_val > self.oversold
        {
            // Graded on the pre-cross value: the deeper RSI dipped before
            // reversing, the stronger the signal.
            let strength = if prev < 20.0 {
                SignalStrength::strong()
            } else if prev < 25.0 {
                SignalStrength::medium()
            } else {
                SignalStrength::weak()
            };
            if ctx.is_short() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_strength(strength)
                    .with_reason(format!(
                        "RSI crossed above {:.0} - close short",
                        self.oversold
                    )));
            }
            if !ctx.has_position() {
                return Ok(Signal::long(candle.timestamp, candle.close)
                    .with_strength(strength)
                    .with_reason(format!("RSI crossed above {:.0}", self.oversold)));
            }
        }

        // Bearish: RSI crosses below overbought
        if let Some(prev) = rsi_prev
            && prev >= self.overbought
            && rsi_val < self.overbought
        {
            let strength = if prev > 80.0 {
                SignalStrength::strong()
            } else if prev > 75.0 {
                SignalStrength::medium()
            } else {
                SignalStrength::weak()
            };
            if ctx.is_long() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_strength(strength)
                    .with_reason(format!(
                        "RSI crossed below {:.0} - close long",
                        self.overbought
                    )));
            }
            if !ctx.has_position() {
                return Ok(Signal::short(candle.timestamp, candle.close)
                    .with_strength(strength)
                    .with_reason(format!("RSI crossed below {:.0}", self.overbought)));
            }
        }
        Ok(Signal::hold())
    }
}

/// MACD Signal Strategy
///
/// Goes long when MACD line crosses above signal line.
/// Exits when MACD line crosses below signal line.
/// Emits short signals on bearish crossovers (execution gated by
/// [`BacktestConfig::allow_short`](crate::BacktestConfig)).
#[derive(Debug, Clone)]
pub struct MacdSignal {
    /// Fast EMA period
    fast: usize,
    /// Slow EMA period
    slow: usize,
    /// Signal line period
    signal: usize,
    line_series: SeriesSlot,
    sig_series: SeriesSlot,
}

impl MacdSignal {
    /// Create a new MACD signal strategy
    pub fn new(fast: usize, slow: usize, signal: usize) -> Self {
        let indicator = Indicator::macd(fast, slow, signal);
        Self {
            fast,
            slow,
            signal,
            line_series: SeriesSlot::new(indicator.key(0).unwrap_or_default()),
            sig_series: SeriesSlot::new(indicator.key(1).unwrap_or_default()),
        }
    }

    /// Fast EMA period
    pub fn fast(&self) -> usize {
        self.fast
    }

    /// Slow EMA period
    pub fn slow(&self) -> usize {
        self.slow
    }

    /// Signal line period
    pub fn signal(&self) -> usize {
        self.signal
    }
}

impl Default for MacdSignal {
    fn default() -> Self {
        Self::new(12, 26, 9)
    }
}

impl Strategy for MacdSignal {
    fn name(&self) -> &str {
        "MACD Signal"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![Indicator::macd(self.fast, self.slow, self.signal)]
    }

    fn setup(&mut self, indicators: IndicatorSeries<'_>) -> Result<()> {
        self.line_series.resolve(indicators);
        self.sig_series.resolve(indicators);
        Ok(())
    }

    fn warmup_period(&self) -> usize {
        self.slow + self.signal
    }

    fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
        let candle = ctx.current_candle();
        let i = ctx.index;
        if i == 0 {
            return Ok(Signal::hold());
        }

        let line_vals = ctx.series(&self.line_series);
        let sig_vals = ctx.series(&self.sig_series);
        let (Some(line_vals), Some(sig_vals)) = (line_vals, sig_vals) else {
            return Ok(Signal::hold());
        };

        let get = |vals: &[Option<f64>], idx: usize| vals.get(idx).and_then(|&v| v);
        let (Some(ln), Some(sn), Some(lp), Some(sp)) = (
            get(line_vals, i),
            get(sig_vals, i),
            get(line_vals, i - 1),
            get(sig_vals, i - 1),
        ) else {
            return Ok(Signal::hold());
        };

        // MACD line and signal line are stored separately by the engine
        // Bullish crossover
        if lp <= sp && ln > sn {
            if ctx.is_short() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_reason("MACD bullish crossover - close short"));
            }
            if !ctx.has_position() {
                return Ok(Signal::long(candle.timestamp, candle.close)
                    .with_reason("MACD bullish crossover"));
            }
        }

        // Bearish crossover
        if lp >= sp && ln < sn {
            if ctx.is_long() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_reason("MACD bearish crossover - close long"));
            }
            if !ctx.has_position() {
                return Ok(Signal::short(candle.timestamp, candle.close)
                    .with_reason("MACD bearish crossover"));
            }
        }
        Ok(Signal::hold())
    }
}

/// Bollinger Bands Mean Reversion Strategy
///
/// Goes long when price touches lower band (oversold).
/// Exits when price reaches middle or upper band.
/// Emits short signals when price touches upper band (execution gated by
/// [`BacktestConfig::allow_short`](crate::BacktestConfig)).
///
/// # Signal Strength
///
/// All entry signals emit at default strength (`1.0`). Strength is not scaled
/// by how far price has penetrated through the band. This differs from
/// [`RsiReversal`], which grades strength by RSI extremity. If you are relying
/// on [`BacktestConfig::min_signal_strength`](crate::BacktestConfig::min_signal_strength) to filter signals in a portfolio
/// context, all Bollinger entries will pass the threshold equally.
#[derive(Debug, Clone)]
pub struct BollingerMeanReversion {
    /// SMA period for middle band
    period: usize,
    /// Standard deviation multiplier
    std_dev: f64,
    /// Exit at middle band (true) or upper/lower band (false)
    exit_at_middle: bool,
    lower_series: SeriesSlot,
    middle_series: SeriesSlot,
    upper_series: SeriesSlot,
}

impl BollingerMeanReversion {
    /// Create a new Bollinger mean reversion strategy.
    ///
    /// A run fails with [`BacktestError::Indicator`] wrapping
    /// `IndicatorError::InvalidParameter` unless `std_dev` is finite and positive.
    pub fn new(period: usize, std_dev: f64) -> Self {
        let indicator = Indicator::bollinger_bands(period, std_dev);
        Self {
            period,
            std_dev,
            exit_at_middle: true,
            upper_series: SeriesSlot::new(indicator.key(0).unwrap_or_default()),
            middle_series: SeriesSlot::new(indicator.key(1).unwrap_or_default()),
            lower_series: SeriesSlot::new(indicator.key(2).unwrap_or_default()),
        }
    }

    /// Set exit target (middle band or opposite band)
    pub fn exit_at_middle(mut self, at_middle: bool) -> Self {
        self.exit_at_middle = at_middle;
        self
    }

    /// SMA period
    pub fn period(&self) -> usize {
        self.period
    }

    /// Standard deviation multiplier
    pub fn std_dev(&self) -> f64 {
        self.std_dev
    }

    /// Whether the exit triggers at the middle band
    pub fn exits_at_middle(&self) -> bool {
        self.exit_at_middle
    }
}

impl Default for BollingerMeanReversion {
    fn default() -> Self {
        Self::new(20, 2.0)
    }
}

impl Strategy for BollingerMeanReversion {
    fn name(&self) -> &str {
        "Bollinger Mean Reversion"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![Indicator::bollinger_bands(self.period, self.std_dev)]
    }

    fn setup(&mut self, indicators: IndicatorSeries<'_>) -> Result<()> {
        self.lower_series.resolve(indicators);
        self.middle_series.resolve(indicators);
        self.upper_series.resolve(indicators);
        Ok(())
    }

    fn warmup_period(&self) -> usize {
        self.period
    }

    fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
        let candle = ctx.current_candle();
        let close = candle.close;
        let i = ctx.index;

        let lower_vals = ctx.series(&self.lower_series);
        let middle_vals = ctx.series(&self.middle_series);
        let upper_vals = ctx.series(&self.upper_series);
        let (Some(lower_vals), Some(middle_vals), Some(upper_vals)) =
            (lower_vals, middle_vals, upper_vals)
        else {
            return Ok(Signal::hold());
        };

        let get = |vals: &[Option<f64>], idx: usize| vals.get(idx).and_then(|&v| v);
        let (Some(lower_val), Some(middle_val), Some(upper_val)) =
            (get(lower_vals, i), get(middle_vals, i), get(upper_vals, i))
        else {
            return Ok(Signal::hold());
        };

        // Long entry: price at or below lower band
        if close <= lower_val && !ctx.has_position() {
            return Ok(
                Signal::long(candle.timestamp, close).with_reason("Price at lower Bollinger Band")
            );
        }

        // Long exit
        if ctx.is_long() {
            let exit_level = if self.exit_at_middle {
                middle_val
            } else {
                upper_val
            };
            if close >= exit_level {
                return Ok(Signal::exit(candle.timestamp, close).with_reason(format!(
                    "Price reached {} Bollinger Band",
                    if self.exit_at_middle {
                        "middle"
                    } else {
                        "upper"
                    }
                )));
            }
        }

        // Short entry: price at or above upper band
        if close >= upper_val && !ctx.has_position() {
            return Ok(
                Signal::short(candle.timestamp, close).with_reason("Price at upper Bollinger Band")
            );
        }

        // Short exit
        if ctx.is_short() {
            let exit_level = if self.exit_at_middle {
                middle_val
            } else {
                lower_val
            };
            if close <= exit_level {
                return Ok(Signal::exit(candle.timestamp, close).with_reason(format!(
                    "Price reached {} Bollinger Band",
                    if self.exit_at_middle {
                        "middle"
                    } else {
                        "lower"
                    }
                )));
            }
        }
        Ok(Signal::hold())
    }
}

/// SuperTrend Following Strategy
///
/// Goes long when SuperTrend turns bullish (uptrend).
/// Emits short signals when SuperTrend turns bearish (execution gated by
/// [`BacktestConfig::allow_short`](crate::BacktestConfig)).
#[derive(Debug, Clone)]
pub struct SupertrendFollow {
    /// ATR period
    period: usize,
    /// ATR multiplier
    multiplier: f64,
    uptrend_series: SeriesSlot,
}

impl SupertrendFollow {
    /// Create a new SuperTrend following strategy.
    ///
    /// A run fails with [`BacktestError::Indicator`] wrapping
    /// `IndicatorError::InvalidParameter` unless `multiplier` is finite and
    /// positive.
    pub fn new(period: usize, multiplier: f64) -> Self {
        Self {
            period,
            multiplier,
            uptrend_series: SeriesSlot::new(
                Indicator::supertrend(period, multiplier)
                    .key(1)
                    .unwrap_or_default(),
            ),
        }
    }

    /// ATR period
    pub fn period(&self) -> usize {
        self.period
    }

    /// ATR multiplier
    pub fn multiplier(&self) -> f64 {
        self.multiplier
    }
}

impl Default for SupertrendFollow {
    fn default() -> Self {
        Self::new(10, 3.0)
    }
}

impl Strategy for SupertrendFollow {
    fn name(&self) -> &str {
        "SuperTrend Follow"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![Indicator::supertrend(self.period, self.multiplier)]
    }

    fn setup(&mut self, indicators: IndicatorSeries<'_>) -> Result<()> {
        self.uptrend_series.resolve(indicators);
        Ok(())
    }

    fn warmup_period(&self) -> usize {
        self.period + 1
    }

    fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
        let candle = ctx.current_candle();
        let i = ctx.index;

        let vals = ctx.series(&self.uptrend_series);
        let Some(vals) = vals else {
            return Ok(Signal::hold());
        };
        let get = |idx: usize| vals.get(idx).and_then(|&v| v);
        let (Some(now), Some(prev)) = (get(i), if i > 0 { get(i - 1) } else { None }) else {
            return Ok(Signal::hold());
        };

        let is_uptrend = now > 0.5;
        let was_uptrend = prev > 0.5;

        // Trend changed to bullish
        if is_uptrend && !was_uptrend {
            if ctx.is_short() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_reason("SuperTrend turned bullish - close short"));
            }
            if !ctx.has_position() {
                return Ok(Signal::long(candle.timestamp, candle.close)
                    .with_reason("SuperTrend turned bullish"));
            }
        }

        // Trend changed to bearish
        if !is_uptrend && was_uptrend {
            if ctx.is_long() {
                return Ok(Signal::exit(candle.timestamp, candle.close)
                    .with_reason("SuperTrend turned bearish - close long"));
            }
            if !ctx.has_position() {
                return Ok(Signal::short(candle.timestamp, candle.close)
                    .with_reason("SuperTrend turned bearish"));
            }
        }
        Ok(Signal::hold())
    }
}

/// Donchian Channel Breakout Strategy
///
/// Goes long when price breaks above upper channel (new high).
/// Exits when price falls back to the middle channel. With
/// `exit_at_middle(false)` it holds until price breaks below the lower
/// channel (new low).
/// Emits short signals on downward breakouts (execution gated by
/// [`BacktestConfig::allow_short`](crate::BacktestConfig)).
#[derive(Debug, Clone)]
pub struct DonchianBreakout {
    /// Channel period
    period: usize,
    /// Use middle channel for exit (true) or opposite channel (false)
    exit_at_middle: bool,
    upper_series: SeriesSlot,
    middle_series: SeriesSlot,
    lower_series: SeriesSlot,
}

impl DonchianBreakout {
    /// Create a new Donchian breakout strategy
    pub fn new(period: usize) -> Self {
        let indicator = Indicator::donchian_channels(period);
        Self {
            period,
            exit_at_middle: true,
            upper_series: SeriesSlot::new(indicator.key(0).unwrap_or_default()),
            middle_series: SeriesSlot::new(indicator.key(1).unwrap_or_default()),
            lower_series: SeriesSlot::new(indicator.key(2).unwrap_or_default()),
        }
    }

    /// Set exit at middle channel
    pub fn exit_at_middle(mut self, at_middle: bool) -> Self {
        self.exit_at_middle = at_middle;
        self
    }

    /// Channel lookback period
    pub fn period(&self) -> usize {
        self.period
    }

    /// Whether the exit triggers at the middle band
    pub fn exits_at_middle(&self) -> bool {
        self.exit_at_middle
    }
}

impl Default for DonchianBreakout {
    fn default() -> Self {
        Self::new(20)
    }
}

impl Strategy for DonchianBreakout {
    fn name(&self) -> &str {
        "Donchian Breakout"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![Indicator::donchian_channels(self.period)]
    }

    fn setup(&mut self, indicators: IndicatorSeries<'_>) -> Result<()> {
        self.upper_series.resolve(indicators);
        self.middle_series.resolve(indicators);
        self.lower_series.resolve(indicators);
        Ok(())
    }

    fn warmup_period(&self) -> usize {
        self.period + 1
    }

    fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
        let candle = ctx.current_candle();
        let close = candle.close;
        let i = ctx.index;

        let upper_vals = ctx.series(&self.upper_series);
        let middle_vals = ctx.series(&self.middle_series);
        let lower_vals = ctx.series(&self.lower_series);
        let (Some(upper_vals), Some(middle_vals), Some(lower_vals)) =
            (upper_vals, middle_vals, lower_vals)
        else {
            return Ok(Signal::hold());
        };
        let get = |vals: &[Option<f64>], idx: usize| vals.get(idx).and_then(|&v| v);
        let (Some(_upper_val), Some(middle_val), Some(_lower_val)) =
            (get(upper_vals, i), get(middle_vals, i), get(lower_vals, i))
        else {
            return Ok(Signal::hold());
        };
        let prev_upper = if i > 0 { get(upper_vals, i - 1) } else { None };
        let prev_lower = if i > 0 { get(lower_vals, i - 1) } else { None };

        // Breakout above the *previous* bar's upper channel level → go long.
        // Using the lagged level rather than the current bar's channel prevents
        // look-ahead bias: the current bar's Donchian high is computed using the
        // close of that same bar, so comparing `close > current_upper` would
        // trivially never trigger (the close can equal but not exceed the max
        // of the window it belongs to).  The lagged level is the natural
        // reference point for a confirmed breakout signal.
        if let Some(prev_up) = prev_upper
            && close > prev_up
        {
            if ctx.is_short() {
                return Ok(Signal::exit(candle.timestamp, close)
                    .with_reason("Donchian upper channel breakout - close short"));
            }
            if !ctx.has_position() {
                return Ok(Signal::long(candle.timestamp, close)
                    .with_reason("Donchian upper channel breakout"));
            }
        }

        // Breakdown below the *previous* bar's lower channel level (same
        // lagged-reference rationale as the upper channel breakout above).
        if let Some(prev_low) = prev_lower
            && close < prev_low
        {
            if ctx.is_long() {
                return Ok(Signal::exit(candle.timestamp, close)
                    .with_reason("Donchian lower channel breakdown - close long"));
            }
            if !ctx.has_position() {
                return Ok(Signal::short(candle.timestamp, close)
                    .with_reason("Donchian lower channel breakdown"));
            }
        }

        // Exit long at middle
        if ctx.is_long() && self.exit_at_middle && close <= middle_val {
            return Ok(Signal::exit(candle.timestamp, close)
                .with_reason("Price reached Donchian middle channel"));
        }

        // Exit short at middle
        if ctx.is_short() && self.exit_at_middle && close >= middle_val {
            return Ok(Signal::exit(candle.timestamp, close)
                .with_reason("Price reached Donchian middle channel"));
        }
        Ok(Signal::hold())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategy::{SlotSink, SlotTable};
    use crate::{Position, PositionSide};
    use finance_query_types::Candle;
    use finance_query_types::indicators::{IndicatorError, SeriesMap};

    fn make_candle(ts: i64, close: f64) -> Candle {
        Candle::__new(ts, close, close, close, close, 1000.0, None, None)
    }

    #[test]
    fn test_sma_crossover_default() {
        let s = SmaCrossover::default();
        assert_eq!(s.fast(), 10);
        assert_eq!(s.slow(), 20);
    }

    #[test]
    fn test_sma_crossover_custom() {
        let s = SmaCrossover::new(5, 15);
        assert_eq!(s.fast(), 5);
        assert_eq!(s.slow(), 15);
    }

    #[test]
    fn test_rsi_default() {
        let s = RsiReversal::default();
        assert_eq!(s.period, 14);
        assert!((s.oversold - 30.0).abs() < 0.01);
        assert!((s.overbought - 70.0).abs() < 0.01);
    }

    #[test]
    fn test_rsi_with_thresholds() {
        let s = RsiReversal::new(10).with_thresholds(25.0, 75.0);
        assert_eq!(s.period, 10);
        assert!((s.oversold - 25.0).abs() < 0.01);
        assert!((s.overbought - 75.0).abs() < 0.01);
    }

    #[test]
    fn test_macd_default() {
        let s = MacdSignal::default();
        assert_eq!(s.fast, 12);
        assert_eq!(s.slow, 26);
        assert_eq!(s.signal, 9);
    }

    #[test]
    fn test_bollinger_default() {
        let s = BollingerMeanReversion::default();
        assert_eq!(s.period, 20);
        assert!((s.std_dev - 2.0).abs() < 0.01);
    }

    #[test]
    fn test_supertrend_default() {
        let s = SupertrendFollow::default();
        assert_eq!(s.period, 10);
        assert!((s.multiplier - 3.0).abs() < 0.01);
    }

    #[test]
    fn test_donchian_default() {
        let s = DonchianBreakout::default();
        assert_eq!(s.period, 20);
        assert!(s.exit_at_middle);
    }

    #[test]
    fn test_strategy_names() {
        assert_eq!(SmaCrossover::default().name(), "SMA Crossover");
        assert_eq!(RsiReversal::default().name(), "RSI Reversal");
        assert_eq!(MacdSignal::default().name(), "MACD Signal");
        assert_eq!(
            BollingerMeanReversion::default().name(),
            "Bollinger Mean Reversion"
        );
        assert_eq!(SupertrendFollow::default().name(), "SuperTrend Follow");
        assert_eq!(DonchianBreakout::default().name(), "Donchian Breakout");
    }

    #[test]
    fn test_required_indicators() {
        let sma = SmaCrossover::new(5, 10);
        let indicators = sma.required_indicators();
        assert_eq!(indicators.len(), 2);
        assert_eq!(indicators[0], Indicator::sma(5));
        assert_eq!(indicators[1], Indicator::sma(10));

        let rsi = RsiReversal::new(14);
        let indicators = rsi.required_indicators();
        assert_eq!(indicators.len(), 1);
        assert_eq!(indicators[0], Indicator::rsi(14));
    }

    #[test]
    fn test_sma_crossover_fires_on_touch() {
        use crate::signal::SignalDirection;

        let strategy = SmaCrossover::new(5, 10);
        let candles = vec![make_candle(1, 100.0), make_candle(2, 101.0)];
        let mut indicators = SeriesMap::default();
        indicators.insert("sma_5".to_string(), vec![Some(10.0), Some(11.0)]);
        indicators.insert("sma_10".to_string(), vec![Some(10.0), Some(10.0)]);

        let ctx = StrategyContext {
            candles: &candles,
            index: 1,
            position: None,
            equity: 10_000.0,
            indicators: &indicators,
            slots: Default::default(),
            extremes: None,
            indicator_index: None,
        };

        // fast was exactly equal to slow (10 == 10), now above (11 > 10)
        let signal = strategy.on_candle(&ctx).unwrap();
        assert_eq!(signal.direction, SignalDirection::Long);
    }

    fn ctx_at<'a>(
        candles: &'a [Candle],
        indicators: &'a SeriesMap,
        slots: &'a SlotTable<'a>,
    ) -> StrategyContext<'a> {
        StrategyContext {
            candles,
            index: candles.len() - 1,
            position: None,
            equity: 10_000.0,
            indicators,
            slots,
            extremes: None,
            indicator_index: None,
        }
    }

    #[test]
    fn setup_resolves_each_key_to_its_own_series() {
        use crate::signal::SignalDirection;

        let mut strategy = SmaCrossover::new(5, 10);
        let candles = vec![make_candle(1, 100.0), make_candle(2, 101.0)];
        let mut indicators = SeriesMap::default();
        indicators.insert("rsi_14".to_string(), vec![Some(50.0), Some(50.0)]);
        indicators.insert("sma_10".to_string(), vec![Some(10.0), Some(10.0)]);
        indicators.insert("sma_5".to_string(), vec![Some(9.0), Some(11.0)]);
        let sink = SlotSink::new();
        strategy
            .setup(IndicatorSeries::new(&indicators, &sink))
            .unwrap();
        let table = sink.take();
        assert_eq!(
            table.series,
            [&[Some(9.0), Some(11.0)][..], &[Some(10.0), Some(10.0)][..]]
        );

        let empty = SeriesMap::default();
        let ctx = ctx_at(&candles, &empty, &table);
        assert_eq!(
            ctx.series(&strategy.fast_series),
            Some(&[Some(9.0), Some(11.0)][..])
        );
        let signal = strategy.on_candle(&ctx).unwrap();
        assert_eq!(signal.direction, SignalDirection::Long);
    }

    #[test]
    fn a_strategy_set_up_twice_reads_the_series_of_its_latest_setup() {
        let candles = vec![make_candle(1, 100.0), make_candle(2, 101.0)];
        let mut first = SeriesMap::default();
        first.insert("sma_5".to_string(), vec![Some(1.0), Some(1.0)]);
        first.insert("sma_10".to_string(), vec![Some(2.0), Some(2.0)]);
        let mut second = SeriesMap::default();
        second.insert("rsi_14".to_string(), vec![Some(50.0), Some(50.0)]);
        second.insert("sma_5".to_string(), vec![Some(3.0), Some(3.0)]);
        second.insert("sma_10".to_string(), vec![Some(4.0), Some(4.0)]);

        let mut strategy = SmaCrossover::new(5, 10);
        let first_sink = SlotSink::new();
        strategy
            .setup(IndicatorSeries::new(&first, &first_sink))
            .unwrap();
        let first_table = first_sink.take();

        let second_sink = SlotSink::new();
        RsiReversal::new(14)
            .setup(IndicatorSeries::new(&second, &second_sink))
            .unwrap();
        strategy
            .setup(IndicatorSeries::new(&second, &second_sink))
            .unwrap();
        let second_table = second_sink.take();

        let second_ctx = ctx_at(&candles, &second, &second_table);
        assert_eq!(
            second_ctx.series(&strategy.fast_series),
            Some(&[Some(3.0), Some(3.0)][..])
        );
        assert_eq!(
            second_ctx.series(&strategy.slow_series),
            Some(&[Some(4.0), Some(4.0)][..])
        );
        let first_ctx = ctx_at(&candles, &first, &first_table);
        assert_eq!(
            first_ctx.series(&strategy.fast_series),
            Some(&[Some(1.0), Some(1.0)][..])
        );
    }

    #[derive(Clone)]
    struct WithoutSetup<S>(S);

    impl<S: Strategy> Strategy for WithoutSetup<S> {
        fn name(&self) -> &str {
            self.0.name()
        }

        fn required_indicators(&self) -> Vec<Indicator> {
            self.0.required_indicators()
        }

        fn warmup_period(&self) -> usize {
            self.0.warmup_period()
        }

        fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
            self.0.on_candle(ctx)
        }
    }

    #[test]
    fn a_slot_resolved_in_an_earlier_run_reads_by_key() {
        let mut reused = SmaCrossover::new(3, 6);
        let mut earlier = SeriesMap::default();
        earlier.insert("sma_3".to_string(), vec![Some(1.0)]);
        earlier.insert("sma_6".to_string(), vec![Some(1.0)]);
        let sink = SlotSink::new();
        reused.setup(IndicatorSeries::new(&earlier, &sink)).unwrap();
        let _ = sink.take();

        let ensemble = |crossover: SmaCrossover| {
            crate::EnsembleStrategy::new("pair")
                .add(RsiReversal::new(14), 1.0)
                .unwrap()
                .add(WithoutSetup(crossover), 1.0)
                .unwrap()
        };
        let with_reused = run(ensemble(reused)).unwrap();
        let with_fresh = run(ensemble(SmaCrossover::new(3, 6))).unwrap();

        assert!(!with_fresh.trades.is_empty());
        assert_eq!(with_reused.trades.len(), with_fresh.trades.len());
        assert_eq!(
            with_reused.final_equity.to_bits(),
            with_fresh.final_equity.to_bits()
        );
    }

    #[test]
    fn test_donchian_short_exits_on_upper_breakout_when_exit_at_middle_false() {
        let strategy = DonchianBreakout::new(3).exit_at_middle(false);

        let candles = vec![make_candle(1, 100.0), make_candle(2, 115.0)];
        let mut indicators = SeriesMap::default();
        indicators.insert(
            "donchian_channels_upper_3".to_string(),
            vec![Some(110.0), Some(112.0)],
        );
        indicators.insert(
            "donchian_channels_middle_3".to_string(),
            vec![Some(100.0), Some(101.0)],
        );
        indicators.insert(
            "donchian_channels_lower_3".to_string(),
            vec![Some(90.0), Some(91.0)],
        );

        let position = Position::new(
            PositionSide::Short,
            1,
            105.0,
            10.0,
            0.0,
            Signal::short(1, 105.0),
        );

        let ctx = StrategyContext {
            candles: &candles,
            index: 1,
            position: Some(&position),
            equity: 10_000.0,
            indicators: &indicators,
            slots: Default::default(),
            extremes: None,
            indicator_index: None,
        };

        let signal = strategy.on_candle(&ctx).unwrap();
        assert!(signal.is_exit());
    }

    #[test]
    fn test_rsi_strength_grades_on_precross_extreme() {
        let strategy = RsiReversal::new(14);

        let candles = vec![make_candle(1, 100.0), make_candle(2, 101.0)];

        let mut deep_indicators = SeriesMap::default();
        deep_indicators.insert("rsi_14".to_string(), vec![Some(15.0), Some(31.0)]);
        let deep_ctx = StrategyContext {
            candles: &candles,
            index: 1,
            position: None,
            equity: 10_000.0,
            indicators: &deep_indicators,
            slots: Default::default(),
            extremes: None,
            indicator_index: None,
        };
        let deep_signal = strategy.on_candle(&deep_ctx).unwrap();
        assert_eq!(deep_signal.strength, SignalStrength::strong());

        let mut shallow_indicators = SeriesMap::default();
        shallow_indicators.insert("rsi_14".to_string(), vec![Some(28.0), Some(31.0)]);
        let shallow_ctx = StrategyContext {
            candles: &candles,
            index: 1,
            position: None,
            equity: 10_000.0,
            indicators: &shallow_indicators,
            slots: Default::default(),
            extremes: None,
            indicator_index: None,
        };
        let shallow_signal = strategy.on_candle(&shallow_ctx).unwrap();
        assert_eq!(shallow_signal.strength, SignalStrength::weak());
    }

    fn run<S: Strategy>(strategy: S) -> Result<crate::BacktestResult> {
        let candles: Vec<Candle> = (0..80)
            .map(|i| make_candle(i, 100.0 + (i as f64 * 0.7).sin() * 5.0))
            .collect();
        crate::BacktestEngine::new(crate::BacktestConfig::zero_cost()).run("T", &candles, strategy)
    }

    fn invalid_param<S: Strategy>(strategy: S) -> Option<String> {
        match run(strategy) {
            Err(BacktestError::InvalidParameter { param, .. })
            | Err(BacktestError::Indicator(IndicatorError::InvalidParameter { param, .. })) => {
                Some(param)
            }
            _ => None,
        }
    }

    #[test]
    fn contradictory_parameters_fail_the_run() {
        assert_eq!(
            invalid_param(SmaCrossover::new(50, 10)).as_deref(),
            Some("fast")
        );
        assert_eq!(
            invalid_param(SmaCrossover::new(10, 10)).as_deref(),
            Some("fast")
        );
        assert_eq!(
            invalid_param(RsiReversal::new(14).with_thresholds(70.0, 30.0)).as_deref(),
            Some("oversold")
        );
        assert_eq!(
            invalid_param(RsiReversal::new(14).with_thresholds(-5.0, 70.0)).as_deref(),
            Some("oversold")
        );
        assert_eq!(
            invalid_param(RsiReversal::new(14).with_thresholds(30.0, 120.0)).as_deref(),
            Some("overbought")
        );
        assert_eq!(
            invalid_param(RsiReversal::new(14).with_thresholds(30.0, f64::NAN)).as_deref(),
            Some("overbought")
        );
        assert_eq!(
            invalid_param(RsiReversal::new(14).with_thresholds(f64::NAN, 70.0)).as_deref(),
            Some("oversold")
        );
        assert_eq!(
            invalid_param(BollingerMeanReversion::new(20, f64::NAN)).as_deref(),
            Some("std_dev")
        );
        assert_eq!(
            invalid_param(SupertrendFollow::new(10, f64::NAN)).as_deref(),
            Some("multiplier")
        );
        assert_eq!(
            invalid_param(BollingerMeanReversion::new(20, -2.0)).as_deref(),
            Some("std_dev")
        );
        assert_eq!(
            invalid_param(SupertrendFollow::new(10, 0.0)).as_deref(),
            Some("multiplier")
        );
    }

    #[test]
    fn macd_with_fast_above_slow_fails_the_run() {
        assert!(run(MacdSignal::new(26, 12, 9)).is_err());
    }

    #[test]
    fn default_parameters_pass_validation() {
        assert_eq!(invalid_param(SmaCrossover::default()), None);
        assert_eq!(invalid_param(RsiReversal::default()), None);
        assert_eq!(invalid_param(MacdSignal::default()), None);
        assert_eq!(invalid_param(BollingerMeanReversion::default()), None);
        assert_eq!(invalid_param(SupertrendFollow::default()), None);
        assert_eq!(invalid_param(DonchianBreakout::default()), None);
    }

    #[test]
    fn warmup_leaves_a_previous_value_on_the_first_bar() {
        let candles: Vec<Candle> = (0..60)
            .map(|i| make_candle(i, 100.0 + (i as f64 * 0.4).sin() * 5.0))
            .collect();
        fn first_previous<S: Strategy>(candles: &[Candle], strategy: S, key: &str) -> Option<f64> {
            let map = crate::engine::precompute(candles, &strategy).unwrap();
            map[key][strategy.warmup_period() - 2]
        }
        assert!(first_previous(&candles, RsiReversal::new(14), "rsi_14").is_some());
        assert!(
            first_previous(
                &candles,
                DonchianBreakout::new(20),
                "donchian_channels_upper_20"
            )
            .is_some()
        );
    }
}
