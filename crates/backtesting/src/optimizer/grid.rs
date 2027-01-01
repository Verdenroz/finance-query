//! Exhaustive grid-search parameter optimisation.
//!
//! Use [`GridSearch`] to sweep over all combinations of named parameter ranges
//! and rank them by a chosen metric. All combinations run in parallel via
//! `rayon`, and results are returned sorted best-first.
//!
//! # Example
//!
//! ```ignore
//! use finance_query::backtesting::{
//!     BacktestConfig, SmaCrossover,
//!     optimizer::{GridSearch, OptimizeMetric, ParamRange, ParamValue},
//! };
//!
//! # fn example(candles: &[finance_query::models::chart::Candle]) {
//! let report = GridSearch::new()
//!     .param("fast", ParamRange::int_range(5, 15, 5))
//!     .param("slow", ParamRange::int_range(20, 200, 10))
//!     .optimize_for(OptimizeMetric::SharpeRatio)
//!     .run("AAPL", candles, &BacktestConfig::default(), |params| {
//!         SmaCrossover::new(
//!             params["fast"].as_int() as usize,
//!             params["slow"].as_int() as usize,
//!         )
//!     })
//!     .unwrap();
//!
//! println!("Best params: {:?}", report.best.params);
//! println!("Best Sharpe: {:.2?}", report.best.result.metrics.sharpe_ratio);
//! # }
//! ```

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use finance_query_types::Candle;

use super::super::config::BacktestConfig;
use super::super::engine::{BacktestEngine, validate_series_order};
use super::super::error::{BacktestError, Result};
use super::super::strategy::Strategy;
use super::{
    Evaluations, OptimizationReport, OptimizationResult, OptimizeMetric, ParamRange, ParamValue,
    sort_results_best_first,
};

// ── GridSearch ────────────────────────────────────────────────────────────────

/// Exhaustive grid-search optimiser for backtesting strategy parameters.
///
/// Evaluates every combination of the supplied parameter ranges in parallel.
/// The grid has no size cap: a run is one backtest per combination, the
/// product of every range's length. Use [`BayesianSearch`] instead when that
/// product would exceed a few thousand or when float ranges without a step
/// are needed.
///
/// Candidates run without dividends, so a strategy is scored on price alone.
///
/// # Overfitting Warning
///
/// Results are in-sample only. Follow up with [`WalkForwardConfig`] or a
/// held-out test window to obtain an unbiased out-of-sample estimate.
///
/// [`BayesianSearch`]: super::BayesianSearch
/// [`WalkForwardConfig`]: super::super::walk_forward::WalkForwardConfig
#[derive(Debug, Clone, Default)]
pub struct GridSearch {
    /// Named parameter ranges, in insertion order (for reproducibility).
    params: Vec<(String, ParamRange)>,
    /// Metric to maximise (defaults to `SharpeRatio`).
    metric: Option<OptimizeMetric>,
}

impl GridSearch {
    /// Create a new grid search with no parameters defined yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a named parameter range to sweep.
    ///
    /// Parameters are expanded in cartesian-product order: the last parameter
    /// added cycles fastest (inner loop).
    pub fn param(mut self, name: impl Into<String>, range: ParamRange) -> Self {
        self.params.push((name.into(), range));
        self
    }

    /// Set the metric to optimise for (defaults to [`OptimizeMetric::SharpeRatio`]).
    pub fn optimize_for(mut self, metric: OptimizeMetric) -> Self {
        self.metric = Some(metric);
        self
    }

