//! Monte Carlo simulation for backtesting results.
//!
//! Re-samples trade return sequences to estimate the distribution of outcomes.
//! Each trade's return is its P&L over the equity realised just before it
//! exited, so leverage, scale-outs, overlapping positions and every sizing
//! mode move a simulated path as far as they moved the backtest. Drawdown is measured from trade to trade, so it
//! leaves out the swings while a position is open.
//! [`MonteCarloMethod::IidShuffle`] only reorders the observed trades, so it
//! varies the path-dependent drawdown and currency profit factor alone; the
//! bootstrap and parametric methods also vary the return and Sharpe.
//! Uses an embedded xorshift64 PRNG to avoid adding an external dependency.
//!
//! # Example
//!
//! ```ignore
//! use finance_query::backtesting::monte_carlo::{MonteCarloConfig, MonteCarloMethod, MonteCarloResult};
//!
//! // `result` is a completed BacktestResult
//! let mc = MonteCarloConfig::default()
//!     .method(MonteCarloMethod::block_bootstrap(10))
//!     .run(&result);
//! println!("Median return: {:.2}%", mc.total_return_dist.p50 * 100.0);
//! println!("95th pct drawdown: {:.2}%", mc.max_drawdown.p95 * 100.0);
//! ```

use serde::{Deserialize, Serialize};

use super::result::BacktestResult;
use crate::position::Trade;

// ── Resampling method ─────────────────────────────────────────────────────────

/// Resampling method used for Monte Carlo simulation.
///
/// Each method makes different assumptions about trade return structure.
/// Choose based on your strategy's autocorrelation characteristics.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum MonteCarloMethod {
    /// Random reordering of the observed trade returns (Fisher-Yates). Default.
    ///
    /// Every simulation holds the same trades in a different order, so total
    /// return and Sharpe are identical in each one and only the path-dependent
    /// max drawdown and currency profit factor vary. Use it to ask how deep the
    /// drawdown could have been with the same trades; use [`Bootstrap`](Self::Bootstrap)
    /// or a block bootstrap for a distribution of returns. Destroys
    /// autocorrelation, which may underestimate sustained drawdowns for
    /// trend-following strategies.
    #[default]
    IidShuffle,

    /// IID bootstrap: draws each trade return with replacement.
    ///
    /// Each simulation holds a different sample of the observed trades, so
    /// total return, Sharpe, profit factor and drawdown all vary. Treats trades
    /// as independent and identically distributed, which suits strategies
    /// whose trades are mostly independent.
    Bootstrap,

    /// Fixed-size block bootstrap.
    ///
    /// Samples consecutive blocks of `block_size` trades (with circular
    /// wrap-around) and reassembles them in random order. Preserves short-range
    /// autocorrelation and regime structure better than IID shuffle. A good
    /// default block size is `sqrt(n_trades)`. More conservative than IID for
    /// trending strategies.
    #[non_exhaustive]
    BlockBootstrap {
        /// Number of consecutive trades per block.
        block_size: usize,
    },

    /// Stationary bootstrap with geometrically-distributed block lengths.
    ///
    /// Like `BlockBootstrap` but block length is drawn from
    /// Geometric(1 / mean_block_size) at each step. Less sensitive to the choice
    /// of block size than the fixed variant, so it is a good default when you are
    /// uncertain about the true autocorrelation length.
    #[non_exhaustive]
    StationaryBootstrap {
        /// Expected (average) number of trades per block.
        mean_block_size: usize,
    },

    /// Parametric simulation assuming normally-distributed trade returns.
    ///
    /// Fits N(μ, σ) to the observed trade returns and generates synthetic
    /// sequences by sampling from that distribution (Box-Muller transform).
    /// Useful when the observed trade count is very small and non-parametric
    /// resampling would produce near-identical sequences. Assumes normality,
    /// which may not hold in fat-tailed markets.
    Parametric,
}

impl MonteCarloMethod {
    /// Fixed-size block bootstrap over blocks of `block_size` trades.
    pub fn block_bootstrap(block_size: usize) -> Self {
        Self::BlockBootstrap { block_size }
    }

    /// Stationary bootstrap with blocks averaging `mean_block_size` trades.
    pub fn stationary_bootstrap(mean_block_size: usize) -> Self {
        Self::StationaryBootstrap { mean_block_size }
    }
}

// ── Configuration ─────────────────────────────────────────────────────────────

/// Configuration for Monte Carlo simulation.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonteCarloConfig {
    /// Number of reshuffled equity-curve simulations to run.
    ///
    /// Higher values give more stable percentile estimates but take longer.
    /// Default: `1000`.
    pub num_simulations: usize,

    /// Optional seed for the PRNG, enabling reproducible results.
    ///
    /// `None` (default) uses a fixed internal seed (`12345`). Provide an
    /// explicit seed when you need deterministic output across runs.
    pub seed: Option<u64>,

    /// Resampling method. Default: [`MonteCarloMethod::IidShuffle`].
    pub method: MonteCarloMethod,
}

impl Default for MonteCarloConfig {
    fn default() -> Self {
        Self {
            num_simulations: 1_000,
            seed: None,
            method: MonteCarloMethod::IidShuffle,
        }
    }
}

impl MonteCarloConfig {
    /// Create a new Monte Carlo configuration with default settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the number of simulations.
    pub fn num_simulations(mut self, n: usize) -> Self {
        self.num_simulations = n;
        self
    }

