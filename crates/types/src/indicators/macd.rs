//! Moving Average Convergence Divergence (MACD) indicator.

use super::{IndicatorError, Result, ema::ema_raw, ensure_period, invalid_parameter};
use serde::{Deserialize, Serialize};

/// MACD calculation result containing the MACD line, signal line, and histogram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct MacdResult {
    /// MACD line (fast EMA - slow EMA)
    pub line: Vec<Option<f64>>,

    /// Signal line (EMA of MACD line)
    pub signal: Vec<Option<f64>>,

    /// Histogram (MACD line - signal line)
    pub histogram: Vec<Option<f64>>,
}

/// Calculate Moving Average Convergence Divergence (MACD).
///
/// MACD shows the relationship between two moving averages and helps identify trend changes.
/// Standard parameters are (12, 26, 9).
///
/// Needs `slow + signal - 1` bars. The line starts at index `slow - 1`, and the
/// signal and histogram at index `slow + signal - 2`.
///
/// # Arguments
///
/// * `data` - Price data (typically close prices)
/// * `fast` - Fast EMA period (typically 12)
/// * `slow` - Slow EMA period (typically 26)
/// * `signal` - Signal line EMA period (typically 9)
///
/// # Formula
///
/// - MACD Line = 12-period EMA - 26-period EMA
/// - Signal Line = 9-period EMA of MACD Line
/// - Histogram = MACD Line - Signal Line
///
/// # Example
///
/// ```
/// use finance_query::indicators::macd;
///
/// let prices: Vec<f64> = (1..=50).map(|x| x as f64).collect();
/// let result = macd(&prices, 12, 26, 9).unwrap();
///
/// assert_eq!(result.line.len(), prices.len());
/// assert_eq!(result.signal.len(), prices.len());
/// assert_eq!(result.histogram.len(), prices.len());
/// ```
pub fn macd(data: &[f64], fast: usize, slow: usize, signal: usize) -> Result<MacdResult> {
    ensure_period("fast", fast)?;
    ensure_period("slow", slow)?;
    ensure_period("signal", signal)?;

    if fast >= slow {
        return Err(invalid_parameter(
            "fast",
            format_args!("must be less than slow ({slow}), got {fast}"),
        ));
    }

    let min_data_points = slow.saturating_add(signal) - 1;
    if data.len() < min_data_points {
        return Err(IndicatorError::InsufficientData {
            need: min_data_points,
            got: data.len(),
        });
    }

    // Compute EMAs using raw variant (no Option/None padding)
    let fast_raw = ema_raw(data, fast); // len = N - (fast-1)
    let slow_raw = ema_raw(data, slow); // len = N - (slow-1)

    // MACD line: fast - slow, valid from original index slow - 1
    // fast_raw[k + (slow - fast)] aligns with slow_raw[k]
    let shift = slow - fast;
    let macd_values: Vec<f64> = slow_raw
        .iter()
        .enumerate()
        .map(|(k, &s)| fast_raw[k + shift] - s)
        .collect();

    // Signal line: EMA of MACD values
    let signal_raw = ema_raw(&macd_values, signal);

    // Build full-length output vectors
    let macd_start = slow - 1;
    let signal_start = macd_start + signal - 1;
    let n = data.len();

    let mut macd_line = vec![None; n];
    let mut signal_line = vec![None; n];
    let mut histogram = vec![None; n];

    for (k, &mv) in macd_values.iter().enumerate() {
        let i = k + macd_start;
        macd_line[i] = Some(mv);
    }
    for (k, &sv) in signal_raw.iter().enumerate() {
        let i = k + signal_start;
        signal_line[i] = Some(sv);
        if let Some(mv) = macd_line[i] {
            histogram[i] = Some(mv - sv);
        }
    }

    Ok(MacdResult {
        line: macd_line,
        signal: signal_line,
        histogram,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_macd_basic() {
        let data: Vec<f64> = (1..=50).map(|x| x as f64).collect();
        let result = macd(&data, 12, 26, 9).unwrap();

        assert_eq!(result.line.len(), 50);
        assert_eq!(result.signal.len(), 50);
        assert_eq!(result.histogram.len(), 50);

        // Early values should be None
        assert!(result.line[0].is_none());
        assert!(result.signal[0].is_none());
        assert!(result.histogram[0].is_none());

        // Later values should have data
        assert!(result.line[40].is_some());
    }

    #[test]
    fn test_macd_invalid_periods() {
        let data: Vec<f64> = (1..=50).map(|x| x as f64).collect();

        // Fast period >= slow period
        let result = macd(&data, 26, 12, 9);
        assert!(result.is_err());

        // Zero period
        let result = macd(&data, 0, 26, 9);
        assert!(result.is_err());
    }

    #[test]
    fn test_macd_insufficient_data() {
        let data = vec![1.0, 2.0, 3.0];
        let result = macd(&data, 12, 26, 9);

        assert!(result.is_err());
    }

    #[test]
    fn warmup_bars_are_enough_for_a_signal_value() {
        let data: Vec<f64> = (1..=34).map(f64::from).collect();

        let result = macd(&data, 12, 26, 9).unwrap();

        assert!(result.signal[33].is_some());
        assert!(macd(&data[..33], 12, 26, 9).is_err());
    }

    #[test]
    fn invalid_periods_name_the_parameter() {
        let prices: Vec<f64> = (1..=40).map(f64::from).collect();
        for (fast, slow, signal, name) in [
            (0, 26, 9, "fast"),
            (12, 0, 9, "slow"),
            (12, 26, 0, "signal"),
            (26, 12, 9, "fast"),
        ] {
            assert!(matches!(
                macd(&prices, fast, slow, signal),
                Err(IndicatorError::InvalidParameter { param, .. }) if param == name
            ));
        }
    }

    #[test]
    fn a_usize_max_period_is_insufficient_data() {
        const BARS: [f64; 30] = [1.0; 30];
        assert!(matches!(
            macd(&BARS, 3, usize::MAX, 9),
            Err(IndicatorError::InsufficientData { need, got: 30 }) if need == usize::MAX - 1
        ));
    }
}
