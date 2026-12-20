//! Volume Weighted Moving Average (VWMA) indicator.

use super::{IndicatorError, Result, ensure_period};

/// Calculate Volume Weighted Moving Average (VWMA).
///
/// Prices weighted by volume over the given period. A window that holds a
/// NaN or infinite price or volume, or whose volumes sum to zero, is `None`.
///
/// # Arguments
///
/// * `data` - Price data (typically close prices)
/// * `volumes` - Volume data
/// * `period` - Number of periods
///
/// # Formula
///
/// VWMA = Sum(Price * Volume) / Sum(Volume)
///
/// # Example
///
/// ```
/// use finance_query::indicators::vwma;
///
/// let prices = vec![10.0, 10.0, 10.0];
/// let volumes = vec![100.0, 100.0, 100.0];
/// let result = vwma(&prices, &volumes, 2).unwrap();
/// ```
pub fn vwma(data: &[f64], volumes: &[f64], period: usize) -> Result<Vec<Option<f64>>> {
    ensure_period("period", period)?;
    if data.len() != volumes.len() {
        return Err(IndicatorError::LengthMismatch);
    }
    if data.len() < period {
        return Err(IndicatorError::InsufficientData {
            need: period,
            got: data.len(),
        });
    }

    let mut result = vec![None; data.len()];
    let mut pv_sum = 0.0;
    let mut volume_sum = 0.0;
    let mut saw_non_finite = false;

    // A rolling sum whose window spans wildly different magnitudes can lose the
    // small terms entirely, leaving a denominator that is zero or near-zero once
    // the large term is subtracted back out. Rebuilding the window restores the
    // value a full rescan would have produced.
    let rebuild = |i: usize| -> (f64, f64) {
        let start = i + 1 - period;
        data[start..=i]
            .iter()
            .zip(volumes[start..=i].iter())
            .fold((0.0, 0.0), |(pv, v), (&p, &q)| (pv + p * q, v + q))
    };

    // Rolling add-new/subtract-old sums instead of rescanning the window each bar;
    // this reassociates the float sums, so results drift from a full rescan by ~1e-15 relative.
    for i in 0..data.len() {
        pv_sum += data[i] * volumes[i];
        volume_sum += volumes[i];
        if i >= period {
            let drop = i - period;
            pv_sum -= data[drop] * volumes[drop];
            volume_sum -= volumes[drop];
        }
        // A window with no volume left holds only rounding residue in the
        // rolling sums, which would divide into an arbitrary price. Only a bar
        // without volume can end such a window, so only then is it scanned.
        if volumes[i] == 0.0
            && volumes[(i + 1).saturating_sub(period)..=i]
                .iter()
                .all(|&v| v == 0.0)
        {
            saw_non_finite |= !(pv_sum.is_finite() && volume_sum.is_finite());
            (pv_sum, volume_sum) = (0.0, 0.0);
        } else if i + 1 >= period {
            // Volumes and price*volume terms are non-negative, so a non-positive
            // running sum can only come from cancellation; the same is true of a
            // sum that has shrunk below the bar's own contribution.
            let term = data[i] * volumes[i];
            if volume_sum <= 0.0 || volume_sum < volumes[i] || pv_sum < 0.0 || pv_sum < term {
                saw_non_finite |= !(pv_sum.is_finite() && volume_sum.is_finite());
                (pv_sum, volume_sum) = rebuild(i);
            }
        }
        if i + 1 >= period && volume_sum != 0.0 {
            result[i] = Some(pv_sum / volume_sum);
        }
    }

    // A NaN or infinity stays in the running sums until a rebuild replaces them.
    if saw_non_finite || !(pv_sum.is_finite() && volume_sum.is_finite()) {
        return Ok(vwma_of_finite_windows(data, volumes, period));
    }
    Ok(result)
}