    /// Set a fixed PRNG seed for reproducible results.
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = Some(seed);
        self
    }

    /// Set the resampling method.
    pub fn method(mut self, method: MonteCarloMethod) -> Self {
        self.method = method;
        self
    }

    /// Run the Monte Carlo simulation against a completed backtest result.
    ///
    /// Takes each trade's P&L over the equity realised just before it exited
    /// (the initial capital plus the P&L of every trade that exited earlier),
    /// generates `num_simulations` synthetic sequences of those returns using
    /// the configured [`MonteCarloMethod`], compounds each into an equity path
    /// from the initial capital, and reports percentile statistics over all
    /// outcomes.
    ///
    /// If the result has fewer than 2 trades, or `num_simulations` is `0`,
    /// every percentile is derived from the single observed result.
    ///
    /// Use the percentile outputs as a *relative* stress-test tool rather than
    /// a precise probability statement about future performance.
    pub fn run(&self, result: &BacktestResult) -> MonteCarloResult {
        let initial_capital = result.initial_capital;
        let trade_returns = returns_on_equity(&result.trades, initial_capital);

        if trade_returns.len() < 2 || self.num_simulations == 0 {
            // Not enough trades to reshuffle: return degenerate result
            let obs_return = result.metrics.total_return;
            let obs_dd = result.metrics.max_drawdown;
            let obs_sharpe = result.metrics.sharpe_ratio;
            let obs_pf = result.metrics.profit_factor;
            return MonteCarloResult {
                num_simulations: self.num_simulations,
                method: self.method.clone(),
                total_return_dist: PercentileStats::constant(obs_return),
                max_drawdown: PercentileStats::constant(obs_dd),
                sharpe_ratio: PercentileStats::constant(obs_sharpe),
                profit_factor: PercentileStats::constant(obs_pf),
                undefined_sharpe_paths: 0,
                undefined_profit_factor_paths: 0,
            };
        }

        let seed = self.seed.unwrap_or(12345);
        let mut rng = Xorshift64::new(seed);

        let years = result.years_spanned();
        let periods_per_year = if years > 0.0 {
            trade_returns.len() as f64 / years
        } else {
            trade_returns.len().max(1) as f64
        };

        let mut sim_returns: Vec<f64> = Vec::with_capacity(self.num_simulations);
        let mut sim_drawdowns: Vec<f64> = Vec::with_capacity(self.num_simulations);
        let mut sim_sharpes: Vec<f64> = Vec::with_capacity(self.num_simulations);
        let mut sim_pfs: Vec<f64> = Vec::with_capacity(self.num_simulations);

        // Single allocation reused across all simulations.
        let mut sim_buf: Vec<f64> = vec![0.0; trade_returns.len()];

        for _ in 0..self.num_simulations {
            match &self.method {
                MonteCarloMethod::IidShuffle => {
                    sim_buf.copy_from_slice(&trade_returns);
                    fisher_yates_shuffle(&mut sim_buf, &mut rng);
                }
                MonteCarloMethod::Bootstrap => {
                    iid_bootstrap_into(&trade_returns, &mut rng, &mut sim_buf);
                }
                MonteCarloMethod::BlockBootstrap { block_size } => {
                    block_bootstrap_into(&trade_returns, *block_size, &mut rng, &mut sim_buf);
                }
                MonteCarloMethod::StationaryBootstrap { mean_block_size } => {
                    stationary_bootstrap_into(
                        &trade_returns,
                        *mean_block_size,
                        &mut rng,
                        &mut sim_buf,
                    );
                }
                MonteCarloMethod::Parametric => {
                    parametric_sample_into(&trade_returns, &mut rng, &mut sim_buf);
                }
            }

            // Single-pass: equity curve, drawdown, Sharpe (Welford), profit factor, no allocation.
            let (total_return, max_dd, sharpe, pf) =
                run_simulation(&sim_buf, initial_capital, periods_per_year);

            sim_returns.push(total_return);
            sim_drawdowns.push(max_dd);
            sim_sharpes.extend(sharpe);
            sim_pfs.extend(pf);
        }

        MonteCarloResult {
            num_simulations: self.num_simulations,
            method: self.method.clone(),
            total_return_dist: PercentileStats::from_sorted(&mut sim_returns),
            max_drawdown: PercentileStats::from_sorted(&mut sim_drawdowns),
            undefined_sharpe_paths: self.num_simulations - sim_sharpes.len(),
            undefined_profit_factor_paths: self.num_simulations - sim_pfs.len(),
            sharpe_ratio: PercentileStats::from_defined(&mut sim_sharpes),
            profit_factor: PercentileStats::from_defined(&mut sim_pfs),
        }
    }
}

// ── Output types ──────────────────────────────────────────────────────────────

/// Percentile summary over the Monte Carlo simulations for a single metric.
///
/// `T` is `Option<f64>` for a metric that can be unbounded, with `None` where
/// the percentile or mean is unbounded.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PercentileStats<T = f64> {
    /// 5th percentile: the adverse tail of a return, Sharpe or profit factor,
    /// and the mildest drawdowns
    pub p5: T,
    /// 25th percentile (lower quartile)
    pub p25: T,
    /// 50th percentile (median)
    pub p50: T,
    /// 75th percentile (upper quartile)
    pub p75: T,
    /// 95th percentile: the favourable tail of a return, Sharpe or profit
    /// factor, and the deepest drawdowns
    pub p95: T,
    /// Mean across all simulations
    pub mean: T,
}

impl<T: Copy> PercentileStats<T> {
    fn constant(v: T) -> Self {
        Self {
            p5: v,
            p25: v,
            p50: v,
            p75: v,
            p95: v,
            mean: v,
        }
    }

