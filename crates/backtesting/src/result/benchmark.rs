use serde::{Deserialize, Serialize};

/// Comparison of strategy performance against a benchmark.
///
/// Populated when a benchmark symbol is supplied to `backtest_with_benchmark`.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkMetrics {
    /// Benchmark symbol (e.g. `"SPY"`)
    pub symbol: String,

    /// Buy-and-hold total return of the benchmark over the span both series
    /// cover, as a fraction (`0.05` means +5%): the benchmark's dividends are
    /// reinvested at the close of each ex-date bar.
    pub benchmark_return: f64,

    /// Buy-and-hold total return of the backtested symbol over the span both
    /// series cover, as a fraction (`0.05` means +5%), with the dividends the
    /// run was given reinvested the same way.
    pub buy_and_hold_return: f64,

    /// Jensen's Alpha: the strategy's annualised excess return beyond what its
    /// beta to the benchmark explains (CAPM), as a fraction (`0.02` means +2%
    /// a year).
    ///
    /// The intercept of the regression of per-bar strategy excess returns on
    /// benchmark excess returns, over the same paired returns as `beta`:
    /// `(mean(s - rf) - beta * mean(b - rf)) * bars_per_year`, with `rf` the
    /// per-bar rate `(1 + risk_free_rate)^(1 / bars_per_year) - 1`. A strategy
    /// that holds the benchmark at 2x leverage has an alpha of 0 when
    /// `risk_free_rate` is 0. `bars_per_year` here is the config's
    /// `benchmark_bars_per_year`, else its `bars_per_year`, and assumes the
    /// paired returns are one bar of the run apart, so pair a benchmark of the
    /// same interval.
    ///
    /// `None` when `beta` is `None`.
    pub jensens_alpha: Option<f64>,

    /// Beta: sensitivity of strategy returns to benchmark movements.
    ///
    /// `None` when fewer than 2 bars align with the benchmark or the
    /// benchmark's aligned returns have no variance.
    pub beta: Option<f64>,

    /// Information ratio: excess return per unit of tracking error (annualised).
    ///
    /// Annualised like `tracking_error`.
    ///
    /// `None` when fewer than 2 bars align with the benchmark or tracking error
    /// is zero.
    pub information_ratio: Option<f64>,

    /// Tracking error: annualised standard deviation of (strategy − benchmark)
    /// periodic returns, as a fraction. The denominator of `information_ratio`.
    ///
    /// Annualised by the config's `benchmark_bars_per_year`, else its
    /// `bars_per_year`: the paired returns exist only on bars both series
    /// trade, so their calendar is the sparser of the two.
    ///
    /// `None` when fewer than 2 bars align with the benchmark.
    pub tracking_error: Option<f64>,
}
