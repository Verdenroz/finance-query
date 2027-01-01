//! Aroon indicator.

use std::collections::VecDeque;

use super::{IndicatorError, Result, ensure_period};
use serde::{Deserialize, Serialize};

/// Result of Aroon calculation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AroonResult {
    /// Aroon Up line
    pub up: Vec<Option<f64>>,
    /// Aroon Down line
    pub down: Vec<Option<f64>>,
}

/// Calculate Aroon Indicator.
///
/// Aroon Up = ((period - periods since highest high) / period) * 100
/// Aroon Down = ((period - periods since lowest low) / period) * 100
///
/// The window is the current bar and the `period` bars before it, as Chande
/// defined it, so each line ranges from 0 to 100 and the first value is at
/// index `period`. On a tie the most recent extreme counts.
///
/// # Arguments
///
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `period` - Number of periods
///
/// # Example
///
/// ```
/// use finance_query::indicators::aroon;
///
/// let highs = vec![10.0, 11.0, 12.0, 11.0, 10.0];
/// let lows = vec![8.0, 9.0, 10.0, 9.0, 8.0];
/// let result = aroon(&highs, &lows, 3).unwrap();
/// ```
pub fn aroon(highs: &[f64], lows: &[f64], period: usize) -> Result<AroonResult> {
    ensure_period("period", period)?;
    let len = highs.len();
    if lows.len() != len {
        return Err(IndicatorError::LengthMismatch);
    }
    if len <= period {
        return Err(IndicatorError::InsufficientData {
            need: period.saturating_add(1),
            got: len,
        });
    }

    let mut aroon_up = vec![None; len];
    let mut aroon_down = vec![None; len];

    // Monotonic deques for O(N) sliding window argmax/argmin instead of O(N * period)
    // Pop back on <= (highs) / >= (lows) so newest index wins on ties, matching original.
    let mut max_deque: VecDeque<usize> = VecDeque::with_capacity(period + 1);
    let mut min_deque: VecDeque<usize> = VecDeque::with_capacity(period + 1);
    let period_f = period as f64;

    for i in 0..len {
        while max_deque.front().is_some_and(|&j| j + period < i) {
            max_deque.pop_front();
        }
        while min_deque.front().is_some_and(|&j| j + period < i) {
            min_deque.pop_front();
        }
        while max_deque.back().is_some_and(|&j| highs[j] <= highs[i]) {
            max_deque.pop_back();
        }
        while min_deque.back().is_some_and(|&j| lows[j] >= lows[i]) {
            min_deque.pop_back();
        }
        max_deque.push_back(i);
        min_deque.push_back(i);

        if i >= period {
            let high_idx = *max_deque.front().unwrap();
            let low_idx = *min_deque.front().unwrap();
            let periods_since_high = i - high_idx;
            let periods_since_low = i - low_idx;
            aroon_up[i] = Some(((period_f - periods_since_high as f64) / period_f) * 100.0);
            aroon_down[i] = Some(((period_f - periods_since_low as f64) / period_f) * 100.0);
        }
    }

    Ok(AroonResult {
        up: aroon_up,
        down: aroon_down,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aroon() {
        let highs = vec![10.0, 11.0, 12.0, 11.0, 10.0];
        let lows = vec![8.0, 9.0, 10.0, 9.0, 8.0];
        let result = aroon(&highs, &lows, 3).unwrap();

        assert_eq!(result.up.len(), 5);
        assert!(result.up[2].is_none());
        assert!(result.up[3].is_some());
    }

    #[test]
    fn chande_window_of_period_plus_one_bars_reaches_zero() {
        let highs = [5.0, 4.0, 3.0, 2.0, 6.0];
        let lows = [1.0, 2.0, 3.0, 4.0, 0.5];

        let result = aroon(&highs, &lows, 3).unwrap();

        // Bar 3: the high at bar 0 is 3 bars old, the low at bar 0 likewise.
        assert_eq!(result.up[3], Some(0.0));
        assert_eq!(result.down[3], Some(0.0));
        assert_eq!(result.up[4], Some(100.0));
        assert_eq!(result.down[4], Some(100.0));
    }

    #[test]
    fn a_usize_max_period_is_insufficient_data() {
        const BARS: [f64; 30] = [1.0; 30];
        assert!(matches!(
            aroon(&BARS, &BARS, usize::MAX),
            Err(IndicatorError::InsufficientData {
                need: usize::MAX,
                got: 30
            })
        ));
    }
}
