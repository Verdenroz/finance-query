//! Parabolic SAR indicator.

use super::{IndicatorError, Result, ensure_positive, invalid_parameter};

/// Calculate Parabolic SAR.
///
/// Stop and Reverse indicator for trend-following.
///
/// # Arguments
///
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `closes` - Close prices
/// * `step` - Acceleration factor (e.g., 0.02, finite and greater than 0)
/// * `max` - Maximum acceleration (e.g., 0.2, at least `step`)
///
/// # Example
///
/// ```
/// use finance_query::indicators::parabolic_sar;
///
/// let highs = vec![10.0, 11.0, 12.0, 13.0];
/// let lows = vec![8.0, 9.0, 10.0, 11.0];
/// let closes = vec![9.0, 10.0, 11.0, 12.0];
/// let result = parabolic_sar(&highs, &lows, &closes, 0.02, 0.2).unwrap();
/// ```
pub fn parabolic_sar(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    step: f64,
    max: f64,
) -> Result<Vec<Option<f64>>> {
    ensure_positive("step", step)?;
    ensure_positive("max", max)?;
    if max < step {
        return Err(invalid_parameter(
            "max",
            format_args!("must be at least step ({step}), got {max}"),
        ));
    }
    let len = highs.len();
    if lows.len() != len || closes.len() != len {
        return Err(IndicatorError::LengthMismatch);
    }
    if len < 3 {
        return Err(IndicatorError::InsufficientData { need: 3, got: len });
    }

    let mut result = vec![None; len];

    let mut is_long = closes[1] > closes[0];
    let mut sar = if is_long { lows[0] } else { highs[0] };
    let mut ep = if is_long { highs[1] } else { lows[1] };
    let mut af = step;

    for i in 2..len {
        sar = sar + af * (ep - sar);

        let reversed = if is_long {
            closes[i] < sar
        } else {
            closes[i] > sar
        };

        if reversed {
            is_long = !is_long;
            sar = ep;
            ep = if is_long { highs[i] } else { lows[i] };
            af = step;
        } else if is_long && highs[i] > ep {
            ep = highs[i];
            af = (af + step).min(max);
        } else if !is_long && lows[i] < ep {
            ep = lows[i];
            af = (af + step).min(max);
        }

        result[i] = Some(sar);
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parabolic_sar() {
        let highs = vec![10.0, 11.0, 12.0, 13.0];
        let lows = vec![8.0, 9.0, 10.0, 11.0];
        let closes = vec![9.0, 10.0, 11.0, 12.0];
        let result = parabolic_sar(&highs, &lows, &closes, 0.02, 0.2).unwrap();

        assert_eq!(result.len(), 4);
        assert!(result[0].is_none());
        assert!(result[1].is_none());
        assert!(result[2].is_some());
        assert!(result[3].is_some());
    }

    #[test]
    fn two_bars_is_insufficient_data() {
        assert!(matches!(
            parabolic_sar(&[10.0, 11.0], &[8.0, 9.0], &[9.0, 10.0], 0.02, 0.2),
            Err(IndicatorError::InsufficientData { need: 3, got: 2 })
        ));
    }

    #[test]
    fn rejects_non_positive_step() {
        let (highs, lows, closes) = (vec![10.0; 4], vec![8.0; 4], vec![9.0; 4]);
        for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                parabolic_sar(&highs, &lows, &closes, value, 0.2),
                Err(IndicatorError::InvalidParameter { param, .. }) if param == "step"
            ));
        }
    }

    #[test]
    fn rejects_max_below_step() {
        let (highs, lows, closes) = (vec![10.0; 4], vec![8.0; 4], vec![9.0; 4]);
        assert!(matches!(
            parabolic_sar(&highs, &lows, &closes, 0.2, 0.02),
            Err(IndicatorError::InvalidParameter { param, .. }) if param == "max"
        ));
    }
}
