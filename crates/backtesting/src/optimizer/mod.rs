//! Parameter optimisation for backtesting strategies.
//!
//! Two optimisers are available, both returning the same [`OptimizationReport`]
//! so they are drop-in interchangeable:
//!
//! | Optimiser | Evaluations | When to use |
//! |-----------|-------------|-------------|
//! | [`GridSearch`] | O(nᵏ), all combinations | ≤ 3 parameters, small step counts |
//! | [`BayesianSearch`] | configurable (default 100) | 4+ parameters or continuous float ranges |
//!
//! [`WalkForwardConfig`] optimises each in-sample window with a [`GridSearch`].
//!
//! [`WalkForwardConfig`]: super::walk_forward::WalkForwardConfig

mod bayesian;
mod grid;
mod pareto;

pub use bayesian::BayesianSearch;
pub use grid::GridSearch;
pub use pareto::{ObjectiveScore, ParetoPoint, ParetoReport};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::result::BacktestResult;

// ── Parameter types ───────────────────────────────────────────────────────────

/// A single parameter value: either an integer period or a float multiplier.
///
/// Serialized untagged, so a whole-number float written as `5` by another
/// producer reads as `Int(5)`. Compare through [`as_float`](Self::as_float)
/// rather than matching on the variant.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParamValue {
    /// Integer parameter (e.g. a period length)
    Int(i64),
    /// Floating-point parameter (e.g. a multiplier or rate)
    Float(f64),
}

impl ParamValue {
    /// Return the value as `i64`, truncating floats.
    pub fn as_int(&self) -> i64 {
        match self {
            ParamValue::Int(v) => *v,
            ParamValue::Float(v) => *v as i64,
        }
    }

    /// Return the value as `f64`.
    pub fn as_float(&self) -> f64 {
        match self {
            ParamValue::Int(v) => *v as f64,
            ParamValue::Float(v) => *v,
        }
    }
}

impl std::fmt::Display for ParamValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParamValue::Int(v) => write!(f, "{v}"),
            ParamValue::Float(v) => write!(f, "{v:.4}"),
        }
    }
}

// ── Parameter ranges ──────────────────────────────────────────────────────────

/// Defines the search space for a single strategy parameter.
///
/// | Constructor | Compatible with | Typical use |
/// |-------------|-----------------|-------------|
/// | [`int_range(start, end, step)`] | GridSearch + BayesianSearch | Integer period with explicit grid step |
/// | [`float_range(start, end, step)`] | GridSearch + BayesianSearch | Float multiplier with explicit grid step |
/// | [`int_bounds(start, end)`] | GridSearch (step=1) + BayesianSearch | Integer period, let Bayesian sample freely |
/// | [`float_bounds(start, end)`] | BayesianSearch only | Continuous float range |
/// | [`Values(vec)`] | GridSearch + BayesianSearch | Explicit list of values |
///
/// [`int_range(start, end, step)`]: ParamRange::int_range
/// [`float_range(start, end, step)`]: ParamRange::float_range
/// [`int_bounds(start, end)`]: ParamRange::int_bounds
/// [`float_bounds(start, end)`]: ParamRange::float_bounds
/// [`Values(vec)`]: ParamRange::Values
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum ParamRange {
    /// Inclusive integer range with a step size.
    IntRange {
        /// First value to include
        start: i64,
        /// Last value to include (inclusive)
        end: i64,
        /// Increment between values
        step: i64,
    },
    /// Inclusive float range with a step size.
    FloatRange {
        /// First value in the range
        start: f64,
        /// Upper bound, included when it lies a whole number of steps from `start`
        end: f64,
        /// Increment between values
        step: f64,
    },
    /// Explicit list of values.
    Values(Vec<ParamValue>),
}

impl ParamRange {
    /// Stepped integer range: compatible with both [`GridSearch`] and [`BayesianSearch`].
    pub fn int_range(start: i64, end: i64, step: i64) -> Self {
        Self::IntRange { start, end, step }
    }

    /// Stepped float range: compatible with both [`GridSearch`] and [`BayesianSearch`].
    pub fn float_range(start: f64, end: f64, step: f64) -> Self {
        Self::FloatRange { start, end, step }
    }