    pub(crate) fn map<U>(self, f: impl Fn(T) -> U) -> PercentileStats<U> {
        PercentileStats {
            p5: f(self.p5),
            p25: f(self.p25),
            p50: f(self.p50),
            p75: f(self.p75),
            p95: f(self.p95),
            mean: f(self.mean),
        }
    }
}

impl PercentileStats<Option<f64>> {
    /// Percentile stats over the defined paths, `None` where a value is
    /// unbounded or no path is defined.
    fn from_defined(values: &mut [f64]) -> Self {
        if values.is_empty() {
            return Self::constant(None);
        }
        PercentileStats::from_sorted(values).map(|v| v.is_finite().then_some(v))
    }
}

impl PercentileStats {
    /// Compute percentile stats from a slice (sorts in place for efficiency).
    fn from_sorted(values: &mut [f64]) -> Self {
        values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = values.len();

        let percentile = |p: f64| {
            let idx = ((p / 100.0) * (n - 1) as f64).round() as usize;
            values[idx.min(n - 1)]
        };

        let mean = values.iter().sum::<f64>() / n as f64;

        Self {
            p5: percentile(5.0),
            p25: percentile(25.0),
            p50: percentile(50.0),
            p75: percentile(75.0),
            p95: percentile(95.0),
            mean,
        }
    }
}

/// Results of the Monte Carlo simulation.
///
/// Each field gives the distribution of that metric across all simulations.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonteCarloResult {
    /// Number of simulations that were run
    pub num_simulations: usize,

    /// Resampling method used to generate the simulations
    pub method: MonteCarloMethod,

    /// Distribution of total return as a fraction (`0.05` means +5%) across
    /// simulations. Constant under [`MonteCarloMethod::IidShuffle`].
    pub total_return_dist: PercentileStats,

    /// Distribution of maximum drawdown (0.0 to 1.0) across simulations,
    /// measured on equity after each trade. `p95` is the adverse tail.
    pub max_drawdown: PercentileStats,

    /// Distribution of Sharpe ratio across simulations.
    ///
    /// Interpretation note: this Sharpe is computed from inter-trade returns
    /// (one data point per trade), not from bar-by-bar returns as in
    /// [`PerformanceMetrics::sharpe_ratio`]. Annualisation uses the square
    /// root of the trade count per calendar year of the backtest, which
    /// assumes evenly spaced trades. Use this field to *rank
    /// simulations against each other*, not to compare against the
    /// `PerformanceMetrics` value.
    ///
    /// A simulation whose trade returns have zero deviation and a positive
    /// mean has an unbounded Sharpe, which sorts above every finite one, and
    /// a negative mean sorts below. A zero mean leaves it undefined: that path
    /// is left out and counted in `undefined_sharpe_paths`.
    ///
    /// [`PerformanceMetrics::sharpe_ratio`]: super::result::PerformanceMetrics::sharpe_ratio
    pub sharpe_ratio: PercentileStats<Option<f64>>,

    /// Distribution of profit factor across simulations: gross profit over
    /// gross loss in currency, each trade's P&L being its return times the
    /// simulated equity before it. A simulation with no losing trade has an
    /// unbounded profit factor, which sorts above every finite one. A simulation with neither a gain nor a loss leaves it
    /// undefined: that path is left out and counted in
    /// `undefined_profit_factor_paths`.
    pub profit_factor: PercentileStats<Option<f64>>,

    /// Simulations left out of `sharpe_ratio` because their Sharpe is
    /// undefined. Every value is `None` when this equals a nonzero
    /// `num_simulations`. Zero when no simulation ran (fewer than 2 trades or
    /// `num_simulations` of `0`), where every value is the observed Sharpe.
    #[serde(default)]
    pub undefined_sharpe_paths: usize,

    /// Simulations left out of `profit_factor` because their profit factor
    /// is undefined. Every value is `None` when this equals a nonzero
    /// `num_simulations`. Zero when no simulation ran (fewer than 2 trades or
    /// `num_simulations` of `0`), where every value is the observed profit
    /// factor.
    #[serde(default)]
    pub undefined_profit_factor_paths: usize,
}

// ── PRNG: xorshift64 ──────────────────────────────────────────────────────────

/// Minimal xorshift64 PRNG: avoids adding a `rand` dependency.
///
/// `pub(crate)` so that other backtesting submodules (e.g. `bayesian_search`)
/// can reuse the same PRNG without duplicating the implementation.
pub(crate) struct Xorshift64 {
    state: u64,
}

impl Xorshift64 {
    pub(crate) fn new(seed: u64) -> Self {
        // Ensure state is never zero (xorshift requirement)
        Self {
            state: if seed == 0 { 1 } else { seed },
        }
    }

    /// Generate the next pseudo-random u64.
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// Generate a random `usize` in `[0, n)`.
    ///
    /// Uses rejection sampling to eliminate modulo bias: otherwise the lower
    /// values of `[0, n)` would be slightly more probable when `n` is not a
    /// power of two (since `u64::MAX` is not evenly divisible by arbitrary `n`).
    pub(crate) fn next_usize(&mut self, n: usize) -> usize {
        let n64 = n as u64;
        // The largest multiple of n64 that fits in u64; values in [threshold, u64::MAX]
        // are rejected to ensure uniform distribution.
        let threshold = u64::MAX - (u64::MAX % n64);
        loop {
            let x = self.next();
            if x < threshold {
                return (x % n64) as usize;
            }
        }
    }

