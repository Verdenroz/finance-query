//! ZigZag indicator: filters out price moves smaller than a relative
//! threshold, connecting only the significant swing highs and lows.

use super::{IndicatorError, Result, ensure_positive};
use serde::{Deserialize, Serialize};

/// A ZigZag swing point.
///
/// Every point but the last is confirmed by a reversal of at least the
/// threshold. The last point is the extreme of the swing still in progress,
/// and it moves while that swing extends.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "dataframe",
    derive(crate::ToDataFrame),
    dataframe(crate = "crate")
)]
#[non_exhaustive]
pub struct ZigZagPoint {
    /// Index into the original `highs`/`lows` slices where this swing occurred.
    pub index: usize,
    /// Price at the pivot (the high or low that qualified as a swing point).
    pub price: f64,
    /// `true` for a swing high, `false` for a swing low.
    pub is_high: bool,
}

/// Calculate ZigZag swing points from high/low series using a fractional
/// reversal threshold.
///
/// Starting from the first bar, price must move by at least `deviation_rate`
/// (e.g. `0.05` for 5%) away from the running extreme before a reversal is
/// confirmed and a pivot recorded. The first trend starts once a high clears
/// the lowest low so far, or a low clears the highest high so far, by that
/// margin; the opening extreme it moved away from is not a pivot. Consecutive pivots always alternate
/// between highs and lows. The final unconfirmed extreme (the most recent
/// swing-in-progress) is included as the last point.
///
/// # Arguments
///
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `deviation_rate` - Minimum reversal size as a fraction (e.g. `0.05` = 5%)
///
/// # Example
///
/// ```
/// use finance_query::indicators::zigzag;
///
/// let highs = vec![100.0, 110.0, 90.0, 120.0, 80.0];
/// let lows = vec![100.0, 110.0, 90.0, 120.0, 80.0];
/// let pivots = zigzag(&highs, &lows, 0.05).unwrap();
///
/// assert_eq!(pivots.len(), 4);
/// assert!(pivots[0].is_high);
/// assert!(!pivots[1].is_high);
/// ```
pub fn zigzag(highs: &[f64], lows: &[f64], deviation_rate: f64) -> Result<Vec<ZigZagPoint>> {
    let mut pivots = Vec::new();
    let in_progress = swings(highs, lows, deviation_rate, |point, _| pivots.push(point))?;
    pivots.extend(in_progress);
    Ok(pivots)
}

/// Confirmed ZigZag pivots, each with the index of the bar that confirmed it.
///
/// A pivot is only known once price reverses by the threshold, some bars
/// after the pivot itself. Strategies must read it at that confirming bar,
/// not at [`ZigZagPoint::index`], or they see the swing before it happened.
/// The swing still in progress is left out, since nothing has confirmed it.
#[doc(hidden)]
pub fn zigzag_confirmations(
    highs: &[f64],
    lows: &[f64],
    deviation_rate: f64,
) -> Result<Vec<(ZigZagPoint, usize)>> {
    let mut pivots = Vec::new();
    swings(highs, lows, deviation_rate, |point, confirmed_at| {
        pivots.push((point, confirmed_at));
    })?;
    Ok(pivots)
}

