//! Simple Moving Average (SMA) indicator.

use super::{IndicatorError, Result, ensure_period};

/// Internal O(N) SMA: returns only valid values as plain `f64` (no None padding).
///
/// Length = `data.len() - (period - 1)`. Index `k` in the result corresponds to
/// the window ending at `data[k + period - 1]`.
pub(crate) fn sma_raw(data: &[f64], period: usize) -> Vec<f64> {
    if period == 0 || data.len() < period {
        return Vec::new();
    }
    let period_f = period as f64;
    let mut window_sum: f64 = data[..period].iter().sum();
    let mut result = Vec::with_capacity(data.len() - period + 1);
    result.push(window_sum / period_f);
    for i in period..data.len() {
        window_sum += data[i] - data[i - period];
        result.push(window_sum / period_f);
    }
    result
}

/// Calculate Simple Moving Average (SMA).
///
/// Returns a vector where each element is the average of the previous `period` values.
/// The first `period - 1` elements will be `None` since there's insufficient data.
///
/// # Arguments
///
/// * `data` - Price data (typically close prices)
/// * `period` - Number of periods for the moving average (must be greater than 0)
///
/// # Formula
///
/// SMA = (P1 + P2 + ... + Pn) / n
///
/// Where:
/// - P = Price at each period
/// - n = Number of periods
///
/// # Example
///
/// ```
/// use finance_query::indicators::sma;
///
/// let prices = vec![10.0, 11.0, 12.0, 13.0, 14.0];
/// let result = sma(&prices, 3).unwrap();
///
/// // First 2 values are None (insufficient data)
/// assert!(result[0].is_none());
/// assert!(result[1].is_none());
/// // Third value: (10 + 11 + 12) / 3 = 11.0
/// assert_eq!(result[2], Some(11.0));
/// ```
#[inline]
pub fn sma(data: &[f64], period: usize) -> Result<Vec<Option<f64>>> {
    ensure_period("period", period)?;

    if data.len() < period {
        return Err(IndicatorError::InsufficientData {
            need: period,
            got: data.len(),
        });
    }

    let mut result = Vec::with_capacity(data.len());
    result.extend(std::iter::repeat_n(None, period - 1));

    // Compute the initial window sum once, then use a sliding window (O(N) total)
    let mut window_sum: f64 = data[..period].iter().sum();
    result.push(Some(window_sum / period as f64));

    for i in period..data.len() {
        window_sum += data[i] - data[i - period];
        result.push(Some(window_sum / period as f64));
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sma_basic() {
        let data = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let result = sma(&data, 3).unwrap();

        assert_eq!(result.len(), 5);
        assert_eq!(result[0], None);
        assert_eq!(result[1], None);
        assert_eq!(result[2], Some(2.0)); // (1+2+3)/3 = 2
        assert_eq!(result[3], Some(3.0)); // (2+3+4)/3 = 3
        assert_eq!(result[4], Some(4.0)); // (3+4+5)/3 = 4
    }

    #[test]
    fn test_sma_period_1() {
        let data = vec![10.0, 20.0, 30.0];
        let result = sma(&data, 1).unwrap();

        assert_eq!(result[0], Some(10.0));
        assert_eq!(result[1], Some(20.0));
        assert_eq!(result[2], Some(30.0));
    }

    #[test]
    fn series_shorter_than_period_is_insufficient_data() {
        assert!(matches!(
            sma(&[], 5),
            Err(IndicatorError::InsufficientData { need: 5, got: 0 })
        ));
        assert!(matches!(
            sma(&[1.0, 2.0], 3),
            Err(IndicatorError::InsufficientData { need: 3, got: 2 })
        ));
    }

    #[test]
    fn test_sma_zero_period_errors() {
        assert!(sma(&[1.0, 2.0], 0).is_err());
    }
}