/// Rescans every window, with `None` for one holding a non-finite value.
#[cold]
fn vwma_of_finite_windows(data: &[f64], volumes: &[f64], period: usize) -> Vec<Option<f64>> {
    let mut result = vec![None; data.len()];
    for end in period - 1..data.len() {
        let start = end + 1 - period;
        let (pv, v) = data[start..=end]
            .iter()
            .zip(&volumes[start..=end])
            .fold((0.0, 0.0), |(pv, v), (&p, &q)| (pv + p * q, v + q));
        let value = pv / v;
        if value.is_finite() {
            result[end] = Some(value);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vwma() {
        let prices = vec![10.0, 12.0, 14.0, 16.0];
        let volumes = vec![100.0, 200.0, 100.0, 200.0];
        let result = vwma(&prices, &volumes, 2).unwrap();

        assert_eq!(result.len(), 4);
        assert!(result[0].is_none());

        // i=1: (10*100 + 12*200) / (100+200) = (1000 + 2400) / 300 = 3400/300 = 11.333
        assert!(result[1].is_some());
        let val = result[1].unwrap();
        assert!((val - 11.3333).abs() < 0.001);
    }

    #[test]
    fn non_finite_input_blanks_only_the_windows_holding_it() {
        let prices = [10.0, f64::NAN, 12.0, 14.0, 16.0, 18.0];
        let volumes = [1.0, 1.0, 1.0, 1.0, f64::INFINITY, 1.0];

        let result = vwma(&prices, &volumes, 2).unwrap();

        assert_eq!(result, vec![None, None, None, Some(13.0), None, None]);
        let recovered = vwma(&prices, &[1.0; 6], 2).unwrap();
        assert_eq!(recovered[3..], [Some(13.0), Some(15.0), Some(17.0)]);
    }

    #[test]
    fn non_finite_input_is_caught_when_a_rebuild_clears_the_sums() {
        let prices = [10.0, f64::NAN, 12.0, 14.0, 16.0, 18.0];
        let volumes = [1.0, 1.0, 1.0, 0.0, 0.0, 1.0];

        let result = vwma(&prices, &volumes, 2).unwrap();

        // Bar 3 holds [12, 14] with volumes [1, 0]; bar 4 has no volume.
        assert_eq!(result, vec![None, None, None, Some(12.0), None, Some(18.0)]);
    }

    /// Reference implementation: the pre-optimization full-window rescan.
    fn vwma_reference(data: &[f64], volumes: &[f64], period: usize) -> Vec<Option<f64>> {
        let mut out = vec![None; data.len()];
        for i in (period - 1)..data.len() {
            let s = i + 1 - period;
            let mut pv = 0.0;
            let mut v = 0.0;
            for (&p, &q) in data[s..=i].iter().zip(volumes[s..=i].iter()) {
                pv += p * q;
                v += q;
            }
            if v != 0.0 {
                out[i] = Some(pv / v);
            }
        }
        out
    }

    #[test]
    fn rolling_survives_catastrophic_cancellation() {
        // One enormous volume swamps the small ones; subtracting it back out
        // leaves a denominator of zero unless the window is rebuilt.
        let data = [10.0, 11.0, 12.0, 13.0, 14.0];
        let volumes = [1e17, 1.0, 1.0, 1.0, 1.0];
        let got = vwma(&data, &volumes, 3).unwrap();
        let want = vwma_reference(&data, &volumes, 3);
        assert_eq!(got, want, "rolling diverged from a full rescan");
        assert_eq!(got[3], Some(12.0));
        assert_eq!(got[4], Some(13.0));
    }

    #[test]
    fn rolling_survives_numerator_cancellation() {
        // The volumes are ordinary here, so only the numerator cancels: a price
        // outlier swamps the later price*volume terms and subtracting it back
        // out leaves a numerator near zero unless the window is rebuilt.
        let data = [1e20, 10.0, 11.0, 12.0, 13.0];
        let volumes = [1.0; 5];
        let got = vwma(&data, &volumes, 3).unwrap();
        let want = vwma_reference(&data, &volumes, 3);
        assert_eq!(got, want, "rolling diverged from a full rescan");
        assert_eq!(got[3], Some(11.0));
        assert_eq!(got[4], Some(12.0));
    }

    #[test]
    fn rolling_matches_reference_within_bound() {
        let n = 5_000;
        let data: Vec<f64> = (0..n)
            .map(|i| 100.0 + (i as f64 * 0.7).sin() * 20.0)
            .collect();
        let volumes: Vec<f64> = (0..n).map(|i| 1_000.0 + (i % 997) as f64).collect();

        for period in [2usize, 20, 200] {
            let got = vwma(&data, &volumes, period).unwrap();
            let want = vwma_reference(&data, &volumes, period);
            assert_eq!(got.len(), want.len());
            for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
                match (g, w) {
                    (Some(a), Some(b)) => {
                        let rel = (a - b).abs() / b.abs().max(1e-12);
                        assert!(
                            rel < 1e-11,
                            "period={period} i={i}: {a} vs {b} (rel {rel:e})"
                        );
                    }
                    (None, None) => {}
                    _ => panic!("period={period} i={i}: None/Some mismatch"),
                }
            }
        }
    }

    #[test]
    fn a_window_without_volume_is_none() {
        let prices = [108.85, 104.8, 108.45, 90.58, 99.31, 108.87];
        let volumes = [3.11, 3.71, 3.98, 0.0, 0.0, 0.0];
        let result = vwma(&prices, &volumes, 3).unwrap();

        assert!(result[4].is_some());
        assert_eq!(result[5], None);
    }
}