    /// Run the grid search.
    ///
    /// `symbol` is used only for labelling in the returned results.
    ///
    /// `factory` receives the current parameter map and returns a strategy
    /// instance. Combinations whose backtest fails, such as a warmup longer
    /// than the candle series, are skipped and counted in the report.
    ///
    /// Returns an error when no parameters are defined, a range expands to no
    /// values, the config or candle order fails validation, every combination
    /// was skipped, or every combination scored NaN on the target metric.
    pub fn run<S, F>(
        &self,
        symbol: &str,
        candles: &[Candle],
        config: &BacktestConfig,
        factory: F,
    ) -> Result<OptimizationReport>
    where
        S: Strategy + Send,
        F: Fn(&BTreeMap<String, ParamValue>) -> S + Send + Sync,
    {
        let metric = self.metric.unwrap_or(OptimizeMetric::SharpeRatio);
        let evaluations = self.evaluate_all(symbol, candles, config, factory)?;
        let n_evaluations = evaluations.n_evaluations();
        let Evaluations {
            mut results,
            insufficient_data,
            skipped_errors,
        } = evaluations;

        sort_results_best_first(&mut results, metric);

        if metric.score(&results[0].result).is_nan() {
            return Err(BacktestError::invalid_param(
                "metric",
                "all parameter combinations produced NaN for the target metric",
            ));
        }

        let strategy_name = results[0].result.strategy_name.clone();
        let best = results[0].clone();

        Ok(OptimizationReport {
            strategy_name,
            results,
            best,
            insufficient_data,
            skipped_errors,
            // GridSearch runs all combinations in parallel with no sequential ordering,
            // so the convergence curve is meaningless and left empty.
            convergence_curve: vec![],
            n_evaluations,
        })
    }

    /// Run every grid combination, returning each one's outcome.
    pub(super) fn evaluate_all<S, F>(
        &self,
        symbol: &str,
        candles: &[Candle],
        config: &BacktestConfig,
        factory: F,
    ) -> Result<Evaluations>
    where
        S: Strategy + Send,
        F: Fn(&BTreeMap<String, ParamValue>) -> S + Send + Sync,
    {
        if self.params.is_empty() {
            return Err(BacktestError::invalid_param(
                "params",
                "grid search requires at least one parameter range",
            ));
        }

        // Checked once here rather than inside every combination's backtest.
        config.validate()?;
        validate_series_order(candles, &[])?;

        let expanded: Vec<(&str, Vec<ParamValue>)> = self
            .params
            .iter()
            .map(|(name, range)| (name.as_str(), range.expand()))
            .collect();

        let combinations = cartesian_product(&expanded);
        let total_combinations = combinations.len();

        if total_combinations == 0 {
            return Err(BacktestError::invalid_param(
                "params",
                "a parameter range produced an empty value set \
                 (hint: float_bounds is not compatible with GridSearch; use BayesianSearch)",
            ));
        }

        if total_combinations > 10_000 {
            tracing::warn!(
                target: log_target!(),
                total_combinations,
                "grid search: large combination count — consider BayesianSearch or wider steps"
            );
        }

        let insufficient_data = AtomicUsize::new(0);
        let skipped_errors = AtomicUsize::new(0);
        let results: Vec<OptimizationResult> = combinations
            .into_par_iter()
            .filter_map(|params| {
                let strategy = factory(&params);
                match BacktestEngine::new(config.clone()).simulate(symbol, candles, strategy, &[]) {
                    Ok(result) => Some(OptimizationResult { params, result }),
                    Err(BacktestError::InsufficientData { .. }) => {
                        insufficient_data.fetch_add(1, Ordering::Relaxed);
                        None
                    }
                    Err(e) => {
                        tracing::warn!(
                            target: log_target!(),
                            params = ?params,
                            error = %e,
                            "grid search: skipping combination due to unexpected error"
                        );
                        skipped_errors.fetch_add(1, Ordering::Relaxed);
                        None
                    }
                }
            })
            .collect();
        let insufficient_data = insufficient_data.into_inner();
        let skipped_errors = skipped_errors.into_inner();

        if results.is_empty() {
            return Err(BacktestError::invalid_param(
                if insufficient_data == 0 {
                    "params"
                } else {
                    "candles"
                },
                format!(
                    "no parameter combination ran: {insufficient_data} had too little data, \
                     {skipped_errors} failed with another error"
                ),
            ));
        }

        Ok(Evaluations {
            results,
            insufficient_data,
            skipped_errors,
        })
    }
}

// ── Internal helpers ──────────────────────────────────────────────────────────

