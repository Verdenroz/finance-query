//! Parabolic SAR indicator.

use super::{IndicatorError, Result, ensure_positive, invalid_parameter};

/// Calculate Parabolic SAR.
///
/// Stop and Reverse indicator for trend-following, following Wilder's rules.
/// The trend starts long when the second close is above the first, where
/// TA-Lib compares the first two bars' directional movement. In a long trend
/// the SAR never rises above the lows of the two prior bars, and the trend
/// reverses when a bar's low reaches the SAR; a short trend mirrors this with
/// highs. On a reversal the SAR jumps to the extreme point of the trend that
/// ended, kept outside the current and prior bar. The first value is at
/// index 2, one bar later than TA-Lib's.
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
        sar += af * (ep - sar);

        if is_long {
            let floor = if lows[i - 1] < lows[i - 2] {
                lows[i - 1]
            } else {
                lows[i - 2]
            };
            if sar > floor {
                sar = floor;
            }
            if lows[i] <= sar {
                is_long = false;
                sar = ep.max(highs[i - 1]).max(highs[i]);
                ep = lows[i];
                af = step;
            } else if highs[i] > ep {
                ep = highs[i];
                af = (af + step).min(max);
            }
        } else {
            let ceiling = if highs[i - 1] > highs[i - 2] {
                highs[i - 1]
            } else {
                highs[i - 2]
            };
            if sar < ceiling {
                sar = ceiling;
            }
            if highs[i] >= sar {
                is_long = true;
                sar = ep.min(lows[i - 1]).min(lows[i]);
                ep = highs[i];
                af = step;
            } else if lows[i] < ep {
                ep = lows[i];
                af = (af + step).min(max);
            }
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

    const HIGHS: [f64; 5] = [10.0, 11.0, 12.0, 11.5, 9.0];
    const LOWS: [f64; 5] = [8.0, 9.0, 10.0, 9.6, 7.0];
    const CLOSES: [f64; 5] = [9.0, 10.0, 11.5, 10.5, 8.5];

    fn assert_close(got: &[Option<f64>], want: &[Option<f64>]) {
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(want) {
            match (g, w) {
                (Some(g), Some(w)) => assert!((g - w).abs() < 1e-12, "{got:?} != {want:?}"),
                _ => assert_eq!(g, w),
            }
        }
    }

    #[test]
    fn wilder_sar_clamps_to_prior_two_lows_and_reverses_on_the_low() {
        let result = parabolic_sar(&HIGHS, &LOWS, &CLOSES, 0.02, 0.2).unwrap();

        // Bar 2: 8 + 0.02 * (11 - 8) = 8.06, clamped to the bar-0 low of 8.
        // Bar 3: 8 + 0.04 * (12 - 8) = 8.16.
        // Bar 4: 8.3136; the low of 7 crosses it while the close of 8.5 does
        // not, so the SAR reverses to the long trend's extreme point, 12.
        assert_close(&result, &[None, None, Some(8.0), Some(8.16), Some(12.0)]);
    }

    #[test]
    fn short_trend_mirrors_long_trend() {
        let neg = |v: &[f64]| v.iter().map(|x| -x).collect::<Vec<f64>>();
        let result = parabolic_sar(&neg(&LOWS), &neg(&HIGHS), &neg(&CLOSES), 0.02, 0.2).unwrap();

        assert_close(&result, &[None, None, Some(-8.0), Some(-8.16), Some(-12.0)]);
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