    /// Generate a uniform `f64` in `(0, 1]` using 53-bit precision.
    ///
    /// Returns a value strictly greater than zero, making it safe for use as
    /// the argument to `f64::ln()` in Box-Muller transforms.
    pub(crate) fn next_f64_positive(&mut self) -> f64 {
        // Take the top 53 bits (full double mantissa precision), add 1 to shift
        // from [0, 2^53) to [1, 2^53], then scale to (0, 1].
        ((self.next() >> 11) + 1) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}

// ── Sampling helpers ──────────────────────────────────────────────────────────

/// Fisher-Yates in-place shuffle using the provided RNG.
fn fisher_yates_shuffle(slice: &mut [f64], rng: &mut Xorshift64) {
    for i in (1..slice.len()).rev() {
        let j = rng.next_usize(i + 1);
        slice.swap(i, j);
    }
}

/// IID bootstrap sampler: fills `out` with draws from `trades`, with replacement.
fn iid_bootstrap_into(trades: &[f64], rng: &mut Xorshift64, out: &mut [f64]) {
    for slot in out.iter_mut() {
        *slot = trades[rng.next_usize(trades.len())];
    }
}

/// Block bootstrap sampler: fixed block size, circular wrap-around.
///
/// Draws random starting positions and copies `block_size` consecutive
/// elements (wrapping around the end), filling `out` to exactly its length.
fn block_bootstrap_into(trades: &[f64], block_size: usize, rng: &mut Xorshift64, out: &mut [f64]) {
    let n = trades.len();
    let block_size = block_size.max(1);
    let mut filled = 0;
    while filled < n {
        let start = rng.next_usize(n);
        let take = block_size.min(n - filled);
        for i in 0..take {
            out[filled + i] = trades[(start + i) % n];
        }
        filled += take;
    }
}

/// Stationary bootstrap sampler: geometrically-distributed block lengths.
///
/// At each position, continues the current block with probability
/// `(mean_block_size - 1) / mean_block_size`, or jumps to a new random start
/// with probability `1 / mean_block_size`. Implemented without floating-point
/// division by testing `rng.next_usize(mean_block_size) == 0`.
fn stationary_bootstrap_into(
    trades: &[f64],
    mean_block_size: usize,
    rng: &mut Xorshift64,
    out: &mut [f64],
) {
    let n = trades.len();
    let mean_block_size = mean_block_size.max(1);
    let mut pos = rng.next_usize(n);
    for slot in out.iter_mut() {
        *slot = trades[pos % n];
        if rng.next_usize(mean_block_size) == 0 {
            // Start a new block at a random position.
            pos = rng.next_usize(n);
        } else {
            pos += 1;
        }
    }
}

/// Parametric sampler: draws from N(μ, σ) fitted to `trades`.
///
/// Uses the Box-Muller transform to convert pairs of uniform draws into
/// standard-normal samples, then shifts and scales by the empirical mean and
/// standard deviation. When fewer than 2 trades exist (σ undefined), all
/// samples are set to the empirical mean.
fn parametric_sample_into(trades: &[f64], rng: &mut Xorshift64, out: &mut [f64]) {
    let n = trades.len();
    let mean = trades.iter().sum::<f64>() / n as f64;
    let variance = if n > 1 {
        trades.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n as f64 - 1.0)
    } else {
        0.0
    };
    let std_dev = variance.sqrt();

    // Nothing to sample if variance is zero.
    if std_dev == 0.0 {
        out.iter_mut().for_each(|v| *v = mean);
        return;
    }

    let mut i = 0;
    while i < n {
        // Box-Muller: two uniform (0,1] draws → two independent standard-normal samples.
        let u1 = rng.next_f64_positive();
        let u2 = rng.next_f64_positive();
        let mag = (-2.0 * u1.ln()).sqrt();
        let angle = std::f64::consts::TAU * u2;
        let z0 = mag * angle.cos();
        let z1 = mag * angle.sin();

        out[i] = (mean + std_dev * z0).max(-1.0);
        if i + 1 < n {
            out[i + 1] = (mean + std_dev * z1).max(-1.0);
        }
        i += 2;
    }
}

// ── Equity-curve helpers ──────────────────────────────────────────────────────

/// Each trade's P&L as a fraction of the equity realised just before it
/// exited: `initial_capital` plus the P&L of every trade that exited earlier,
/// ties by list position. Compounding these returns in exit order lands on the
/// final realised equity however the trades overlapped. A trade cannot lose
/// more than that equity, and one closed with no equity left has no return and
/// is left out.
fn returns_on_equity(trades: &[Trade], initial_capital: f64) -> Vec<f64> {
    if !trades.is_sorted_by_key(|t| t.exit_timestamp) {
        let mut in_exit_order = trades.to_vec();
        in_exit_order.sort_by_key(|t| t.exit_timestamp);
        return returns_on_equity(&in_exit_order, initial_capital);
    }
    let mut out = Vec::with_capacity(trades.len());
    let mut equity = initial_capital;
    for t in trades {
        if equity > 0.0 {
            out.push((t.pnl / equity).max(-1.0));
        }
        equity += t.pnl;
    }
    out
}

