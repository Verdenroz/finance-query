//! Chande Momentum Oscillator (CMO) indicator.

use super::{IndicatorError, Result, ensure_period};

/// Calculate Chande Momentum Oscillator (CMO).
///
/// Similar to RSI but uses sum of gains - sum of losses.
/// Returns value between -100 and 100, and 0 for a window with no change.
///
/// # Arguments
///
/// * `data` - Price data (typically close prices)
/// * `period` - Number of periods
///
/// # Example
///
/// ```
/// use finance_query::indicators::cmo;
///
/// let prices = vec![10.0, 11.0, 12.0, 11.0, 10.0];
/// let result = cmo(&prices, 3).unwrap();
/// ```
pub fn cmo(data: &[f64], period: usize) -> Result<Vec<Option<f64>>> {
    ensure_period("period", period)?;
    let need = period.saturating_add(1);
    if data.len() < need {
        return Err(IndicatorError::InsufficientData {
            need,
            got: data.len(),
        });
    }

    let mut result = vec![None; data.len()];

    let changes: Vec<f64> = data.windows(2).map(|w| w[1] - w[0]).collect();

    let mut gains_sum = 0.0;
    let mut losses_sum = 0.0;
    let mut up_bars = 0usize;
    let mut down_bars = 0usize;

    for &change in &changes[..period] {
        if change > 0.0 {
            gains_sum += change;
            up_bars += 1;
        } else if falls(change) {
            losses_sum += -change;
            down_bars += 1;
        }
    }
    result[period] = Some(chande_momentum(gains_sum, losses_sum));

    for ((out, &old_change), &new_change) in result[period + 1..]
        .iter_mut()
        .zip(&changes)
        .zip(&changes[period..])
    {
        // A sum emptied by subtraction keeps rounding residue that would turn a
        // flat window into a full reading, so it resets to 0 with its last bar.
        if old_change > 0.0 {
            up_bars -= 1;
            gains_sum = if up_bars == 0 {
                0.0
            } else {
                gains_sum - old_change
            };
        } else if falls(old_change) {
            down_bars -= 1;
            losses_sum = if down_bars == 0 {
                0.0
            } else {
                losses_sum - -old_change
            };
        }

        if new_change > 0.0 {
            gains_sum += new_change;
            up_bars += 1;
        } else if falls(new_change) {
            losses_sum += -new_change;
            down_bars += 1;
        }

        *out = Some(chande_momentum(gains_sum, losses_sum));
    }

    Ok(result)
}

/// A change that counts on the loss side: a fall, or NaN, which then carries
/// into the reading as it did before the sums were counted.
fn falls(change: f64) -> bool {
    change < 0.0 || change.is_nan()
}

fn chande_momentum(gains_sum: f64, losses_sum: f64) -> f64 {
    let total = gains_sum + losses_sum;
    if total != 0.0 {
        ((gains_sum - losses_sum) / total) * 100.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_window_after_moves_reads_zero() {
        let prices = [19.433, 12.015, 19.79, 10.981, 10.981, 10.981, 10.981];
        assert_eq!(cmo(&prices, 3).unwrap()[6], Some(0.0));
    }

    #[test]
    fn test_cmo() {
        let prices = vec![10.0, 11.0, 12.0, 11.0, 10.0];
        let result = cmo(&prices, 3).unwrap();

        assert_eq!(result.len(), 5);
        assert!(result[0].is_none());
        assert!(result[1].is_none());
        assert!(result[2].is_none());

        // i=3: changes: 1, 1, -1. gains=2, losses=1. total=3. cmo=(1/3)*100 = 33.33
        assert!(result[3].is_some());
        let val = result[3].unwrap();
        assert!((val - 33.333).abs() < 0.01);
    }

    #[test]
    fn a_usize_max_period_is_insufficient_data() {
        const BARS: [f64; 30] = [1.0; 30];
        assert!(matches!(
            cmo(&BARS, usize::MAX),
            Err(IndicatorError::InsufficientData {
                need: usize::MAX,
                got: 30
            })
        ));
    }
}
