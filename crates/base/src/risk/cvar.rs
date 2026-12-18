//! Conditional Value at Risk (CVaR / Expected Shortfall) calculations.
//!
//! CVaR is the average loss in the tail beyond the VaR threshold, a more
//! conservative tail-risk measure than VaR, which only reports the
//! threshold loss itself rather than the average loss beyond it.

use super::var::{is_confidence, normal_quantile, tail_len};

/// Compute historical CVaR (Expected Shortfall) at the given confidence level.
///
/// The mean loss of the `k = ceil(n * (1 - confidence))` worst returns, at
/// least one, the same tail whose boundary is [`historical_var`](super::historical_var).
///
/// # Arguments
///
/// * `returns` - Per-period simple returns as fractions (e.g. 0.02 = 2%); the
///   result covers a horizon of one period
/// * `confidence` - Confidence level, e.g. 0.95 for 95% CVaR
///
/// Returns `None` when `returns` is empty or `confidence` is outside (0, 1).
pub fn historical_cvar(returns: &[f64], confidence: f64) -> Option<f64> {
    if returns.is_empty() || !is_confidence(confidence) {
        return None;
    }
    let mut sorted = returns.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    historical_cvar_sorted(&sorted, confidence)
}

/// `historical_cvar` over an already-sorted slice.
pub(crate) fn historical_cvar_sorted(sorted: &[f64], confidence: f64) -> Option<f64> {
    let k = tail_len(sorted.len(), confidence)?;
    Some(-sorted[..k].iter().sum::<f64>() / k as f64)
}

/// Compute parametric CVaR assuming normally distributed returns.
///
/// Uses the closed-form Expected Shortfall for a normal distribution:
/// `ES = -(mean - std_dev * phi(z) / (1 - confidence))`, where `phi` is the
/// standard normal density and `z` is the confidence level's quantile.
///
/// # Arguments
///
/// * `returns` - Per-period returns as fractions; the result covers a horizon
///   of one period
/// * `confidence` - Confidence level (0.95 or 0.99 are common)
///
/// Returns `None` when fewer than 2 observations are provided or `confidence`
/// is outside (0, 1).
pub fn parametric_cvar(returns: &[f64], confidence: f64) -> Option<f64> {
    if !is_confidence(confidence) {
        return None;
    }
    let (mean, std_dev) = super::ratios::mean_and_std(returns)?;
    Some(parametric_cvar_with_stats(mean, std_dev, confidence))
}

/// `parametric_cvar` given a precomputed mean and standard deviation.
pub(crate) fn parametric_cvar_with_stats(mean: f64, std_dev: f64, confidence: f64) -> f64 {
    let z = normal_quantile(confidence);
    let phi_z = (-(z * z) / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
    let es_factor = phi_z / (1.0 - confidence);
    -(mean - es_factor * std_dev)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_historical_cvar_empty() {
        assert!(historical_cvar(&[], 0.95).is_none());
    }

    #[test]
    fn test_historical_cvar_simple() {
        // sorted: [-0.10, -0.05, 0.0, 0.05, 0.10]; 95% VaR idx = 0 -> tail = [-0.10]
        let returns = [-0.05_f64, 0.0, 0.05, 0.10, -0.10];
        let cvar = historical_cvar(&returns, 0.95).unwrap();
        assert!((cvar - 0.10).abs() < 1e-9, "got {cvar}");
    }

    #[test]
    fn historical_cvar_averages_exactly_the_tail() {
        let returns: Vec<f64> = (1..=100).map(|i| -(i as f64) / 1000.0).collect();
        for (c, expected) in [(0.90, 0.0955), (0.95, 0.098), (0.99, 0.100)] {
            let cvar = historical_cvar(&returns, c).unwrap();
            assert!((cvar - expected).abs() < 1e-12, "c = {c}: {cvar}");
        }
    }

    #[test]
    fn test_historical_cvar_worse_than_var() {
        // CVaR (average of the tail) should be at least as large as VaR
        // (the single threshold loss) for a fat left tail.
        let returns: Vec<f64> = vec![
            -0.30, -0.20, -0.15, -0.10, -0.05, 0.0, 0.02, 0.03, 0.04, 0.05,
        ];
        let cvar = historical_cvar(&returns, 0.90).unwrap();
        let var = super::super::var::historical_var(&returns, 0.90).unwrap();
        assert!(cvar >= var, "CVaR ({cvar}) should be >= VaR ({var})");
    }

    #[test]
    fn test_parametric_cvar_positive_for_volatile_returns() {
        let returns: Vec<f64> = (0..100)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        let cvar = parametric_cvar(&returns, 0.95).unwrap();
        assert!(cvar > 0.0, "CVaR must be positive");
    }

    // phi(z) / (1 - c) for the standard normal: 0.95 -> 2.0627128, 0.99 -> 2.6652142.
    #[test]
    fn parametric_cvar_matches_normal_expected_shortfall() {
        let returns = [0.01, -0.01, 0.01, -0.01];
        let std_dev = (0.0004_f64 / 3.0).sqrt();
        let cvar_95 = parametric_cvar(&returns, 0.95).unwrap();
        let cvar_99 = parametric_cvar(&returns, 0.99).unwrap();
        assert!((cvar_95 - 2.062712808 * std_dev).abs() < 1e-11);
        assert!((cvar_99 - 2.665214220 * std_dev).abs() < 1e-11);
    }

    #[test]
    fn confidence_outside_unit_interval_is_none() {
        let returns = [-0.05_f64, 0.0, 0.05, 0.10, -0.10];
        for c in [0.0, 1.0, -0.5, 1.5, f64::NAN] {
            assert_eq!(historical_cvar(&returns, c), None);
            assert_eq!(parametric_cvar(&returns, c), None);
        }
    }

    #[test]
    fn test_parametric_cvar_worse_than_var() {
        let returns: Vec<f64> = (0..100)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        let cvar = parametric_cvar(&returns, 0.95).unwrap();
        let var = super::super::var::parametric_var(&returns, 0.95).unwrap();
        assert!(
            cvar >= var,
            "parametric CVaR ({cvar}) should be >= VaR ({var})"
        );
    }
}
