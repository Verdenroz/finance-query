//! Standalone risk-adjusted return ratios.
//!
//! These complement the Sharpe ratio already computed inside the backtesting engine,
//! providing access to these metrics without running a full backtest.

/// Compute the annualised Sharpe Ratio.
///
/// `Sharpe = (mean_return - risk_free_rate) / std_dev`, annualised by `sqrt(periods_per_year)`.
///
/// # Arguments
///
/// * `returns` - Per-period returns as fractions (e.g., daily returns)
/// * `risk_free_rate` - Risk-free rate per period (e.g., 0.0001 for daily, about 2.5% annual)
/// * `periods_per_year` - Trading periods in a year (252 for daily, 52 for weekly)
///
/// Returns `None` when fewer than 2 observations, standard deviation is zero,
/// or `periods_per_year` is not positive.
pub fn sharpe_ratio(returns: &[f64], risk_free_rate: f64, periods_per_year: f64) -> Option<f64> {
    if !is_positive(periods_per_year) {
        return None;
    }
    let (mean, std_dev) = mean_and_std(returns)?;
    sharpe_with_stats(mean, std_dev, risk_free_rate, periods_per_year)
}

fn is_positive(x: f64) -> bool {
    x > 0.0
}

/// Sample mean and standard deviation (n-1 denominator).
pub(crate) fn mean_and_std(returns: &[f64]) -> Option<(f64, f64)> {
    if returns.len() < 2 {
        return None;
    }
    let mean = returns.iter().sum::<f64>() / returns.len() as f64;
    let variance =
        returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (returns.len() - 1) as f64;
    Some((mean, variance.sqrt()))
}

/// `sharpe_ratio` given a precomputed mean and standard deviation.
pub(crate) fn sharpe_with_stats(
    mean: f64,
    std_dev: f64,
    risk_free_rate: f64,
    periods_per_year: f64,
) -> Option<f64> {
    if std_dev == 0.0 {
        return None;
    }
    Some((mean - risk_free_rate) / std_dev * periods_per_year.sqrt())
}

/// Compute the annualised Sortino Ratio (penalises only downside volatility).
///
/// `Sortino = (mean_return - risk_free_rate) / downside_std * sqrt(periods_per_year)`.
/// `downside_std` is the square root of the sum of `min(r - risk_free_rate, 0)^2`
/// over all `n` returns, divided by `n` (Sortino and Price 1994).
///
/// Returns `None` when fewer than 2 observations, downside deviation is zero,
/// or `periods_per_year` is not positive.
pub fn sortino_ratio(returns: &[f64], risk_free_rate: f64, periods_per_year: f64) -> Option<f64> {
    if returns.len() < 2 || !is_positive(periods_per_year) {
        return None;
    }

    let mean = returns.iter().sum::<f64>() / returns.len() as f64;

    let downside_variance = returns
        .iter()
        .map(|r| {
            let diff = r - risk_free_rate;
            if diff < 0.0 { diff.powi(2) } else { 0.0 }
        })
        .sum::<f64>()
        / returns.len() as f64;

    let downside_std = downside_variance.sqrt();

    if downside_std == 0.0 {
        return None;
    }

    Some((mean - risk_free_rate) / downside_std * periods_per_year.sqrt())
}

/// Compute the Omega Ratio at a `0.0` threshold: probability-weighted ratio
/// of gains to losses over the full return distribution.
///
/// `Σ max(r, 0) / Σ max(-r, 0)`. More general than Sharpe, since it considers the
/// full return distribution rather than only mean and standard deviation.
/// `None` when unbounded: no negative returns and at least one positive.
/// `Some(0.0)` when there are neither.
pub fn omega_ratio(returns: &[f64]) -> Option<f64> {
    crate::perf_metrics::omega_ratio(returns)
}

/// Compute the Kelly Criterion: optimal fraction of capital to risk, given a
/// win rate and average win/loss magnitudes (in percent).
///
/// `W - (1 - W) / R` where `R = avg_win_percent / abs(avg_loss_percent)`. `None`
/// when unbounded: no losses and positive wins. `Some(0.0)` for other
/// degenerate inputs.
///
/// Use [`win_loss_stats`] to derive `decisive_win_rate`/`avg_win_percent`/
/// `avg_loss_percent` from a plain return series (treating each
/// positive-return period as a "win" and each negative-return period as a
/// "loss").
pub fn kelly_criterion(win_rate: f64, avg_win_percent: f64, avg_loss_percent: f64) -> Option<f64> {
    crate::perf_metrics::kelly_criterion(win_rate, avg_win_percent, avg_loss_percent)
}

/// Compute the Ulcer Index: root-mean-square of drawdown depth across a
/// return series, expressed as a percentage (0 to 100).
///
/// Unlike [`max_drawdown`](super::max_drawdown), penalises both depth and
/// duration of drawdowns: a long shallow drawdown scores higher than a
/// brief deep one.
pub fn ulcer_index(returns: &[f64]) -> f64 {
    crate::perf_metrics::ulcer_index(&super::drawdown::drawdown_series(returns))
}

/// Compute the Information Ratio vs a benchmark: annualised mean excess
/// return divided by tracking error.
///
/// Returns `None` when the series differ in length, fewer than 2 aligned
/// observations are available, tracking error is zero, or `periods_per_year`
/// is not positive.
pub fn information_ratio(
    asset_returns: &[f64],
    benchmark_returns: &[f64],
    periods_per_year: f64,
) -> Option<f64> {
    if !is_positive(periods_per_year) {
        return None;
    }
    crate::perf_metrics::information_ratio(asset_returns, benchmark_returns, periods_per_year)
}

