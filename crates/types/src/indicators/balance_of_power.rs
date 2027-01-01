//! Balance of Power (BOP) indicator.

use super::{IndicatorError, Result, sma::sma};

/// Calculate Balance of Power (BOP).
///
/// (Close - Open) / (High - Low)
///
/// # Arguments
///
/// * `opens` - Open prices
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `closes` - Close prices
/// * `period` - SMA smoothing period; `None` returns the raw per-bar value
///
/// # Example
///
/// ```
/// use finance_query::indicators::balance_of_power;
///
/// let opens = vec![9.0; 10];
/// let highs = vec![10.0; 10];
/// let lows = vec![8.0; 10];
/// let closes = vec![9.5; 10];
/// let result = balance_of_power(&opens, &highs, &lows, &closes, Some(3)).unwrap();
/// ```
#[inline]
pub fn balance_of_power(
    opens: &[f64],
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    period: Option<usize>,
) -> Result<Vec<Option<f64>>> {
    let len = opens.len();
    if highs.len() != len || lows.len() != len || closes.len() != len {
        return Err(IndicatorError::LengthMismatch);
    }
    if len == 0 {
        return Err(IndicatorError::InsufficientData {
            need: period.unwrap_or(1),
            got: 0,
        });
    }

    let mut bop_raw = Vec::with_capacity(len);

    for i in 0..len {
        let high_low = highs[i] - lows[i];
        if high_low != 0.0 {
            bop_raw.push((closes[i] - opens[i]) / high_low);
        } else {
            bop_raw.push(0.0);
        }
    }

    if let Some(p) = period {
        let smoothed = sma(&bop_raw, p)?;
        Ok(smoothed)
    } else {
        Ok(bop_raw.into_iter().map(Some).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_balance_of_power() {
        let opens = vec![9.0; 10];
        let highs = vec![10.0; 10];
        let lows = vec![8.0; 10];
        let closes = vec![9.5; 10];
        let result = balance_of_power(&opens, &highs, &lows, &closes, Some(3)).unwrap();

        assert_eq!(result.len(), 10);
        assert!(result[1].is_none());
        assert!(result[2].is_some());
    }

    #[test]
    fn balance_of_power_needs_one_bar() {
        assert!(matches!(
            balance_of_power(&[], &[], &[], &[], None),
            Err(IndicatorError::InsufficientData { need: 1, got: 0 })
        ));
        let result = balance_of_power(&[9.0], &[10.0], &[8.0], &[9.5], None).unwrap();
        assert_eq!(result, vec![Some(0.25)]);
    }

    #[test]
    fn smoothed_balance_of_power_needs_period_bars() {
        let prices = [9.0, 9.0];
        assert!(matches!(
            balance_of_power(&prices, &prices, &prices, &prices, Some(3)),
            Err(IndicatorError::InsufficientData { need: 3, got: 2 })
        ));
    }
}