    /// Continuous integer bounds for [`BayesianSearch`].
    ///
    /// Equivalent to `int_range(start, end, 1)`. Also usable with [`GridSearch`]
    /// (enumerates every integer in `[start, end]`), but prefer `int_range` with a
    /// wider step when the grid would be very large.
    pub fn int_bounds(start: i64, end: i64) -> Self {
        Self::IntRange {
            start,
            end,
            step: 1,
        }
    }

    /// Continuous float bounds: [`BayesianSearch`] only.
    ///
    /// A step of `0.0` intentionally makes [`GridSearch`] return an error, giving
    /// a clear signal when the wrong optimiser is used with this range type.
    pub fn float_bounds(start: f64, end: f64) -> Self {
        Self::FloatRange {
            start,
            end,
            step: 0.0,
        }
    }

    /// Map a normalised position `t ∈ [0.0, 1.0]` to a concrete [`ParamValue`].
    ///
    /// Used by [`BayesianSearch`] to translate unit-hypercube coordinates into
    /// the actual parameter space. A stepped range maps `t` uniformly onto the
    /// same values [`expand`](Self::expand) lists; a float range without a step
    /// is sampled continuously.
    pub(crate) fn sample_at(&self, t: f64) -> ParamValue {
        let t = t.clamp(0.0, 1.0);
        let index_of = |count: usize| ((t * count as f64).floor() as usize).min(count - 1);
        match self {
            ParamRange::IntRange { start, end, step } => {
                let step = i128::from((*step).max(1));
                let steps = ((i128::from(*end) - i128::from(*start)) / step).max(0);
                let i = ((t * (steps + 1) as f64).floor() as i128).min(steps);
                ParamValue::Int((i128::from(*start) + i * step) as i64)
            }
            ParamRange::FloatRange { start, end, step } if *step > 0.0 => {
                let (steps, last) = float_grid(*start, *end, *step);
                let i = index_of(steps + 1);
                ParamValue::Float(if i == steps {
                    last
                } else {
                    start + i as f64 * step
                })
            }
            ParamRange::FloatRange { start, end, .. } => {
                ParamValue::Float(start + t * (end - start))
            }
            ParamRange::Values(vals) if vals.is_empty() => ParamValue::Int(0),
            ParamRange::Values(vals) => {
                let idx = (t * vals.len() as f64).floor() as usize;
                vals[idx.min(vals.len() - 1)].clone()
            }
        }
    }

    /// Expand the range into a flat `Vec<ParamValue>` for grid enumeration.
    ///
    /// Returns an empty `Vec` when the step is `≤ 0` or `end < start`, which
    /// causes [`GridSearch`] to return an error. This is intentional for
    /// [`float_bounds`] ranges.
    ///
    /// [`float_bounds`]: ParamRange::float_bounds
    pub(crate) fn expand(&self) -> Vec<ParamValue> {
        match self {
            ParamRange::IntRange { start, end, step } => {
                if *step <= 0 {
                    return vec![];
                }
                std::iter::successors(Some(*start), |cur| cur.checked_add(*step))
                    .take_while(|cur| cur <= end)
                    .map(ParamValue::Int)
                    .collect()
            }
            ParamRange::FloatRange { start, end, step } => {
                if *step <= 0.0 || end < start {
                    return vec![];
                }
                let (steps, last) = float_grid(*start, *end, *step);
                (0..steps)
                    .map(|i| ParamValue::Float(start + i as f64 * step))
                    .chain(std::iter::once(ParamValue::Float(last)))
                    .collect()
            }
            ParamRange::Values(vals) => vals.clone(),
        }
    }
}

/// Tolerance, in steps, for floating-point drift in `(end - start) / step`.
const STEP_EPSILON: f64 = 1e-9;

/// The number of whole steps from `start` that stay within `end`, and the
/// grid's last value: exactly `end` when `end` lies on the grid.
fn float_grid(start: f64, end: f64, step: f64) -> (usize, f64) {
    let span = (end - start) / step;
    let steps = (span + STEP_EPSILON).floor().max(0.0);
    let last = if (span - steps).abs() <= STEP_EPSILON {
        end
    } else {
        start + steps * step
    };
    (steps as usize, last)
}

// ── Metric selection ──────────────────────────────────────────────────────────

