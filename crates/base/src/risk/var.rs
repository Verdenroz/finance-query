//! Value at Risk (VaR) calculations.

/// Compute historical VaR at the given confidence level.
///
/// Returns the loss that is exceeded only `(1 - confidence)` fraction of the time,
/// expressed as a positive number (a loss).
///
/// The tail holds the `k = ceil(n * (1 - confidence))` worst returns, at least
/// one, and VaR is the loss of the `k`-th worst return, the lower empirical
/// quantile. [`historical_cvar`](super::historical_cvar) averages the same tail.
///
/// # Arguments
///
/// * `returns` - Per-period simple returns as fractions (e.g. 0.02 = 2%); the
///   result covers a horizon of one period
/// * `confidence` - Confidence level, e.g. 0.95 for 95% VaR
///
/// Returns `None` when `returns` is empty or `confidence` is outside (0, 1).
pub fn historical_var(returns: &[f64], confidence: f64) -> Option<f64> {
    if returns.is_empty() || !is_confidence(confidence) {
        return None;
    }

    let mut sorted = returns.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));

    historical_var_sorted(&sorted, confidence)
}

/// `historical_var` over an already-sorted slice.
pub(crate) fn historical_var_sorted(sorted: &[f64], confidence: f64) -> Option<f64> {
    let k = tail_len(sorted.len(), confidence)?;
    Some(-sorted[k - 1])
}

/// Number of worst returns in the `confidence` tail of `n` returns, `None`
/// when `n` is 0.
pub(crate) fn tail_len(n: usize, confidence: f64) -> Option<usize> {
    if n == 0 {
        return None;
    }
    // The epsilon absorbs float error in `1 - confidence`, so 100 returns at
    // 0.95 give a tail of 5, not 6.
    let k = (n as f64 * (1.0 - confidence) - 1e-9).ceil() as usize;
    Some(k.clamp(1, n))
}

/// Compute parametric (variance-covariance) VaR assuming normally distributed returns.
///
/// Uses the normal distribution's z-score for the confidence level.
///
/// # Arguments
///
/// * `returns` - Per-period returns as fractions; the result covers a horizon
///   of one period
/// * `confidence` - Confidence level (0.95 or 0.99 are common)
///
/// Returns `None` when fewer than 2 observations are provided or `confidence`
/// is outside (0, 1).
pub fn parametric_var(returns: &[f64], confidence: f64) -> Option<f64> {
    if !is_confidence(confidence) {
        return None;
    }
    let (mean, std_dev) = super::ratios::mean_and_std(returns)?;
    Some(parametric_var_with_stats(mean, std_dev, confidence))
}

pub(crate) fn is_confidence(confidence: f64) -> bool {
    confidence > 0.0 && confidence < 1.0
}

/// `parametric_var` given a precomputed mean and standard deviation.
pub(crate) fn parametric_var_with_stats(mean: f64, std_dev: f64, confidence: f64) -> f64 {
    -(mean - normal_quantile(confidence) * std_dev)
}

/// Inverse of the standard normal CDF for `p` in (0, 1), by Wichura's
/// algorithm AS241 (PPND16), accurate to about 1e-16.
pub(crate) fn normal_quantile(p: f64) -> f64 {
    let q = p - 0.5;
    if q.abs() <= 0.425 {
        let r = 0.180625 - q * q;
        return q * horner(&CENTRAL_NUM, r) / horner(&CENTRAL_DEN, r);
    }
    let r = (-(if q < 0.0 { p } else { 1.0 - p }).ln()).sqrt();
    let x = if r <= 5.0 {
        horner(&TAIL_NUM, r - 1.6) / horner(&TAIL_DEN, r - 1.6)
    } else {
        horner(&FAR_TAIL_NUM, r - 5.0) / horner(&FAR_TAIL_DEN, r - 5.0)
    };
    if q < 0.0 { -x } else { x }
}

fn horner(coefficients: &[f64; 8], x: f64) -> f64 {
    coefficients.iter().rev().fold(0.0, |acc, c| acc * x + c)
}

