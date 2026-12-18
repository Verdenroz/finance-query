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

    /// Jensen's Alpha: annualised strategy excess return over the benchmark (CAPM),
    /// as a fraction (`0.02` means +2% a year).
    ///
    /// Computed as `strategy_ann - rf - β × (benchmark_ann - rf)` on the
    /// timestamp-aligned subset of strategy and benchmark returns.
    ///
    /// # Accuracy Caveat
    ///
    /// Annualisation uses `aligned_bars / bars_per_year` to estimate elapsed
    /// years.  If the strategy and benchmark candles have different sampling
    /// frequencies (e.g., daily strategy vs. weekly benchmark), the aligned
    /// subset contains far fewer bars than the full backtest period and the
    /// per-year estimate will be wrong: both `strategy_ann` and `benchmark_ann`
    /// are inflated by the same factor, but the risk-free rate is always the
    /// true annual rate, making alpha unreliable.
    ///
    /// For accurate alpha, supply benchmark candles with the same interval
    /// as the strategy candles.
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
    /// `None` when fewer than 2 bars align with the benchmark or tracking error
    /// is zero.
    pub information_ratio: Option<f64>,

    /// Tracking error: annualised standard deviation of (strategy − benchmark)
    /// periodic returns, as a fraction. The denominator of `information_ratio`.
    ///
    /// `None` when fewer than 2 bars align with the benchmark.
    pub tracking_error: Option<f64>,
}
