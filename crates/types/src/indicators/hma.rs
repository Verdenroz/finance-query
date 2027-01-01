//! Hull Moving Average (HMA) indicator.

use super::{IndicatorError, Result, invalid_parameter, wma::wma_raw};

/// Calculate Hull Moving Average (HMA).
///
/// HMA = WMA(2 * WMA(n/2) - WMA(n), sqrt(n))
/// Responsive moving average with reduced lag.
///
/// # Arguments
///
/// * `data` - Price data (typically close prices)
/// * `period` - Number of periods
///
/// # Formula
///
/// HMA = WMA(2 * WMA(n/2) - WMA(n), sqrt(n))
///
/// # Example
///
/// ```
/// use finance_query::indicators::hma;
///
/// let prices = vec![10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0];
/// let result = hma(&prices, 4).unwrap();
/// ```
pub fn hma(data: &[f64], period: usize) -> Result<Vec<Option<f64>>> {
    if period < 2 {
        return Err(invalid_parameter(
            "period",
            format_args!("must be at least 2, got {period}"),
        ));
    }
    let half_period = period / 2;
    let sqrt_period = (period as f64).sqrt() as usize;
    let need = period.saturating_add(sqrt_period) - 1;
    if data.len() < need {
        return Err(IndicatorError::InsufficientData {
            need,
            got: data.len(),
        });
    }

    // wma_raw eliminates 2 × Vec<Option<f64>>(N) and the Option-check collection loop
    let half_raw = wma_raw(data, half_period); // len = N - (half_period - 1)
    let full_raw = wma_raw(data, period); // len = N - (period - 1)

    // Align: full_raw[k] → orig k + period-1; half_raw[k + shift] → same orig index
    let shift = period - half_period;
    let diff: Vec<f64> = full_raw
        .iter()
        .enumerate()
        .map(|(k, &fv)| 2.0 * half_raw[k + shift] - fv)
        .collect();

    let hma_raw = wma_raw(&diff, sqrt_period);

    // hma_raw[k] → diff[k + sqrt_period - 1] → orig k + period - 1 + sqrt_period - 1
    let mut result = vec![None; data.len()];
    let base = period + sqrt_period - 2;
    for (k, &v) in hma_raw.iter().enumerate() {
        let orig = k + base;
        if orig < data.len() {
            result[orig] = Some(v);
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hma() {
        let prices = vec![10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0];
        let result = hma(&prices, 4).unwrap();

        assert_eq!(result.len(), prices.len());
        // period=4, half=2, sqrt=2
        // wma_half valid from index 1
        // wma_full valid from index 3
        // diff valid from index 3
        // hma (wma of diff, period 2) valid from index 3 + (2-1) = 4

        assert!(result[0].is_none());
        assert!(result[3].is_none());
        assert!(result[4].is_some());
    }

    #[test]
    fn test_hma_rejects_periods_below_two() {
        let prices = vec![10.0, 11.0, 12.0, 13.0];
        for period in [0, 1] {
            assert!(matches!(
                hma(&prices, period),
                Err(IndicatorError::InvalidParameter { param, .. }) if param == "period"
            ));
        }
        assert!(hma(&prices, 2).is_ok());
    }

    #[test]
    fn hma_needs_period_plus_sqrt_period_minus_one_bars() {
        let prices: Vec<f64> = (0..11).map(|i| 100.0 + i as f64).collect();
        for len in [5, 10] {
            assert!(matches!(
                hma(&prices[..len], 9),
                Err(IndicatorError::InsufficientData { need: 11, got }) if got == len
            ));
        }
        assert!(hma(&prices, 9).unwrap()[10].is_some());
    }

    #[test]
    fn a_usize_max_period_is_insufficient_data() {
        const BARS: [f64; 30] = [1.0; 30];
        assert!(matches!(
            hma(&BARS, usize::MAX),
            Err(IndicatorError::InsufficientData { need, got: 30 }) if need == usize::MAX - 1
        ));
    }
}
