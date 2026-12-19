//! Commodity Channel Index (CCI) indicator.

use super::{IndicatorError, Result, ensure_period};

/// A window whose mean deviation is at most this fraction of its mean is flat
/// and reads 0, matching TA-Lib.
const FLAT_TOLERANCE: f64 = 1e-14;

/// Calculate Commodity Channel Index (CCI).
///
/// CCI measures the variation of a security's price from its statistical mean.
/// Formula: CCI = (Typical Price - SMA of Typical Price) / (0.015 * Mean Deviation)
///
/// Typical Price = (High + Low + Close) / 3
///
/// A flat window, one whose mean deviation is at most 1e-14 times its mean,
/// reads 0.
///
/// # Arguments
///
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `closes` - Close prices
/// * `period` - Number of periods
///
/// # Example
///
/// ```
/// use finance_query::indicators::cci;
///
/// let highs = vec![10.0, 11.0, 12.0, 13.0];
/// let lows = vec![8.0, 9.0, 10.0, 11.0];
/// let closes = vec![9.0, 10.0, 11.0, 12.0];
/// let result = cci(&highs, &lows, &closes, 3).unwrap();
/// ```
pub fn cci(highs: &[f64], lows: &[f64], closes: &[f64], period: usize) -> Result<Vec<Option<f64>>> {
    ensure_period("period", period)?;
    let len = highs.len();
    if lows.len() != len || closes.len() != len {
        return Err(IndicatorError::LengthMismatch);
    }
    if len < period {
        return Err(IndicatorError::InsufficientData {
            need: period,
            got: len,
        });
    }

    let mut typical_prices = Vec::with_capacity(len);
    for i in 0..len {
        typical_prices.push((highs[i] + lows[i] + closes[i]) / 3.0);
    }

    let mut result = vec![None; len];

    // Each window is summed afresh: the deviation pass is O(period) anyway, and a
    // running sum would carry rounding residue from earlier price levels into a
    // flat window, turning a zero mean deviation into a tiny one.
    let period_f = period as f64;
    for (i, window) in typical_prices.windows(period).enumerate() {
        let end = i + period - 1;
        let sma = window.iter().sum::<f64>() / period_f;
        let mean_deviation = window.iter().map(|&tp| (tp - sma).abs()).sum::<f64>() / period_f;

        result[end] = Some(if mean_deviation <= FLAT_TOLERANCE * sma.abs() {
            0.0
        } else {
            (typical_prices[end] - sma) / (0.015 * mean_deviation)
        });
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cci() {
        let highs = vec![10.0, 11.0, 12.0, 13.0];
        let lows = vec![8.0, 9.0, 10.0, 11.0];
        let closes = vec![9.0, 10.0, 11.0, 12.0];
        let result = cci(&highs, &lows, &closes, 3).unwrap();

        assert_eq!(result.len(), 4);
        assert!(result[0].is_none());
        assert!(result[1].is_none());
        assert!(result[2].is_some());
        assert!(result[3].is_some());
    }

    #[test]
    fn flat_window_reads_zero() {
        let p = [0.1, 0.1, 0.7, 0.7];
        assert_eq!(cci(&p, &p, &p, 2).unwrap()[3], Some(0.0));

        let p = [100.0, 100.3, 60.0, 60.0];
        assert_eq!(cci(&p, &p, &p, 2).unwrap()[3], Some(0.0));

        let p = [10.1, 10.2, 10.3, 9.7, 9.7, 9.7];
        assert_eq!(cci(&p, &p, &p, 3).unwrap()[5], Some(0.0));
    }
}