/// Walks the swings, passing each confirmed pivot and the index of the bar
/// that confirmed it to `on_pivot`, and returns the swing still in progress.
fn swings(
    highs: &[f64],
    lows: &[f64],
    deviation_rate: f64,
    mut on_pivot: impl FnMut(ZigZagPoint, usize),
) -> Result<Option<ZigZagPoint>> {
    ensure_positive("deviation_rate", deviation_rate)?;
    if highs.len() != lows.len() {
        return Err(IndicatorError::LengthMismatch);
    }
    if highs.len() < 2 {
        return Err(IndicatorError::InsufficientData {
            need: 2,
            got: highs.len(),
        });
    }

    let threshold = deviation_rate;

    let mut trend: Option<bool> = None; // Some(true) = uptrend (tracking a high), Some(false) = downtrend
    let mut extreme_idx = 0usize;
    let mut extreme_price = highs[0];
    let mut run_high = highs[0];
    let mut run_low = lows[0];

    for i in 1..highs.len() {
        match trend {
            None => {
                if highs[i] >= run_low * (1.0 + threshold) {
                    trend = Some(true);
                    extreme_idx = i;
                    extreme_price = highs[i];
                } else if lows[i] <= run_high * (1.0 - threshold) {
                    trend = Some(false);
                    extreme_idx = i;
                    extreme_price = lows[i];
                } else {
                    run_high = run_high.max(highs[i]);
                    run_low = run_low.min(lows[i]);
                }
            }
            Some(true) => {
                if highs[i] > extreme_price {
                    extreme_price = highs[i];
                    extreme_idx = i;
                } else if lows[i] <= extreme_price * (1.0 - threshold) {
                    on_pivot(
                        ZigZagPoint {
                            index: extreme_idx,
                            price: extreme_price,
                            is_high: true,
                        },
                        i,
                    );
                    trend = Some(false);
                    extreme_price = lows[i];
                    extreme_idx = i;
                }
            }
            Some(false) => {
                if lows[i] < extreme_price {
                    extreme_price = lows[i];
                    extreme_idx = i;
                } else if highs[i] >= extreme_price * (1.0 + threshold) {
                    on_pivot(
                        ZigZagPoint {
                            index: extreme_idx,
                            price: extreme_price,
                            is_high: false,
                        },
                        i,
                    );
                    trend = Some(true);
                    extreme_price = highs[i];
                    extreme_idx = i;
                }
            }
        }
    }

    Ok(trend.map(|is_high| ZigZagPoint {
        index: extreme_idx,
        price: extreme_price,
        is_high,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zigzag_basic() {
        let highs = vec![100.0, 110.0, 90.0, 120.0, 80.0];
        let lows = vec![100.0, 110.0, 90.0, 120.0, 80.0];
        let pivots = zigzag(&highs, &lows, 0.05).unwrap();

        assert_eq!(pivots.len(), 4);
        assert_eq!(
            pivots[0],
            ZigZagPoint {
                index: 1,
                price: 110.0,
                is_high: true
            }
        );
        assert_eq!(
            pivots[1],
            ZigZagPoint {
                index: 2,
                price: 90.0,
                is_high: false
            }
        );
        assert_eq!(
            pivots[2],
            ZigZagPoint {
                index: 3,
                price: 120.0,
                is_high: true
            }
        );
        assert_eq!(
            pivots[3],
            ZigZagPoint {
                index: 4,
                price: 80.0,
                is_high: false
            }
        );
    }

    #[test]
    fn test_zigzag_alternates() {
        let highs = vec![100.0, 110.0, 90.0, 120.0, 80.0];
        let lows = vec![100.0, 110.0, 90.0, 120.0, 80.0];
        let pivots = zigzag(&highs, &lows, 0.05).unwrap();
        for w in pivots.windows(2) {
            assert_ne!(w[0].is_high, w[1].is_high, "pivots must alternate");
        }
    }

    #[test]
    fn test_zigzag_small_moves_filtered() {
        // Moves within the threshold shouldn't produce intermediate pivots.
        let highs = vec![100.0, 101.0, 100.5, 101.5, 130.0];
        let lows = vec![100.0, 100.5, 100.0, 101.0, 129.0];
        let pivots = zigzag(&highs, &lows, 0.10).unwrap();
        // Only the final large move to 130 should register (plus possibly the trend start).
        assert!(pivots.len() <= 2);
    }

    #[test]
    fn swings_before_the_first_trend_measure_from_the_running_extremes() {
        let prices = vec![100.0, 96.0, 104.0, 96.0, 104.0, 96.0, 104.0];
        let pivots = zigzag(&prices, &prices, 0.05).unwrap();
        let points: Vec<(usize, bool)> = pivots.iter().map(|p| (p.index, p.is_high)).collect();
        assert_eq!(
            points,
            vec![(2, true), (3, false), (4, true), (5, false), (6, true)]
        );
    }

    #[test]
    fn a_falling_open_starts_a_downtrend_from_the_running_high() {
        let highs = vec![100.0, 103.0, 97.0];
        let pivots = zigzag(&highs, &highs, 0.05).unwrap();
        assert_eq!(
            pivots,
            vec![ZigZagPoint {
                index: 2,
                price: 97.0,
                is_high: false
            }]
        );
    }

    #[test]
    fn test_zigzag_invalid_deviation() {
        assert!(zigzag(&[1.0, 2.0], &[1.0, 2.0], 0.0).is_err());
        assert!(zigzag(&[1.0, 2.0], &[1.0, 2.0], -1.0).is_err());
    }

    #[test]
    fn test_zigzag_mismatched_lengths() {
        assert!(zigzag(&[1.0, 2.0], &[1.0], 0.05).is_err());
    }

    #[test]
    fn test_zigzag_empty() {
        assert!(zigzag(&[], &[], 0.05).is_err());
    }

    #[test]
    fn zigzag_needs_two_bars() {
        assert!(matches!(
            zigzag(&[100.0], &[100.0], 0.05),
            Err(IndicatorError::InsufficientData { need: 2, got: 1 })
        ));
        assert!(zigzag(&[100.0, 110.0], &[100.0, 110.0], 0.05).is_ok());
    }

    #[test]
    fn rejects_non_positive_deviation_rate() {
        let prices = vec![100.0, 110.0, 90.0];
        for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                zigzag(&prices, &prices, value),
                Err(IndicatorError::InvalidParameter { param, .. }) if param == "deviation_rate"
            ));
        }
    }
}