/// Compute the tracking error vs a benchmark: annualised standard deviation
/// of (asset - benchmark) periodic returns.
///
/// Returns `None` when the series differ in length, fewer than 2 aligned
/// observations are available, or `periods_per_year` is not positive.
pub fn tracking_error(
    asset_returns: &[f64],
    benchmark_returns: &[f64],
    periods_per_year: f64,
) -> Option<f64> {
    if !is_positive(periods_per_year) {
        return None;
    }
    crate::perf_metrics::tracking_error(asset_returns, benchmark_returns, periods_per_year)
}

/// Win rate and average win/loss size derived from a return series.
///
/// Produced by [`win_loss_stats`]; all fields are `0.0` for an empty series.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct WinLossStats {
    /// Fraction of periods with a positive return (0.0 to 1.0).
    pub win_rate: f64,
    /// Fraction of non-flat periods with a positive return (0.0 to 1.0): the
    /// win rate [`kelly_criterion`] takes.
    pub decisive_win_rate: f64,
    /// Mean return of the winning periods, in percent points (5.0 = 5%).
    pub avg_win_percent: f64,
    /// Mean return of the losing periods, in percent points (-5.0 = -5%).
    pub avg_loss_percent: f64,
}

/// Derive win-rate and average win/loss percentages from a return series,
/// treating each period as if it were a discrete "trade" (a positive-return
/// period is a win, a negative-return period is a loss), the natural
/// analogue of backtesting trade statistics for a plain returns series with
/// no explicit trade log. Feeds [`kelly_criterion`].
///
/// All fields of the result are `0.0` for an empty series.
pub fn win_loss_stats(returns: &[f64]) -> WinLossStats {
    let total = returns.len();
    if total == 0 {
        return WinLossStats::default();
    }

    let wins: Vec<f64> = returns.iter().copied().filter(|&r| r > 0.0).collect();
    let losses: Vec<f64> = returns.iter().copied().filter(|&r| r < 0.0).collect();

    let win_rate = wins.len() as f64 / total as f64;
    let decisive = wins.len() + losses.len();
    let decisive_win_rate = if decisive == 0 {
        0.0
    } else {
        wins.len() as f64 / decisive as f64
    };
    let avg_win_percent = if wins.is_empty() {
        0.0
    } else {
        wins.iter().sum::<f64>() / wins.len() as f64 * 100.0
    };
    let avg_loss_percent = if losses.is_empty() {
        0.0
    } else {
        losses.iter().sum::<f64>() / losses.len() as f64 * 100.0
    };

    WinLossStats {
        win_rate,
        decisive_win_rate,
        avg_win_percent,
        avg_loss_percent,
    }
}

/// Compute the Calmar Ratio: annualised return divided by maximum drawdown.
///
/// # Arguments
///
/// * `total_return` - Cumulative return over the entire period (fraction)
/// * `years` - Length of the period in years
/// * `max_drawdown` - Maximum drawdown as a positive fraction (e.g., 0.30 = 30%)
///
/// Returns `None` when `max_drawdown` is zero, `years` is not positive, or
/// `total_return` is below -1 (a loss of more than the whole capital).
pub fn calmar_ratio(total_return: f64, years: f64, max_drawdown: f64) -> Option<f64> {
    if max_drawdown == 0.0 || !is_positive(years) || total_return < -1.0 {
        return None;
    }
    let annualised = (1.0 + total_return).powf(1.0 / years) - 1.0;
    Some(annualised / max_drawdown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sharpe_positive_returns() {
        let returns = vec![0.001_f64; 252];
        let s = sharpe_ratio(&returns, 0.0, 252.0).unwrap();
        assert!(s > 0.0, "Expected positive Sharpe, got {s}");
    }

    #[test]
    fn sortino_downside_deviation_divides_by_every_period() {
        let sortino = sortino_ratio(&[0.02, -0.01, 0.03, -0.02], 0.0, 252.0).unwrap();
        let expected = 0.005 / (0.0005_f64 / 4.0).sqrt() * 252.0_f64.sqrt();
        assert!((sortino - expected).abs() < 1e-9, "got {sortino}");
    }

    #[test]
    fn test_sortino_only_positive() {
        // All positive returns → downside std = 0 → None
        let returns = vec![0.01_f64; 252];
        assert!(sortino_ratio(&returns, 0.0, 252.0).is_none());
    }

    #[test]
    fn non_positive_periods_per_year_is_none() {
        let returns = [0.01, -0.02, 0.03, -0.01];
        let bench = [0.02, -0.01, 0.01, 0.0];
        for ppy in [0.0, -252.0, f64::NAN] {
            assert_eq!(sharpe_ratio(&returns, 0.0, ppy), None);
            assert_eq!(sortino_ratio(&returns, 0.0, ppy), None);
            assert_eq!(information_ratio(&returns, &bench, ppy), None);
            assert_eq!(tracking_error(&returns, &bench, ppy), None);
        }
        assert_eq!(calmar_ratio(0.2, f64::NAN, 0.1), None);
    }

    #[test]
    fn test_calmar_zero_drawdown() {
        assert!(calmar_ratio(0.20, 2.0, 0.0).is_none());
    }

    #[test]
    fn calmar_is_none_for_a_loss_beyond_total() {
        assert_eq!(calmar_ratio(-1.5, 2.0, 1.0), None);
        assert_eq!(calmar_ratio(-1.0, 2.0, 1.0), Some(-1.0));
    }

    #[test]
    fn test_calmar_simple() {
        // 20% total over 2 years, 10% max drawdown
        // annualised ≈ 9.54%, Calmar ≈ 0.954
        let c = calmar_ratio(0.20, 2.0, 0.10).unwrap();
        assert!((c - 0.954).abs() < 0.01, "got {c}");
    }
}
