//! Simple Moving Average (SMA) indicator.

use super::{IndicatorError, Result, ensure_period};

/// Internal O(N) SMA: returns only valid values as plain `f64` (no None padding).
///
/// Length = `data.len() - (period - 1)`. Index `k` in the result corresponds to
/// the window ending at `data[k + period - 1]`. A window holding a non-finite
/// value is NaN.
pub(crate) fn sma_raw(data: &[f64], period: usize) -> Vec<f64> {
    if period == 0 || data.len() < period {
        return Vec::new();
    }
    let mut result = Vec::with_capacity(data.len() - period + 1);
    if !rolling_mean(data, period, |mean| result.push(mean)) {
        result.clear();
        rolling_mean_of_finite_windows(data, period, |mean| {
            result.push(mean.unwrap_or(f64::NAN));
        });
    }
    result
}

/// Emits the mean of each `period` window of `data` (`data.len() >= period`)
/// and returns whether every input was finite.
#[inline]
fn rolling_mean(data: &[f64], period: usize, mut emit: impl FnMut(f64)) -> bool {
    let period_f = period as f64;
    let mut window_sum: f64 = data[..period].iter().sum();
    emit(window_sum / period_f);
    for i in period..data.len() {
        window_sum += data[i] - data[i - period];
        emit(window_sum / period_f);
    }
    // A NaN or infinity that enters the running sum never leaves it.
    window_sum.is_finite()
}

/// [`rolling_mean`] with `None` for each window holding a non-finite value.
#[cold]
fn rolling_mean_of_finite_windows(data: &[f64], period: usize, mut emit: impl FnMut(Option<f64>)) {
    let period_f = period as f64;
    let mut window_sum: f64 = data[..period].iter().sum();
    emit(window_sum.is_finite().then_some(window_sum / period_f));
    for i in period..data.len() {
        window_sum += data[i] - data[i - period];
        if !window_sum.is_finite() {
            window_sum = data[i + 1 - period..=i].iter().sum();
        }
        emit(window_sum.is_finite().then_some(window_sum / period_f));
    }
}

/// Calculate Simple Moving Average (SMA).
///
/// Returns a vector where each element is the average of the previous `period` values.
/// The first `period - 1` elements will be `None` since there's insufficient data.
/// A window that holds a NaN or infinite value is `None`.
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
    if !rolling_mean(data, period, |mean| result.push(Some(mean))) {
        result.truncate(period - 1);
        rolling_mean_of_finite_windows(data, period, |mean| result.push(mean));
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
    fn non_finite_input_blanks_only_the_windows_holding_it() {
        let data = [1.0, 2.0, f64::NAN, 4.0, 5.0, f64::INFINITY, 7.0, 8.0, 9.0];

        assert_eq!(
            sma(&data, 2).unwrap(),
            vec![
                None,
                Some(1.5),
                None,
                None,
                Some(4.5),
                None,
                None,
                Some(7.5),
                Some(8.5)
            ]
        );
        let raw = sma_raw(&data, 2);
        assert!(raw[1].is_nan() && raw[4].is_nan());
        assert_eq!(raw[6..], [7.5, 8.5]);
    }

    #[test]
    fn test_sma_zero_period_errors() {
        assert!(sma(&[1.0, 2.0], 0).is_err());
    }
}
