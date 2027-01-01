//! Coppock Curve indicator.

use super::{IndicatorError, Result, ensure_period, wma::wma_raw};

/// Calculate Coppock Curve.
///
/// Combines two Rate-of-Change values with WMA smoothing:
/// `Coppock = WMA(ROC(long_roc) + ROC(short_roc), wma_period)`
///
/// A ROC whose base price is 0 is undefined, as in [`roc`](super::roc), and
/// every WMA window that includes it is `None`.
///
/// # Arguments
///
/// * `data` - Price data (typically close prices)
/// * `long_roc` - Long ROC period (default: 14)
/// * `short_roc` - Short ROC period (default: 11)
/// * `wma_period` - WMA smoothing period (default: 10)
///
/// # Example
///
/// ```
/// use finance_query::indicators::coppock_curve;
///
/// let prices = vec![10.0; 30];
/// let result = coppock_curve(&prices, 14, 11, 10).unwrap();
/// ```
pub fn coppock_curve(
    data: &[f64],
    long_roc: usize,
    short_roc: usize,
    wma_period: usize,
) -> Result<Vec<Option<f64>>> {
    ensure_period("long_roc", long_roc)?;
    ensure_period("short_roc", short_roc)?;
    ensure_period("wma_period", wma_period)?;
    let roc_period = long_roc.max(short_roc);
    let min_len = roc_period.saturating_add(wma_period);
    if data.len() < min_len {
        return Err(IndicatorError::InsufficientData {
            need: min_len,
            got: data.len(),
        });
    }

    // An undefined sum enters the WMA as 0.0, which adds and leaves exactly, and every
    // window holding it is blanked below.
    let mut undefined = Vec::new();
    let valid_roc_sums: Vec<f64> = (roc_period..data.len())
        .map(|i| {
            let (past_long, past_short) = (data[i - long_roc], data[i - short_roc]);
            if past_long == 0.0 || past_short == 0.0 {
                undefined.push(i - roc_period);
                return 0.0;
            }
            (data[i] - past_long) / past_long * 100.0 + (data[i] - past_short) / past_short * 100.0
        })
        .collect();

    let wma_vals = wma_raw(&valid_roc_sums, wma_period);

    let mut result = vec![None; data.len()];
    // wma_vals[j] → valid_roc_sums[j + wma_period - 1] → original index j + roc_period + wma_period - 1
    let base = roc_period + wma_period - 1;
    for (out, &v) in result[base..].iter_mut().zip(&wma_vals) {
        *out = Some(v);
    }
    for u in undefined {
        result[base + u.saturating_sub(wma_period - 1)..(base + u + 1).min(data.len())].fill(None);
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_coppock_curve_defaults() {
        let prices = vec![10.0; 30];
        let result = coppock_curve(&prices, 14, 11, 10).unwrap();

        assert_eq!(result.len(), 30);
        // Valid from index max(14,11) + 10 - 1 = 23
        assert!(result[22].is_none());
        assert!(result[23].is_some());
    }

    #[test]
    fn test_coppock_curve_custom_periods() {
        let prices = vec![10.0; 20];
        let result = coppock_curve(&prices, 5, 3, 4).unwrap();
        assert_eq!(result.len(), 20);
        // Valid from index max(5,3) + 4 - 1 = 8
        assert!(result[7].is_none());
        assert!(result[8].is_some());
    }

    #[test]
    fn zero_base_price_leaves_its_windows_undefined() {
        let prices = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];

        let result = coppock_curve(&prices, 3, 2, 2).unwrap();

        // ROC sums: bar 4 = 300 + 100, bar 5 = 150 + 66.67; WMA(2) = (400 + 2 * 216.67) / 3.
        assert_eq!(result[4], None);
        assert!((result[5].unwrap() - 2500.0 / 9.0).abs() < 1e-9);
    }

    #[test]
    fn one_bar_short_of_the_first_value_is_insufficient_data() {
        let prices = vec![10.0; 23];
        assert!(matches!(
            coppock_curve(&prices, 14, 11, 10),
            Err(IndicatorError::InsufficientData { need: 24, got: 23 })
        ));
    }

    #[test]
    fn test_coppock_curve_custom_produces_different_output() {
        let prices: Vec<f64> = (1..=40).map(|i| i as f64).collect();
        let default = coppock_curve(&prices, 14, 11, 10).unwrap();
        let custom = coppock_curve(&prices, 7, 5, 5).unwrap();
        let idx = 23;
        assert!(default[idx].is_some());
        assert!(custom[idx].is_some());
        assert_ne!(default[idx], custom[idx]);
    }

    #[test]
    fn usize_max_periods_do_not_overflow() {
        const BARS: [f64; 30] = [1.0; 30];
        assert!(matches!(
            coppock_curve(&BARS, usize::MAX, 3, 3),
            Err(IndicatorError::InsufficientData {
                need: usize::MAX,
                got: 30
            })
        ));
        assert!(matches!(
            coppock_curve(&BARS, 3, 3, usize::MAX),
            Err(IndicatorError::InsufficientData {
                need: usize::MAX,
                got: 30
            })
        ));
    }
}