/// Compute the cartesian product of named parameter value lists.
///
/// Returns a `Vec` of `BTreeMap`s, one per combination. The last parameter
/// cycles fastest (inner loop).
fn cartesian_product(params: &[(&str, Vec<ParamValue>)]) -> Vec<BTreeMap<String, ParamValue>> {
    if params.is_empty() {
        return vec![];
    }

    let mut result: Vec<BTreeMap<String, ParamValue>> = vec![BTreeMap::new()];

    for (name, values) in params {
        let mut next = Vec::with_capacity(result.len() * values.len());
        for existing in &result {
            for value in values {
                let mut combo = existing.clone();
                combo.insert(name.to_string(), value.clone());
                next.push(combo);
            }
        }
        result = next;
    }

    result
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BacktestConfig, SmaCrossover};
    use finance_query_types::Candle;

    fn make_candles(prices: &[f64]) -> Vec<Candle> {
        prices
            .iter()
            .enumerate()
            .map(|(i, &p)| Candle::__new(i as i64, p, p * 1.01, p * 0.99, p, 1000.0, Some(p), None))
            .collect()
    }

    fn trending_prices(n: usize) -> Vec<f64> {
        (0..n).map(|i| 100.0 + i as f64 * 0.5).collect()
    }

    // ── ParamValue ────────────────────────────────────────────────────────────

    #[test]
    fn test_param_value_conversion() {
        let iv = ParamValue::Int(10);
        assert_eq!(iv.as_int(), 10);
        assert!((iv.as_float() - 10.0).abs() < f64::EPSILON);

        let fv = ParamValue::Float(1.5);
        assert_eq!(fv.as_int(), 1);
        assert!((fv.as_float() - 1.5).abs() < f64::EPSILON);
    }

    // ── ParamRange expansion (grid path) ─────────────────────────────────────

    #[test]
    fn test_int_range_expand() {
        let r = ParamRange::int_range(5, 20, 5);
        let vals = r.expand();
        assert_eq!(
            vals,
            vec![
                ParamValue::Int(5),
                ParamValue::Int(10),
                ParamValue::Int(15),
                ParamValue::Int(20),
            ]
        );
    }

    #[test]
    fn test_float_range_expand() {
        let r = ParamRange::float_range(0.1, 0.3, 0.1);
        let vals = r.expand();
        assert_eq!(vals.len(), 3);
        assert!((vals[0].as_float() - 0.1).abs() < 1e-9);
        assert!((vals[2].as_float() - 0.3).abs() < 1e-9);
    }

    /// Floating-point arithmetic can produce `start + N * step` slightly above
    /// `end`. The endpoint must be clamped exactly to `end` with no extra values.
    #[test]
    fn test_float_range_endpoint_clamping() {
        let vals = ParamRange::float_range(0.1, 0.5, 0.1).expand();
        assert_eq!(vals.len(), 5, "should have exactly 5 values [0.1…0.5]");
        assert!(
            (vals[4].as_float() - 0.5).abs() < 1e-12,
            "endpoint must be exactly 0.5"
        );

        // step that doesn't evenly divide the range
        let vals2 = ParamRange::float_range(0.1, 0.5, 0.15).expand();
        assert_eq!(vals2.len(), 3);
        assert!((vals2[2].as_float() - 0.4).abs() < 1e-12);
    }

    #[test]
    fn float_range_stops_at_the_last_step_not_past_end() {
        let floats = |r: ParamRange| r.expand().iter().map(|v| v.as_float()).collect::<Vec<_>>();
        assert_eq!(
            floats(ParamRange::float_range(1.0, 2.4, 1.0)),
            vec![1.0, 2.0]
        );
        assert_eq!(floats(ParamRange::float_range(0.0, 0.6, 1.0)), vec![0.0]);
        assert_eq!(floats(ParamRange::float_range(0.0, 0.4, 1.0)), vec![0.0]);
        assert_eq!(floats(ParamRange::float_range(0.5, 0.5, 0.1)), vec![0.5]);
    }

    #[test]
    fn float_range_samples_stop_at_the_last_step() {
        let r = ParamRange::float_range(1.0, 2.4, 1.0);
        assert_eq!(r.sample_at(1.0), ParamValue::Float(2.0));
        assert_eq!(
            ParamRange::float_range(0.0, 0.6, 1.0).sample_at(1.0),
            ParamValue::Float(0.0)
        );
    }

    #[test]
    fn test_float_range_step_exceeding_span_keeps_start() {
        let vals = ParamRange::float_range(0.1, 0.12, 0.1).expand();
        assert_eq!(vals.len(), 1);
        assert!((vals[0].as_float() - 0.1).abs() < 1e-12);
    }

    #[test]
    fn test_reversed_ranges_expand_to_nothing() {
        assert!(ParamRange::float_range(0.5, 0.1, 0.1).expand().is_empty());
        assert!(ParamRange::int_range(5, 1, 1).expand().is_empty());
    }

    #[test]
    fn int_range_ending_near_i64_max_stops_without_overflow() {
        let r = ParamRange::int_range(i64::MAX - 2, i64::MAX, 2);
        assert_eq!(
            r.expand(),
            vec![ParamValue::Int(i64::MAX - 2), ParamValue::Int(i64::MAX)]
        );
        let r = ParamRange::int_range(i64::MAX - 1, i64::MAX, 5);
        assert_eq!(r.expand(), vec![ParamValue::Int(i64::MAX - 1)]);
    }

    #[test]
    fn int_bounds_spanning_all_of_i64_sample_without_overflow() {
        let r = ParamRange::int_bounds(i64::MIN, i64::MAX);
        assert_eq!(r.sample_at(0.0), ParamValue::Int(i64::MIN));
        assert_eq!(r.sample_at(1.0), ParamValue::Int(i64::MAX));
    }

    #[test]
    fn test_float_bounds_expand_returns_empty() {
        // float_bounds has step=0.0, which is intentionally invalid for GridSearch.
        let r = ParamRange::float_bounds(0.1, 0.9);
        assert!(r.expand().is_empty());
    }

    // ── ParamRange sampling (Bayesian path) ───────────────────────────────────

    #[test]
    fn test_int_bounds_sample_at() {
        let r = ParamRange::int_bounds(5, 50);
        assert_eq!(r.sample_at(0.0), ParamValue::Int(5));
        assert_eq!(r.sample_at(1.0), ParamValue::Int(50));
        assert!(matches!(r.sample_at(0.5), ParamValue::Int(_)));
    }

    #[test]
    fn stepped_ranges_sample_only_their_grid_values() {
        let ints = ParamRange::int_range(5, 50, 5);
        let floats = ParamRange::float_range(1.0, 2.0, 0.25);
        let int_grid = ints.expand();
        let float_grid = floats.expand();

        for i in 0..=1000 {
            let t = i as f64 / 1000.0;
            assert!(int_grid.contains(&ints.sample_at(t)), "t = {t}");
            assert!(float_grid.contains(&floats.sample_at(t)), "t = {t}");
        }
        assert_eq!(ints.sample_at(0.0), ParamValue::Int(5));
        assert_eq!(ints.sample_at(1.0), ParamValue::Int(50));
        assert_eq!(floats.sample_at(0.0), ParamValue::Float(1.0));
        assert_eq!(floats.sample_at(1.0), ParamValue::Float(2.0));
    }

    #[test]
    fn test_float_bounds_sample_at() {
        let r = ParamRange::float_bounds(0.3, 0.7);
        assert!((r.sample_at(0.0).as_float() - 0.3).abs() < 1e-12);
        assert!((r.sample_at(1.0).as_float() - 0.7).abs() < 1e-12);
        assert!((r.sample_at(0.5).as_float() - 0.5).abs() < 1e-12);
        assert!(matches!(r.sample_at(0.5), ParamValue::Float(_)));
    }

    #[test]
    fn test_sample_at_int_range() {
        let r = ParamRange::int_bounds(0, 9);
        assert_eq!(r.sample_at(0.0), ParamValue::Int(0));
        assert_eq!(r.sample_at(1.0), ParamValue::Int(9));
        assert_eq!(r.sample_at(0.5), ParamValue::Int(5));
    }

    #[test]
    fn test_sample_at_values_range() {
        let r = ParamRange::Values(vec![
            ParamValue::Int(10),
            ParamValue::Int(20),
            ParamValue::Int(30),
        ]);
        assert_eq!(r.sample_at(0.0), ParamValue::Int(10));
        assert_eq!(r.sample_at(1.0), ParamValue::Int(30));
        assert_eq!(r.sample_at(0.5), ParamValue::Int(20));
    }

    // ── cartesian_product ─────────────────────────────────────────────────────

    #[test]
    fn test_cartesian_product() {
        let params: Vec<(&str, Vec<ParamValue>)> = vec![
            ("a", vec![ParamValue::Int(1), ParamValue::Int(2)]),
            ("b", vec![ParamValue::Int(10), ParamValue::Int(20)]),
        ];
        let combos = cartesian_product(&params);
        assert_eq!(combos.len(), 4);
    }

    // ── GridSearch integration ────────────────────────────────────────────────

    #[test]
    fn test_grid_search_runs() {
        let prices = trending_prices(100);
        let candles = make_candles(&prices);
        let config = BacktestConfig::builder()
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let report = GridSearch::new()
            .param("fast", ParamRange::int_range(3, 10, 3))
            .param("slow", ParamRange::int_range(10, 20, 10))
            .optimize_for(OptimizeMetric::TotalReturn)
            .run("TEST", &candles, &config, |params| {
                SmaCrossover::new(
                    params["fast"].as_int() as usize,
                    params["slow"].as_int() as usize,
                )
            })
            .unwrap();

        assert!(!report.results.is_empty());
        assert_eq!(report.strategy_name, "SMA Crossover");
        assert!(
            report.convergence_curve.is_empty(),
            "GridSearch curve should be empty"
        );
        // 3 fast values by 2 slow values.
        assert_eq!(report.n_evaluations, 6);
        assert_eq!(
            report.n_evaluations,
            report.results.len() + report.insufficient_data + report.skipped_errors
        );

        if report.results.len() > 1 {
            let first = OptimizeMetric::TotalReturn.score(&report.results[0].result);
            let second = OptimizeMetric::TotalReturn.score(&report.results[1].result);
            assert!(first >= second);
        }
    }

    fn failed_param(result: Result<OptimizationReport>) -> String {
        match result {
            Err(BacktestError::InvalidParameter { param, .. }) => param,
            other => panic!("expected InvalidParameter, got {other:?}"),
        }
    }

    #[test]
    fn all_failed_combinations_blame_params_or_candles_by_cause() {
        let candles = make_candles(&trending_prices(100));
        let config = BacktestConfig::default();
        let run = |fast: i64, slow: i64| {
            GridSearch::new()
                .param("fast", ParamRange::int_range(fast, fast, 1))
                .param("slow", ParamRange::int_range(slow, slow, 1))
                .run("TEST", &candles, &config, |p| {
                    SmaCrossover::new(p["fast"].as_int() as usize, p["slow"].as_int() as usize)
                })
        };
        assert_eq!(failed_param(run(50, 10)), "params");
        assert_eq!(failed_param(run(150, 300)), "candles");
    }

    #[test]
    fn test_grid_search_no_params_errors() {
        let candles = make_candles(&trending_prices(50));
        let config = BacktestConfig::default();
        let result = GridSearch::new().run("TEST", &candles, &config, |_| SmaCrossover::new(5, 10));
        assert!(result.is_err());
    }

    #[test]
    fn test_grid_search_float_bounds_errors() {
        // float_bounds is incompatible with GridSearch (step=0.0 → empty expansion).
        let candles = make_candles(&trending_prices(100));
        let config = BacktestConfig::default();
        let result = GridSearch::new()
            .param("x", ParamRange::float_bounds(0.1, 0.9))
            .run("TEST", &candles, &config, |_| SmaCrossover::new(5, 20));
        assert!(result.is_err());
    }

    #[test]
    fn test_grid_search_rejects_an_invalid_config() {
        let candles = make_candles(&trending_prices(100));
        let config = BacktestConfig {
            take_profit_rate: Some(-0.1),
            ..BacktestConfig::default()
        };
        let result = GridSearch::new()
            .param("fast", ParamRange::int_range(3, 6, 3))
            .run("TEST", &candles, &config, |_| SmaCrossover::new(5, 20));
        assert!(matches!(
            result,
            Err(BacktestError::InvalidParameter { ref param, .. }) if param == "take_profit_rate"
        ));
    }

    #[test]
    fn test_optimize_metric_min_drawdown() {
        let prices = trending_prices(60);
        let candles = make_candles(&prices);
        let config = BacktestConfig::builder()
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let report = GridSearch::new()
            .param("fast", ParamRange::int_range(3, 9, 3))
            .param("slow", ParamRange::int_range(10, 20, 10))
            .optimize_for(OptimizeMetric::MinDrawdown)
            .run("TEST", &candles, &config, |params| {
                SmaCrossover::new(
                    params["fast"].as_int() as usize,
                    params["slow"].as_int() as usize,
                )
            })
            .unwrap();

        assert!(!report.results.is_empty());
        if report.results.len() > 1 {
            let first = report.results[0].result.metrics.max_drawdown;
            let second = report.results[1].result.metrics.max_drawdown;
            assert!(first <= second + 1e-9, "best has smallest drawdown");
        }
    }
}