/// Single-pass simulation: computes total return, max drawdown, Sharpe ratio, and profit factor
/// from a shuffled trade-return sequence without any heap allocations.
///
/// Replaces the four separate passes (build_equity_curve → compute_max_drawdown →
/// compute_sharpe → compute_profit_factor) with one loop using Welford's online
/// mean/variance algorithm for the Sharpe computation. Returns are at least
/// `-1`, so a path that reaches zero equity stays there.
fn run_simulation(
    trade_returns: &[f64],
    initial_capital: f64,
    periods_per_year: f64,
) -> (f64, f64, Option<f64>, Option<f64>) {
    let mut equity = initial_capital;
    let mut peak = initial_capital;
    let mut max_dd = 0.0f64;
    // Welford's online mean/variance for inter-trade returns (used for Sharpe).
    let mut w_count = 0usize;
    let mut w_mean = 0.0f64;
    let mut w_m2 = 0.0f64;
    // Profit factor accumulators.
    let mut gross_profit = 0.0f64;
    let mut gross_loss = 0.0f64;

    let mut prev_equity = initial_capital;
    for &ret in trade_returns {
        let pnl = equity * ret;
        equity += pnl;

        // Drawdown
        if equity > peak {
            peak = equity;
        }
        if peak > 0.0 {
            let dd = (peak - equity) / peak;
            if dd > max_dd {
                max_dd = dd;
            }
        }

        // Inter-trade return for Sharpe (Welford update, no Vec needed)
        let bar_ret = if prev_equity > 0.0 {
            (equity - prev_equity) / prev_equity
        } else {
            0.0
        };
        prev_equity = equity;
        w_count += 1;
        let delta = bar_ret - w_mean;
        w_mean += delta / w_count as f64;
        w_m2 += delta * (bar_ret - w_mean);

        if pnl > 0.0 {
            gross_profit += pnl;
        } else if pnl < 0.0 {
            gross_loss -= pnl;
        }
    }

    let total_return = (equity / initial_capital) - 1.0;

    let sharpe = (w_count >= 2)
        .then(|| w_m2 / (w_count - 1) as f64)
        .and_then(|variance| {
            let std_dev = variance.sqrt();
            if std_dev > 0.0 {
                Some((w_mean / std_dev) * periods_per_year.sqrt())
            } else {
                (w_mean != 0.0).then(|| f64::INFINITY.copysign(w_mean))
            }
        });

    let pf = if gross_loss > 0.0 {
        Some(gross_profit / gross_loss)
    } else {
        (gross_profit > 0.0).then_some(f64::INFINITY)
    };

    (total_return, max_dd, sharpe, pf)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_serializes_snake_case_and_round_trips() {
        for (method, json) in [
            (
                MonteCarloMethod::IidShuffle,
                serde_json::json!({"type": "iid_shuffle"}),
            ),
            (
                MonteCarloMethod::BlockBootstrap { block_size: 3 },
                serde_json::json!({"type": "block_bootstrap", "blockSize": 3}),
            ),
            (
                MonteCarloMethod::StationaryBootstrap { mean_block_size: 4 },
                serde_json::json!({"type": "stationary_bootstrap", "meanBlockSize": 4}),
            ),
            (
                MonteCarloMethod::Parametric,
                serde_json::json!({"type": "parametric"}),
            ),
            (
                MonteCarloMethod::Bootstrap,
                serde_json::json!({"type": "bootstrap"}),
            ),
        ] {
            assert_eq!(serde_json::to_value(&method).unwrap(), json);
            let back: MonteCarloMethod = serde_json::from_value(json).unwrap();
            assert_eq!(format!("{back:?}"), format!("{method:?}"));
        }
    }
    use crate::result::{BacktestResult, EquityPoint, PerformanceMetrics};
    use crate::signal::Signal;
    use crate::{BacktestConfig, PositionSide, Trade};

    fn make_signal() -> Signal {
        Signal::long(0, 100.0)
    }

    fn make_trade(entry: f64, exit: f64, qty: f64) -> Trade {
        Trade {
            side: PositionSide::Long,
            entry_timestamp: 0,
            exit_timestamp: 86400,
            entry_price: entry,
            exit_price: exit,
            quantity: qty,
            entry_quantity: qty,
            commission: 0.0,
            transaction_tax: 0.0,
            pnl: (exit - entry) * qty,
            net_return: (exit / entry) - 1.0,
            dividend_income: 0.0,
            unreinvested_dividends: 0.0,
            financing_cost: 0.0,
            tags: Vec::new(),
            is_partial: false,
            scale_sequence: 0,
            entry_signal: make_signal(),
            exit_signal: Signal::exit(86400, exit),
        }
    }

    fn make_equity_point(ts: i64, equity: f64) -> EquityPoint {
        EquityPoint {
            timestamp: ts,
            equity,
            drawdown: 0.0,
        }
    }

    fn minimal_result(trades: Vec<Trade>) -> BacktestResult {
        let n_candles = 252;
        let equity_curve: Vec<EquityPoint> = (0..n_candles)
            .map(|i| make_equity_point(i as i64, 10_000.0))
            .collect();

        BacktestResult {
            symbol: "TEST".into(),
            strategy_name: "test".into(),
            config: BacktestConfig::default(),
            start_timestamp: 0,
            end_timestamp: n_candles as i64,
            initial_capital: 10_000.0,
            final_equity: 10_000.0,
            metrics: PerformanceMetrics::calculate(
                &trades,
                &equity_curve,
                10_000.0,
                0,
                0,
                0.0,
                252.0,
            ),
            trades,
            equity_curve,
            signals: vec![],
            open_position: None,
            benchmark: None,
            diagnostics: vec![],
            max_leverage_used: 0.0,
        }
    }

    /// `n` wins of 1% each on 10,000 compounded, so every trade return is equal.
    fn compounding_wins(n: i32) -> Vec<Trade> {
        (0..n)
            .map(|i| make_trade(100.0, 110.0, 10.0 * 1.01_f64.powi(i)))
            .collect()
    }

    fn mixed_trades() -> Vec<Trade> {
        vec![
            make_trade(100.0, 110.0, 10.0),
            make_trade(100.0, 90.0, 10.0),
            make_trade(100.0, 115.0, 10.0),
            make_trade(100.0, 95.0, 10.0),
        ]
    }

    // ── IidShuffle ──────────────────────────────────────────────────────────

    #[test]
    fn test_reproducible_with_seed() {
        let result = minimal_result(mixed_trades());
        let config = MonteCarloConfig::default().seed(42);
        let mc1 = config.run(&result);
        let mc2 = config.run(&result);

        assert!((mc1.total_return_dist.p50 - mc2.total_return_dist.p50).abs() < f64::EPSILON);
        assert!((mc1.max_drawdown.p50 - mc2.max_drawdown.p50).abs() < f64::EPSILON);
    }

    #[test]
    fn test_percentile_ordering() {
        let trades = vec![
            make_trade(100.0, 120.0, 10.0),
            make_trade(100.0, 80.0, 10.0),
            make_trade(100.0, 130.0, 10.0),
            make_trade(100.0, 75.0, 10.0),
            make_trade(100.0, 110.0, 10.0),
        ];
        let result = minimal_result(trades);
        let mc = MonteCarloConfig::default()
            .num_simulations(500)
            .seed(1)
            .run(&result);

        assert!(mc.total_return_dist.p5 <= mc.total_return_dist.p25);
        assert!(mc.total_return_dist.p25 <= mc.total_return_dist.p50);
        assert!(mc.total_return_dist.p50 <= mc.total_return_dist.p75);
        assert!(mc.total_return_dist.p75 <= mc.total_return_dist.p95);
        assert!(mc.max_drawdown.p5 <= mc.max_drawdown.p95);
    }

    #[test]
    fn test_degenerate_single_trade() {
        let result = minimal_result(vec![make_trade(100.0, 110.0, 10.0)]);
        let mc = MonteCarloConfig::default().run(&result);

        // With only 1 trade there's nothing to resample. All percentiles equal observed
        assert_eq!(mc.total_return_dist.p5, mc.total_return_dist.p50);
        assert_eq!(mc.total_return_dist.p50, mc.total_return_dist.p95);
    }

    #[test]
    fn test_all_winning_trades_tight_distribution() {
        let trades: Vec<Trade> = (0..20).map(|_| make_trade(100.0, 110.0, 10.0)).collect();
        let result = minimal_result(trades);
        let mc = MonteCarloConfig::default().seed(99).run(&result);

        let spread = mc.total_return_dist.p95 - mc.total_return_dist.p5;
        assert!(
            spread < 1e-6,
            "expected tight spread for identical trades, got {spread}"
        );
    }

    #[test]
    fn shuffle_keeps_the_total_return_and_bootstrap_varies_it() {
        let result = minimal_result(mixed_trades());
        // +100, -100, +150, -50 realised on 10,000.
        let observed = 0.01;

        let shuffled = MonteCarloConfig::default().seed(7).run(&result);
        assert!((shuffled.total_return_dist.p5 - observed).abs() < 1e-12);
        assert!((shuffled.total_return_dist.p95 - observed).abs() < 1e-12);

        let bootstrapped = MonteCarloConfig::default()
            .seed(7)
            .method(MonteCarloMethod::Bootstrap)
            .run(&result);
        assert!(bootstrapped.total_return_dist.p5 < observed);
        assert!(bootstrapped.total_return_dist.p95 > observed);
    }

    #[test]
    fn test_zero_simulations_returns_trivial_stats() {
        let result = minimal_result(mixed_trades());
        let mc = MonteCarloConfig::default().num_simulations(0).run(&result);

        assert_eq!(mc.num_simulations, 0);
        assert_eq!(mc.total_return_dist.p5, mc.total_return_dist.p50);
        assert_eq!(mc.total_return_dist.p50, mc.total_return_dist.p95);
        assert_eq!(mc.total_return_dist.p50, result.metrics.total_return);
    }

    // ── BlockBootstrap ──────────────────────────────────────────────────────

    #[test]
    fn test_block_bootstrap_percentile_ordering() {
        let trades = vec![
            make_trade(100.0, 120.0, 10.0),
            make_trade(100.0, 80.0, 10.0),
            make_trade(100.0, 130.0, 10.0),
            make_trade(100.0, 75.0, 10.0),
            make_trade(100.0, 110.0, 10.0),
            make_trade(100.0, 95.0, 10.0),
        ];
        let result = minimal_result(trades);
        let mc = MonteCarloConfig::default()
            .method(MonteCarloMethod::BlockBootstrap { block_size: 2 })
            .num_simulations(500)
            .seed(7)
            .run(&result);

        assert!(mc.total_return_dist.p5 <= mc.total_return_dist.p50);
        assert!(mc.total_return_dist.p50 <= mc.total_return_dist.p95);
    }

    #[test]
    fn test_block_bootstrap_reproducible() {
        let result = minimal_result(mixed_trades());
        let config = MonteCarloConfig::default()
            .method(MonteCarloMethod::BlockBootstrap { block_size: 2 })
            .seed(13);
        let mc1 = config.run(&result);
        let mc2 = config.run(&result);

        assert!((mc1.total_return_dist.p50 - mc2.total_return_dist.p50).abs() < f64::EPSILON);
    }

    #[test]
    fn test_block_bootstrap_block_size_one_matches_iid_distribution() {
        // block_size=1 is equivalent to IID shuffle in terms of return distribution
        // (same set of individual values, different orderings). Both should give
        // the same set of possible total returns.
        let result = minimal_result(compounding_wins(10));

        let iid = MonteCarloConfig::default().seed(1).run(&result);
        let bb = MonteCarloConfig::default()
            .method(MonteCarloMethod::BlockBootstrap { block_size: 1 })
            .seed(1)
            .run(&result);

        // All identical trades → both should give the same tight distribution
        let iid_spread = iid.total_return_dist.p95 - iid.total_return_dist.p5;
        let bb_spread = bb.total_return_dist.p95 - bb.total_return_dist.p5;
        assert!(iid_spread < 1e-6, "iid spread {iid_spread}");
        assert!(bb_spread < 1e-6, "bb spread {bb_spread}");
    }

    // ── StationaryBootstrap ─────────────────────────────────────────────────

    #[test]
    fn test_stationary_bootstrap_percentile_ordering() {
        let trades = vec![
            make_trade(100.0, 120.0, 10.0),
            make_trade(100.0, 80.0, 10.0),
            make_trade(100.0, 130.0, 10.0),
            make_trade(100.0, 75.0, 10.0),
            make_trade(100.0, 110.0, 10.0),
            make_trade(100.0, 95.0, 10.0),
        ];
        let result = minimal_result(trades);
        let mc = MonteCarloConfig::default()
            .method(MonteCarloMethod::StationaryBootstrap { mean_block_size: 2 })
            .num_simulations(500)
            .seed(5)
            .run(&result);

        assert!(mc.total_return_dist.p5 <= mc.total_return_dist.p50);
        assert!(mc.total_return_dist.p50 <= mc.total_return_dist.p95);
    }

    #[test]
    fn test_stationary_bootstrap_reproducible() {
        let result = minimal_result(mixed_trades());
        let config = MonteCarloConfig::default()
            .method(MonteCarloMethod::StationaryBootstrap { mean_block_size: 2 })
            .seed(77);
        let mc1 = config.run(&result);
        let mc2 = config.run(&result);

        assert!((mc1.total_return_dist.p50 - mc2.total_return_dist.p50).abs() < f64::EPSILON);
    }

    // ── Parametric ──────────────────────────────────────────────────────────

    #[test]
    fn test_parametric_percentile_ordering() {
        let trades = vec![
            make_trade(100.0, 120.0, 10.0),
            make_trade(100.0, 80.0, 10.0),
            make_trade(100.0, 130.0, 10.0),
            make_trade(100.0, 75.0, 10.0),
            make_trade(100.0, 110.0, 10.0),
        ];
        let result = minimal_result(trades);
        let mc = MonteCarloConfig::default()
            .method(MonteCarloMethod::Parametric)
            .num_simulations(1000)
            .seed(3)
            .run(&result);

        assert!(mc.total_return_dist.p5 <= mc.total_return_dist.p25);
        assert!(mc.total_return_dist.p25 <= mc.total_return_dist.p50);
        assert!(mc.total_return_dist.p50 <= mc.total_return_dist.p75);
        assert!(mc.total_return_dist.p75 <= mc.total_return_dist.p95);
    }

    #[test]
    fn test_parametric_reproducible() {
        let result = minimal_result(mixed_trades());
        let config = MonteCarloConfig::default()
            .method(MonteCarloMethod::Parametric)
            .seed(99);
        let mc1 = config.run(&result);
        let mc2 = config.run(&result);

        assert!((mc1.total_return_dist.p50 - mc2.total_return_dist.p50).abs() < f64::EPSILON);
    }

    #[test]
    fn test_parametric_identical_trades_tight_distribution() {
        // σ = 0 → all samples are the mean → tight distribution
        let result = minimal_result(compounding_wins(10));
        let mc = MonteCarloConfig::default()
            .method(MonteCarloMethod::Parametric)
            .seed(1)
            .run(&result);

        let spread = mc.total_return_dist.p95 - mc.total_return_dist.p5;
        assert!(
            spread < 1e-6,
            "expected tight spread for zero-variance trades, got {spread}"
        );
    }

    // ── PRNG ────────────────────────────────────────────────────────────────

    #[test]
    fn test_xorshift_never_zero() {
        let mut rng = Xorshift64::new(0); // seed 0 → should become 1 internally
        for _ in 0..1000 {
            assert_ne!(rng.next(), 0);
        }
    }

    #[test]
    fn test_next_f64_positive_in_range() {
        let mut rng = Xorshift64::new(42);
        for _ in 0..10_000 {
            let v = rng.next_f64_positive();
            assert!(v > 0.0 && v <= 1.0, "out of range: {v}");
        }
    }

    // ── Helpers ─────────────────────────────────────────────────────────────

    #[test]
    fn test_profit_factor_all_wins_is_f64_max() {
        let (_, _, _, pf) = run_simulation(&[0.01, 0.02, 0.03], 10_000.0, 252.0);
        assert_eq!(pf, Some(f64::INFINITY));
    }

    #[test]
    fn constant_positive_returns_have_unbounded_sharpe() {
        let (_, _, sharpe, _) = run_simulation(&[1.0, 1.0, 1.0], 10_000.0, 252.0);
        assert_eq!(sharpe, Some(f64::INFINITY));
        let sharpe = sharpe.unwrap();
        assert_eq!(
            PercentileStats::from_defined(&mut [sharpe, sharpe]).p50,
            None
        );
    }

    #[test]
    fn sharpe_annualises_by_trades_per_calendar_year() {
        // Four trades over two calendar years: two per year.
        let mut result = minimal_result(mixed_trades());
        result.equity_curve = vec![
            make_equity_point(0, 10_000.0),
            make_equity_point(2 * 31_557_600, 10_000.0),
        ];
        let mc = MonteCarloConfig::default().num_simulations(5).run(&result);

        let returns = [
            100.0 / 10_000.0,
            -100.0 / 10_100.0,
            150.0 / 10_000.0,
            -50.0 / 10_150.0,
        ];
        let mean = returns.iter().sum::<f64>() / 4.0;
        let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / 3.0;
        let expected = mean / variance.sqrt() * 2.0_f64.sqrt();
        assert!((mc.sharpe_ratio.p50.unwrap() - expected).abs() < 1e-9);
    }

    #[test]
    fn flat_trades_leave_every_path_out_of_sharpe_and_profit_factor() {
        let result = minimal_result(vec![make_trade(100.0, 100.0, 10.0); 3]);
        let mc = MonteCarloConfig::default()
            .num_simulations(20)
            .method(MonteCarloMethod::Bootstrap)
            .run(&result);

        assert_eq!(mc.undefined_sharpe_paths, 20);
        assert_eq!(mc.undefined_profit_factor_paths, 20);
        assert_eq!(mc.sharpe_ratio.p50, None);
        assert_eq!(mc.profit_factor.mean, None);
    }

    #[test]
    fn trades_move_equity_by_their_pnl_over_equity_at_entry() {
        let levered_win = Trade {
            entry_timestamp: 0,
            exit_timestamp: 10,
            ..make_trade(100.0, 105.0, 200.0)
        };
        let levered_loss = Trade {
            entry_timestamp: 20,
            exit_timestamp: 30,
            ..make_trade(100.0, 97.5, 220.0)
        };
        let result = minimal_result(vec![levered_win, levered_loss]);

        let mc = MonteCarloConfig::default().seed(3).run(&result);

        // +1,000 on 10,000, then -550 on 11,000: +10% and -5% in either order.
        assert!((mc.total_return_dist.p50 - 0.045).abs() < 1e-12);
        assert!((mc.max_drawdown.p50 - 0.05).abs() < 1e-12);
    }

    #[test]
    fn a_shuffle_reproduces_the_observed_return_with_a_same_bar_trade() {
        let at = |entry_timestamp, exit_timestamp, trade: Trade| Trade {
            entry_timestamp,
            exit_timestamp,
            ..trade
        };
        let result = minimal_result(vec![
            at(0, 10, make_trade(100.0, 110.0, 100.0)),
            at(10, 10, make_trade(100.0, 90.0, 100.0)),
            at(10, 20, make_trade(100.0, 105.0, 100.0)),
        ]);

        let mc = MonteCarloConfig::default().seed(5).run(&result);

        // +1,000 on 10,000, -1,000 on 11,000, +500 on 10,000.
        assert!((mc.total_return_dist.p5 - 0.05).abs() < 1e-12);
        assert!((mc.total_return_dist.p95 - 0.05).abs() < 1e-12);
    }

    #[test]
    fn a_shuffle_reproduces_the_observed_return_of_overlapping_trades() {
        let result = minimal_result(vec![
            make_trade(100.0, 105.0, 100.0),
            make_trade(100.0, 105.0, 100.0),
        ]);

        let mc = MonteCarloConfig::default().seed(5).run(&result);

        // +500 on 10,000, then +500 on 10,500: 10,000 to 11,000.
        assert!((mc.total_return_dist.p5 - 0.10).abs() < 1e-12);
        assert!((mc.total_return_dist.p95 - 0.10).abs() < 1e-12);
    }

    #[test]
    fn a_path_ends_when_simulated_equity_is_gone() {
        let wipeout = make_trade(100.0, 0.0, 150.0);
        let returns = returns_on_equity(std::slice::from_ref(&wipeout), 10_000.0);
        assert_eq!(returns, vec![-1.0]);

        let (total_return, max_dd, _, _) = run_simulation(&[-1.0, 0.5], 10_000.0, 252.0);
        assert_eq!(total_return, -1.0);
        assert_eq!(max_dd, 1.0);
    }

    #[test]
    fn a_trade_after_equity_is_gone_has_no_return() {
        let at = |entry_timestamp, exit_timestamp, trade: Trade| Trade {
            entry_timestamp,
            exit_timestamp,
            ..trade
        };
        let trades = [
            at(0, 10, make_trade(100.0, 0.0, 100.0)),
            at(20, 30, make_trade(100.0, 101.0, 100.0)),
        ];

        assert_eq!(returns_on_equity(&trades, 10_000.0), vec![-1.0]);
    }

    #[test]
    fn profit_factor_sums_simulated_currency_pnl() {
        let (_, _, _, pf) = run_simulation(&[0.10, -0.05], 10_000.0, 252.0);
        assert!((pf.unwrap() - 1_000.0 / 550.0).abs() < 1e-12);
    }

    #[test]
    fn test_result_carries_method() {
        let result = minimal_result(mixed_trades());
        let mc = MonteCarloConfig::default()
            .method(MonteCarloMethod::BlockBootstrap { block_size: 3 })
            .run(&result);
        assert!(matches!(
            mc.method,
            MonteCarloMethod::BlockBootstrap { block_size: 3 }
        ));
    }
}
