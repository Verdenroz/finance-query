//! Triple Exponential Moving Average (TEMA) indicator.

use super::{IndicatorError, Result, ema::ema_raw, ensure_period};

/// Calculate Triple Exponential Moving Average (TEMA).
///
/// TEMA = 3 * EMA - 3 * EMA(EMA) + EMA(EMA(EMA))
/// Further reduces lag compared to DEMA.
///
/// # Arguments
///
/// * `data` - Price data (typically close prices)
/// * `period` - Number of periods
///
/// # Formula
///
/// TEMA = 3 * EMA - 3 * EMA(EMA) + EMA(EMA(EMA))
///
/// # Example
///
/// ```
/// use finance_query::indicators::tema;
///
/// let prices = vec![10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0];
/// let result = tema(&prices, 3).unwrap();
/// ```
pub fn tema(data: &[f64], period: usize) -> Result<Vec<Option<f64>>> {
    ensure_period("period", period)?;
    let need = period.saturating_mul(3) - 2;
    if data.len() < need {
        return Err(IndicatorError::InsufficientData {
            need,
            got: data.len(),
        });
    }

    // ema_raw returns only valid values, so no Option/None padding or filter_map is needed
    let ema1 = ema_raw(data, period); // len = N - (period-1)
    let ema2 = ema_raw(&ema1, period); // len = N - 2*(period-1)
    let ema3 = ema_raw(&ema2, period); // len = N - 3*(period-1)

    let mut result = vec![None; data.len()];
    let off = period - 1;

    // ema3[k3] → original index k3 + 3*off
    // matching ema2 index = k3 + off, ema1 index = k3 + 2*off
    for (k3, &e3) in ema3.iter().enumerate() {
        let orig_idx = k3 + 3 * off;
        let e1 = ema1[k3 + 2 * off];
        let e2 = ema2[k3 + off];
        result[orig_idx] = Some(3.0 * e1 - 3.0 * e2 + e3);
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tema() {
        let prices = vec![10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0];
        let result = tema(&prices, 3).unwrap();

        assert_eq!(result.len(), prices.len());
        // First 3*period - 3 = 6 values should be None
        assert!(result[0].is_none());
        assert!(result[5].is_none());
        assert!(result[6].is_some());
    }

    #[test]
    fn tema_reports_the_full_warmup_as_its_need() {
        let prices = [1.0; 58];
        assert_eq!(crate::indicators::Indicator::tema(20).warmup_bars(), 58);
        for len in [5, 57] {
            assert!(matches!(
                tema(&prices[..len], 20),
                Err(IndicatorError::InsufficientData { need: 58, got }) if got == len
            ));
        }
        assert!(tema(&prices, 20).unwrap()[57].is_some());
    }

    #[test]
    fn a_usize_max_period_is_insufficient_data() {
        const BARS: [f64; 30] = [1.0; 30];
        assert!(matches!(
            tema(&BARS, usize::MAX),
            Err(IndicatorError::InsufficientData { need, got: 30 }) if need == usize::MAX - 2
        ));
    }
}