/// Which performance metric to optimise for.
///
/// All metrics are maximised internally; [`MinDrawdown`] is negated so that
/// a smaller drawdown produces a higher score. A ratio with no finite value
/// ranks above every finite score when it is unbounded in its favour (a
/// profit factor with wins and no losses, a Sharpe or Sortino with a positive
/// mean excess return and no deviation, a Calmar with a positive return and no
/// drawdown, or with a positive return whose annualised rate overflows `f64`
/// over a very short span, an Omega with gains and no losing bar) and below
/// every finite
/// score otherwise (no trades, a flat equity curve).
///
/// [`MinDrawdown`]: OptimizeMetric::MinDrawdown
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizeMetric {
    /// Maximise total return
    TotalReturn,
    /// Maximise Sharpe ratio (risk-adjusted, uses `risk_free_rate` from config)
    SharpeRatio,
    /// Maximise Sortino ratio
    SortinoRatio,
    /// Maximise Calmar ratio
    CalmarRatio,
    /// Maximise profit factor (gross profit / gross loss)
    ProfitFactor,
    /// Maximise win rate
    WinRate,
    /// Minimise maximum drawdown (negated internally: lower drawdown = higher score)
    MinDrawdown,
    /// Maximise Omega ratio (probability-weighted gains over losses)
    OmegaRatio,
    /// Maximise expectancy (expected profit per trade)
    Expectancy,
}

finance_query_types::impl_frame_enum!(OptimizeMetric {
    TotalReturn => "total_return",
    SharpeRatio => "sharpe_ratio",
    SortinoRatio => "sortino_ratio",
    CalmarRatio => "calmar_ratio",
    ProfitFactor => "profit_factor",
    WinRate => "win_rate",
    MinDrawdown => "min_drawdown",
    OmegaRatio => "omega_ratio",
    Expectancy => "expectancy",
});

impl OptimizeMetric {
    /// The metric's value on a [`BacktestResult`], `None` when it has no
    /// finite value. Higher is always better.
    pub(crate) fn value(&self, result: &BacktestResult) -> Option<f64> {
        let m = &result.metrics;
        match self {
            OptimizeMetric::TotalReturn => Some(m.total_return),
            OptimizeMetric::SharpeRatio => m.sharpe_ratio,
            OptimizeMetric::SortinoRatio => m.sortino_ratio,
            OptimizeMetric::CalmarRatio => m.calmar_ratio,
            OptimizeMetric::ProfitFactor => m.profit_factor,
            OptimizeMetric::WinRate => m.win_rate,
            OptimizeMetric::MinDrawdown => Some(-m.max_drawdown),
            OptimizeMetric::OmegaRatio => m.omega_ratio,
            OptimizeMetric::Expectancy => m.expectancy,
        }
    }

    /// Ranking score: [`value`](Self::value), with a missing value as
    /// `f64::INFINITY` when it is unbounded in its favour and
    /// `f64::NEG_INFINITY` otherwise.
    pub(crate) fn score(&self, result: &BacktestResult) -> f64 {
        match self.value(result) {
            Some(value) => value,
            None if self.is_unbounded_favourably(result) => f64::INFINITY,
            None => f64::NEG_INFINITY,
        }
    }

    fn is_unbounded_favourably(&self, result: &BacktestResult) -> bool {
        let m = &result.metrics;
        match self {
            OptimizeMetric::SharpeRatio | OptimizeMetric::SortinoRatio => {
                result.mean_excess_return().is_some_and(|r| r > 0.0)
            }
            OptimizeMetric::CalmarRatio => match m.annualized_return {
                Some(r) => m.max_drawdown == 0.0 && r > 0.0,
                None => m.total_return > 0.0 && result.years_spanned() > 0.0,
            },
            OptimizeMetric::ProfitFactor => m.winning_trades > 0,
            OptimizeMetric::OmegaRatio => m.total_return > 0.0,
            _ => false,
        }
    }
}

// ── Result types ──────────────────────────────────────────────────────────────

/// Result of a single parameter set evaluation.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationResult {
    /// Parameter values used for this run
    pub params: BTreeMap<String, ParamValue>,
    /// The backtest result for these parameter values
    pub result: BacktestResult,
}