const CENTRAL_NUM: [f64; 8] = [
    3.3871328727963665,
    133.14166789178438,
    1971.5909503065513,
    13731.69376550946,
    45921.95393154987,
    67265.7709270087,
    33430.57558358813,
    2509.0809287301227,
];
const CENTRAL_DEN: [f64; 8] = [
    1.0,
    42.31333070160091,
    687.1870074920579,
    5394.196021424751,
    21213.794301586597,
    39307.89580009271,
    28729.085735721943,
    5226.495278852854,
];
const TAIL_NUM: [f64; 8] = [
    1.4234371107496835,
    4.630337846156546,
    5.769497221460691,
    3.6478483247632045,
    1.2704582524523684,
    0.2417807251774506,
    0.022723844989269184,
    0.0007745450142783414,
];
const TAIL_DEN: [f64; 8] = [
    1.0,
    2.053191626637759,
    1.6763848301838038,
    0.6897673349851,
    0.14810397642748008,
    0.015198666563616457,
    0.0005475938084995345,
    1.0507500716444169e-09,
];
const FAR_TAIL_NUM: [f64; 8] = [
    6.657904643501103,
    5.463784911164114,
    1.7848265399172913,
    0.29656057182850487,
    0.026532189526576124,
    0.0012426609473880784,
    2.7115555687434876e-05,
    2.0103343992922881e-07,
];
const FAR_TAIL_DEN: [f64; 8] = [
    1.0,
    0.599832206555888,
    0.1369298809227358,
    0.014875361290850615,
    0.0007868691311456133,
    1.8463183175100548e-05,
    1.421511758316446e-07,
    2.0442631033899397e-15,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_historical_var_empty() {
        assert!(historical_var(&[], 0.95).is_none());
    }

    #[test]
    fn test_historical_var_simple() {
        // With returns [-0.10, -0.05, 0.0, 0.05, 0.10], 95% VaR on 5 obs
        // sorted: [-0.10, -0.05, 0.0, 0.05, 0.10]
        // idx = (1 - 0.95) * 5 = 0 → sorted[0] = -0.10 → VaR = 0.10
        let returns = [-0.05_f64, 0.0, 0.05, 0.10, -0.10];
        let var = historical_var(&returns, 0.95).unwrap();
        assert!((var - 0.10).abs() < 1e-9, "got {var}");
    }

    #[test]
    fn historical_var_is_the_kth_worst_loss() {
        let returns: Vec<f64> = (1..=100).map(|i| -(i as f64) / 1000.0).collect();
        for (c, expected) in [(0.90, 0.091), (0.95, 0.096), (0.99, 0.100)] {
            let var = historical_var(&returns, c).unwrap();
            assert!((var - expected).abs() < 1e-12, "c = {c}: {var}");
        }
    }

    #[test]
    fn test_parametric_var_reasonable() {
        let returns: Vec<f64> = (0..100)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        let var = parametric_var(&returns, 0.95).unwrap();
        assert!(var > 0.0, "VaR must be positive");
    }

    // Expected values: R `qnorm`, which also implements AS241, printed to 10 digits.
    #[test]
    fn normal_quantile_matches_published_values() {
        for (p, z) in [
            (0.5, 0.0),
            (0.90, 1.281551566),
            (0.95, 1.644853627),
            (0.97, 1.880793608),
            (0.975, 1.959963985),
            (0.99, 2.326347874),
            (0.9999, 3.719016485),
            (0.02, -2.053748911),
            (1e-10, -6.361340902),
        ] {
            assert!((normal_quantile(p) - z).abs() < 1e-9, "p = {p}");
        }
    }

    #[test]
    fn parametric_var_uses_exact_quantile() {
        let returns = [0.01, -0.01, 0.01, -0.01];
        let std_dev = (0.0004_f64 / 3.0).sqrt();
        let var_95 = parametric_var(&returns, 0.95).unwrap();
        let var_99 = parametric_var(&returns, 0.99).unwrap();
        assert!((var_95 - 1.644853627 * std_dev).abs() < 1e-11);
        assert!((var_99 - 2.326347874 * std_dev).abs() < 1e-11);
    }

    #[test]
    fn confidence_outside_unit_interval_is_none() {
        let returns = [-0.05_f64, 0.0, 0.05, 0.10, -0.10];
        for c in [0.0, 1.0, -0.5, 1.5, f64::NAN] {
            assert_eq!(historical_var(&returns, c), None);
            assert_eq!(parametric_var(&returns, c), None);
        }
    }
}
