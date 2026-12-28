//! Multi-objective parameter search over completed backtests.
//!
//! [`GridSearch::run_pareto`] and [`BayesianSearch::run_pareto`] score finished
//! evaluations against two or more objectives and return the non-dominated set
//! as a [`ParetoReport`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::BacktestConfig;
use crate::error::{BacktestError, Result};
use crate::result::BacktestResult;
use crate::strategy::Strategy;
use finance_query_types::Candle;

use super::{BayesianSearch, GridSearch, OptimizationResult, OptimizeMetric, ParamValue};

/// A parameter set's score on one objective. Higher is better, matching
/// [`OptimizeMetric`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectiveScore {
    /// The metric's finite value. `MinDrawdown` is the negated drawdown.
    Value(f64),
    /// A ratio with no finite value because it is unbounded in the
    /// candidate's favour, such as a profit factor with no losing trades. It
    /// ranks above every finite score.
    Unbounded,
    /// A metric with no value and nothing in its favour, such as a win rate
    /// with no trades. It ranks below every finite score.
    Undefined,
}

impl ObjectiveScore {
    fn of(metric: &OptimizeMetric, result: &BacktestResult) -> Self {
        match metric.value(result) {
            Some(value) => Self::Value(value),
            None if metric.score(result) > 0.0 => Self::Unbounded,
            None => Self::Undefined,
        }
    }

    /// The score with this rank: `f64::INFINITY` is unbounded and
    /// `f64::NEG_INFINITY` (or NaN) undefined.
    pub(crate) fn from_rank(rank: f64) -> Self {
        if rank.is_finite() {
            Self::Value(rank)
        } else if rank == f64::INFINITY {
            Self::Unbounded
        } else {
            Self::Undefined
        }
    }

    /// The finite value, or `None` for an unbounded or undefined score.
    pub fn value(&self) -> Option<f64> {
        match self {
            Self::Value(value) => Some(*value),
            Self::Unbounded | Self::Undefined => None,
        }
    }

    /// The score as the search ranked it: the value, `f64::INFINITY` when
    /// unbounded, or `f64::NEG_INFINITY` when undefined.
    pub fn rank(&self) -> f64 {
        match self {
            Self::Value(value) => *value,
            Self::Unbounded => f64::INFINITY,
            Self::Undefined => f64::NEG_INFINITY,
        }
    }
}

/// One non-dominated parameter set and its score on each objective.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParetoPoint {
    /// Parameter set that produced this result.
    pub params: BTreeMap<String, ParamValue>,
    /// The completed backtest.
    pub result: BacktestResult,
    /// Score per objective, in the order the objectives were requested.
    pub scores: Vec<ObjectiveScore>,
}

/// The Pareto front of a multi-objective search.
///
/// `total_evaluated == front.len() + dominated_count + non_finite_count`.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParetoReport {
    /// Name of the strategy under test.
    pub strategy_name: String,
    /// Objectives that were optimised, in request order.
    pub objectives: Vec<OptimizeMetric>,
    /// Non-dominated parameter sets, sorted best-first on the first objective.
    pub front: Vec<ParetoPoint>,
    /// Parameter sets that produced a completed backtest.
    pub total_evaluated: usize,
    /// Candidates beaten outright by another candidate.
    pub dominated_count: usize,
    /// Candidates excluded because at least one objective's metric was NaN. An
    /// undefined metric scores as an infinity and is kept.
    pub non_finite_count: usize,
}

/// True when `a` is at least as good as `b` everywhere and strictly better
/// somewhere. Mismatched lengths never dominate.
fn dominates(a: &[f64], b: &[f64]) -> bool {
    if a.len() != b.len() {
        return false;
    }

    let mut strictly_better = false;
    for (ai, bi) in a.iter().zip(b.iter()) {
        if ai < bi {
            return false;
        }
        if ai > bi {
            strictly_better = true;
        }
    }
    strictly_better
}

pub(super) fn validate_objectives(objectives: &[OptimizeMetric]) -> Result<()> {
    if objectives.len() < 2 {
        return Err(BacktestError::invalid_param(
            "objectives",
            "Pareto search requires at least 2 objectives",
        ));
    }
    Ok(())
}