/// Optimisation report returned by both [`GridSearch`] and [`BayesianSearch`].
///
/// # Overfitting Warning
///
/// All metrics are in-sample: the same candle data used to optimise the
/// parameters is used to score them. In-sample results almost always overstate
/// real-world performance.
///
/// Always validate best parameters on unseen data: use [`WalkForwardConfig`]
/// for an unbiased out-of-sample estimate, or reserve a held-out test period.
///
/// [`WalkForwardConfig`]: super::walk_forward::WalkForwardConfig
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationReport {
    /// Name of the strategy being optimised
    pub strategy_name: String,
    /// Every completed backtest, sorted best-first by the target metric.
    ///
    /// In-sample only: see struct-level docs.
    pub results: Vec<OptimizationResult>,
    /// The single best result (same object as `results[0]`).
    ///
    /// In-sample only: see struct-level docs.
    pub best: OptimizationResult,
    /// Parameter sets skipped because the candles were too short for them.
    pub insufficient_data: usize,
    /// Parameter sets skipped on any other error. A non-zero value indicates
    /// a configuration problem.
    pub skipped_errors: usize,
    /// Running best score after each completed backtest, in order.
    ///
    /// [`BayesianSearch`] populates this as a non-decreasing convergence trace,
    /// one entry per entry of `results`. [`GridSearch`] leaves it empty:
    /// parallel execution has no sequential order.
    pub convergence_curve: Vec<ObjectiveScore>,
    /// Parameter sets tried: `results.len() + insufficient_data +
    /// skipped_errors`. Every combination for [`GridSearch`], and
    /// `max_evaluations` for [`BayesianSearch`].
    pub n_evaluations: usize,
}

/// Every parameter set a search tried, by outcome.
pub(crate) struct Evaluations {
    pub(crate) results: Vec<OptimizationResult>,
    pub(crate) insufficient_data: usize,
    pub(crate) skipped_errors: usize,
}

impl Evaluations {
    pub(crate) fn n_evaluations(&self) -> usize {
        self.results.len() + self.insufficient_data + self.skipped_errors
    }
}

/// Sort a `Vec<OptimizationResult>` best-first for a given metric.
///
/// NaN scores sort last so they never appear as "best".  Shared by both
/// [`GridSearch`] and [`BayesianSearch`] to keep the sorting logic in one place.
pub(crate) fn sort_results_best_first(results: &mut [OptimizationResult], metric: OptimizeMetric) {
    results.sort_by(|a, b| {
        let sa = metric.score(&a.result);
        let sb = metric.score(&b.result);
        match (sa.is_nan(), sb.is_nan()) {
            (true, true) => std::cmp::Ordering::Equal,
            (true, false) => std::cmp::Ordering::Greater, // NaN → last
            (false, true) => std::cmp::Ordering::Less,    // non-NaN → first
            (false, false) => sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn param_value_serializes_as_a_bare_number_and_round_trips() {
        assert_eq!(serde_json::to_string(&ParamValue::Int(5)).unwrap(), "5");
        assert_eq!(
            serde_json::to_string(&ParamValue::Float(5.0)).unwrap(),
            "5.0"
        );
        for value in [
            ParamValue::Int(-3),
            ParamValue::Float(2.5),
            ParamValue::Float(5.0),
        ] {
            let json = serde_json::to_string(&value).unwrap();
            assert_eq!(serde_json::from_str::<ParamValue>(&json).unwrap(), value);
        }
    }

    #[test]
    fn a_whole_number_written_as_an_integer_reads_as_a_float() {
        let value: ParamValue = serde_json::from_str("5").unwrap();
        assert_eq!(value, ParamValue::Int(5));
        assert_eq!(value.as_float(), 5.0);
        assert_eq!(value.as_int(), 5);
    }

    #[test]
    fn optimize_metric_serializes_snake_case_and_round_trips() {
        for (metric, name) in [
            (OptimizeMetric::TotalReturn, "total_return"),
            (OptimizeMetric::SharpeRatio, "sharpe_ratio"),
            (OptimizeMetric::MinDrawdown, "min_drawdown"),
            (OptimizeMetric::OmegaRatio, "omega_ratio"),
        ] {
            assert_eq!(serde_json::to_value(metric).unwrap(), name);
            assert_eq!(
                serde_json::from_value::<OptimizeMetric>(name.into()).unwrap(),
                metric
            );
        }
    }
}