/// Reduce completed evaluations to their Pareto front.
pub(super) fn build_pareto_report(
    results: Vec<OptimizationResult>,
    objectives: &[OptimizeMetric],
) -> Result<ParetoReport> {
    validate_objectives(objectives)?;

    if results.is_empty() {
        return Err(BacktestError::invalid_param(
            "candles",
            "no parameter combination had enough data to run",
        ));
    }

    let total_evaluated = results.len();
    let strategy_name = results[0].result.strategy_name.clone();

    let candidates: Vec<(Vec<f64>, OptimizationResult)> = results
        .into_iter()
        .filter_map(|r| {
            let scores: Vec<f64> = objectives.iter().map(|m| m.score(&r.result)).collect();
            scores.iter().all(|s| !s.is_nan()).then_some((scores, r))
        })
        .collect();

    if candidates.is_empty() {
        return Err(BacktestError::invalid_param(
            "objectives",
            "every evaluation produced a non-finite score on at least one objective",
        ));
    }

    let non_finite_count = total_evaluated - candidates.len();

    let dominated: Vec<bool> = (0..candidates.len())
        .map(|i| {
            candidates
                .iter()
                .enumerate()
                .any(|(j, other)| j != i && dominates(&other.0, &candidates[i].0))
        })
        .collect();

    let mut front = candidates
        .into_iter()
        .zip(dominated)
        .filter(|(_, is_dominated)| !is_dominated)
        .map(|(candidate, _)| candidate)
        .collect::<Vec<_>>();
    front.sort_by(|a, b| {
        b.0[0]
            .partial_cmp(&a.0[0])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let front: Vec<ParetoPoint> = front
        .into_iter()
        .map(|(_, r)| ParetoPoint {
            scores: objectives
                .iter()
                .map(|m| ObjectiveScore::of(m, &r.result))
                .collect(),
            params: r.params,
            result: r.result,
        })
        .collect();

    let dominated_count = total_evaluated - non_finite_count - front.len();

    Ok(ParetoReport {
        strategy_name,
        objectives: objectives.to_vec(),
        front,
        total_evaluated,
        dominated_count,
        non_finite_count,
    })
}

impl GridSearch {
    /// Run the full grid and return the Pareto front over `objectives`.
    ///
    /// Requires at least two objectives; [`run`](Self::run) covers the single
    /// metric case.
    pub fn run_pareto<S, F>(
        &self,
        symbol: &str,
        candles: &[Candle],
        config: &BacktestConfig,
        objectives: &[OptimizeMetric],
        factory: F,
    ) -> Result<ParetoReport>
    where
        S: Strategy + Send,
        F: Fn(&BTreeMap<String, ParamValue>) -> S + Send + Sync,
    {
        validate_objectives(objectives)?;
        let evaluations = self.evaluate_all(symbol, candles, config, factory)?;
        build_pareto_report(evaluations.results, objectives)
    }
}

impl BayesianSearch {
    /// Run the surrogate search and return the Pareto front over `objectives`.
    ///
    /// The search itself is guided by `objectives[0]`; the remaining objectives
    /// filter the completed evaluations. Requires at least two objectives.
    pub fn run_pareto<S, F>(
        &self,
        symbol: &str,
        candles: &[Candle],
        config: &BacktestConfig,
        objectives: &[OptimizeMetric],
        factory: F,
    ) -> Result<ParetoReport>
    where
        S: Strategy,
        F: Fn(&BTreeMap<String, ParamValue>) -> S,
    {
        validate_objectives(objectives)?;
        let (evaluations, _) = self.search(symbol, candles, config, objectives[0], &factory)?;
        build_pareto_report(evaluations.results, objectives)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result::PerformanceMetrics;
    use crate::{ParamRange, SmaCrossover};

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

    fn opt_result(label: &str, sharpe: f64, max_drawdown: f64) -> OptimizationResult {
        let mut result = BacktestResult {
            symbol: "TEST".to_string(),
            strategy_name: "Synthetic".to_string(),
            config: BacktestConfig::default(),
            start_timestamp: 0,
            end_timestamp: 1,
            initial_capital: 10_000.0,
            final_equity: 10_000.0,
            metrics: PerformanceMetrics::calculate(&[], &[], 10_000.0, 0, 0, 0.0, 252.0),
            trades: vec![],
            equity_curve: vec![],
            signals: vec![],
            open_position: None,
            benchmark: None,
            diagnostics: vec![],
            max_leverage_used: 0.0,
        };
        result.metrics.sharpe_ratio = Some(sharpe);
        result.metrics.max_drawdown = max_drawdown;

        let mut params = BTreeMap::new();
        params.insert("label".to_string(), ParamValue::Int(label.len() as i64));
        OptimizationResult { params, result }
    }

    const TWO: [OptimizeMetric; 2] = [OptimizeMetric::SharpeRatio, OptimizeMetric::MinDrawdown];

    #[test]
    fn test_dominates_requires_no_worse_and_one_better() {
        assert!(dominates(&[2.0, 1.0], &[1.0, 1.0]));
        assert!(dominates(&[2.0, 2.0], &[1.0, 1.0]));
        assert!(!dominates(&[2.0, 0.5], &[1.0, 1.0]));
        assert!(!dominates(&[1.0, 1.0], &[1.0, 1.0]));
    }

    #[test]
    fn test_dominates_is_false_on_length_mismatch() {
        assert!(!dominates(&[1.0, 2.0], &[1.0]));
        assert!(!dominates(&[1.0], &[1.0, 2.0]));
    }

    #[test]
    fn test_front_keeps_only_non_dominated_points() {
        let results = vec![
            opt_result("a", 2.0, 0.30),
            opt_result("b", 0.5, 0.05),
            opt_result("c", 0.4, 0.35),
            opt_result("d", 1.0, 0.30),
        ];
        let report = build_pareto_report(results, &TWO).unwrap();

        assert_eq!(report.front.len(), 2);
        assert_eq!(report.dominated_count, 2);
        assert_eq!(report.non_finite_count, 0);
        assert!((report.front[0].scores[0].value().unwrap() - 2.0).abs() < 1e-12);
    }

    #[test]
    fn test_counts_partition_every_evaluation() {
        let mut results = vec![
            opt_result("a", 2.0, 0.30),
            opt_result("b", 0.5, 0.05),
            opt_result("c", 0.4, 0.35),
        ];
        results.push(opt_result("nan", f64::NAN, 0.10));
        let report = build_pareto_report(results, &TWO).unwrap();

        assert_eq!(report.total_evaluated, 4);
        assert_eq!(report.non_finite_count, 1);
        assert_eq!(
            report.total_evaluated,
            report.front.len() + report.dominated_count + report.non_finite_count
        );
    }

    #[test]
    fn test_fewer_than_two_objectives_is_rejected() {
        let results = vec![opt_result("a", 1.0, 0.1)];
        assert!(build_pareto_report(results.clone(), &[]).is_err());
        assert!(build_pareto_report(results, &[OptimizeMetric::SharpeRatio]).is_err());
    }

    #[test]
    fn test_empty_results_are_rejected() {
        assert!(build_pareto_report(vec![], &TWO).is_err());
    }

    #[test]
    fn test_all_non_finite_scores_are_rejected() {
        let results = vec![
            opt_result("a", f64::NAN, 0.1),
            opt_result("b", f64::NAN, 0.2),
        ];
        assert!(build_pareto_report(results, &TWO).is_err());
    }

    #[test]
    fn test_grid_run_pareto_returns_a_non_dominated_front() {
        let candles = make_candles(&trending_prices(120));
        let report = GridSearch::new()
            .param("fast", ParamRange::int_range(3, 9, 3))
            .param("slow", ParamRange::int_range(12, 24, 6))
            .run_pareto("TEST", &candles, &BacktestConfig::default(), &TWO, |p| {
                SmaCrossover::new(p["fast"].as_int() as usize, p["slow"].as_int() as usize)
            })
            .unwrap();

        assert!(!report.front.is_empty());
        assert_eq!(report.objectives, TWO.to_vec());
        for point in &report.front {
            assert_eq!(point.scores.len(), 2);
        }
    }

    #[test]
    fn test_bayesian_run_pareto_returns_a_non_dominated_front() {
        let candles = make_candles(&trending_prices(120));
        let report = BayesianSearch::new()
            .param("fast", ParamRange::int_bounds(3, 10))
            .param("slow", ParamRange::int_bounds(12, 30))
            .max_evaluations(12)
            .initial_points(4)
            .seed(42)
            .run_pareto("TEST", &candles, &BacktestConfig::default(), &TWO, |p| {
                SmaCrossover::new(p["fast"].as_int() as usize, p["slow"].as_int() as usize)
            })
            .unwrap();

        assert!(!report.front.is_empty());
        for point in &report.front {
            assert!(
                point
                    .scores
                    .iter()
                    .filter_map(ObjectiveScore::value)
                    .all(f64::is_finite)
            );
        }
    }

    #[test]
    fn test_objectives_are_validated_before_the_search_runs() {
        let candles = make_candles(&trending_prices(60));
        let err = GridSearch::new()
            .run_pareto(
                "TEST",
                &candles,
                &BacktestConfig::default(),
                &[OptimizeMetric::SharpeRatio],
                |_| SmaCrossover::new(3, 12),
            )
            .unwrap_err();
        assert!(err.to_string().contains("objectives"));

        let err = BayesianSearch::new()
            .run_pareto(
                "TEST",
                &candles,
                &BacktestConfig::default(),
                &[OptimizeMetric::SharpeRatio],
                |_| SmaCrossover::new(3, 12),
            )
            .unwrap_err();
        assert!(err.to_string().contains("objectives"));
    }

    #[test]
    fn objective_scores_rank_around_finite_values_and_survive_json() {
        let scores = [
            ObjectiveScore::Unbounded,
            ObjectiveScore::Value(1.5),
            ObjectiveScore::Undefined,
        ];
        assert_eq!(
            scores.map(|s| s.rank()),
            [f64::INFINITY, 1.5, f64::NEG_INFINITY]
        );
        assert_eq!(scores.map(|s| s.value()), [None, Some(1.5), None]);

        let json = serde_json::to_string(&scores).unwrap();
        assert_eq!(json, r#"["unbounded",{"value":1.5},"undefined"]"#);
        let back: Vec<ObjectiveScore> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, scores);
    }
}
