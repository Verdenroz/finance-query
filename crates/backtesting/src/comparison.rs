//! Side-by-side comparison of multiple backtest results.
//!
//! Use [`BacktestComparison`] to rank several [`BacktestResult`]s by a chosen
//! metric and inspect every strategy's key numbers in one place.
//!
//! # Example
//!
//! ```ignore
//! use finance_query::backtesting::{
//!     BacktestComparison, BacktestConfig, SmaCrossover, MacdSignal,
//!     optimizer::OptimizeMetric,
//! };
//! use finance_query::{Ticker, Interval, TimeRange};
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let ticker = Ticker::new("AAPL").await?;
//! let config  = BacktestConfig::default();
//!
//! let result1 = ticker.backtest(SmaCrossover::new(10, 50), Interval::OneDay, TimeRange::OneYear, None).await?;
//! let result2 = ticker.backtest(MacdSignal::default(),     Interval::OneDay, TimeRange::OneYear, None).await?;
//!
//! let report = BacktestComparison::new()
//!     .add("SMA 10/50", result1)
//!     .add("MACD Signal", result2)
//!     .ranked_by(OptimizeMetric::SharpeRatio);
//!
//! println!("Winner: {:?}", report.winner());
//! for row in report.table() {
//!     println!("{}: sharpe={:.2?} return={:.1}%", row.label, row.sharpe_ratio, row.total_return * 100.0);
//! }
//! # Ok(())
//! # }
//! ```

use serde::{Deserialize, Serialize};

use super::optimizer::OptimizeMetric;
use super::result::BacktestResult;

// ── ComparisonRow ────────────────────────────────────────────────────────────

/// A single row in the comparison table. One strategy's key metrics.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "dataframe",
    derive(finance_query_types::ToDataFrame),
    dataframe(crate = "finance_query_types")
)]
pub struct ComparisonRow {
    /// User-supplied label for the strategy (e.g. `"SMA 10/50"`).
    pub label: String,

    /// Name embedded in the [`BacktestResult`] by the engine.
    pub strategy_name: String,

    /// Symbol that was tested.
    pub symbol: String,

    /// Total return as a fraction (`0.1652` means +16.52%).
    pub total_return: f64,

    /// Annualised return as a fraction, `None` when it has no value.
    pub annualized_return: Option<f64>,

    /// Sharpe ratio, `None` when it has no finite value.
    pub sharpe_ratio: Option<f64>,

    /// Sortino ratio, `None` when it has no finite value.
    pub sortino_ratio: Option<f64>,

    /// Calmar ratio, `None` when it has no finite value.
    pub calmar_ratio: Option<f64>,

    /// Maximum drawdown as a fraction (0.0 to 1.0).
    pub max_drawdown: f64,

    /// Win rate as a fraction (0.0-1.0): `winning_trades / total_trades`,
    /// `None` without trades.
    pub win_rate: Option<f64>,

    /// Profit factor (`gross_profit / gross_loss`), `None` without a losing
    /// trade.
    pub profit_factor: Option<f64>,

    /// Total number of completed trades.
    pub total_trades: usize,

    /// Kelly Criterion: optimal capital fraction to risk per trade, `None`
    /// without both a winning and a losing trade.
    pub kelly_criterion: Option<f64>,

    /// System Quality Number, `None` when it has no finite value.
    pub sqn: Option<f64>,

    /// Expectancy in dollar terms per trade, `None` without trades.
    pub expectancy: Option<f64>,

    /// Omega Ratio, `None` when no bar has a negative return.
    pub omega_ratio: Option<f64>,

    /// Time in market as a fraction (0.0 to 1.0).
    pub time_in_market: f64,

    /// The score on the metric used to rank the comparison, `None` when the
    /// metric has no finite value. Such a row ranks above every finite score
    /// when the ratio is unbounded in its favour (a profit factor with wins
    /// and no losses) and below every one otherwise (no trades).
    pub rank_score: Option<f64>,

    /// 1-based rank within the comparison (1 = best).
    pub rank: usize,
}

impl ComparisonRow {
    fn from_result(label: &str, result: &BacktestResult, metric: OptimizeMetric) -> Self {
        let m = &result.metrics;
        let rank_score = metric.value(result);
        ComparisonRow {
            label: label.to_owned(),
            strategy_name: result.strategy_name.clone(),
            symbol: result.symbol.clone(),
            total_return: m.total_return,
            annualized_return: m.annualized_return,
            sharpe_ratio: m.sharpe_ratio,
            sortino_ratio: m.sortino_ratio,
            calmar_ratio: m.calmar_ratio,
            max_drawdown: m.max_drawdown,
            win_rate: m.win_rate,
            profit_factor: m.profit_factor,
            total_trades: m.total_trades,
            kelly_criterion: m.kelly_criterion,
            sqn: m.sqn,
            expectancy: m.expectancy,
            omega_ratio: m.omega_ratio,
            time_in_market: m.time_in_market,
            rank_score,
            // placeholder; assigned after sorting
            rank: 0,
        }
    }
}

// ── BacktestComparison (builder) ──────────────────────────────────────────────

/// Builder that accumulates [`BacktestResult`]s and ranks them.
///
/// # Ordering
///
/// Call [`ranked_by`](BacktestComparison::ranked_by) to produce a
/// [`ComparisonReport`] sorted best-first by the chosen [`OptimizeMetric`].
#[derive(Debug, Default)]
pub struct BacktestComparison {
    entries: Vec<(String, BacktestResult)>,
}

impl BacktestComparison {
    /// Create an empty comparison.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a labelled backtest result.
    ///
    /// The `label` is an arbitrary human-readable name (e.g. `"SMA 10/50"`).
    /// It does not have to match the strategy's internal name.
    pub fn add(mut self, label: impl Into<String>, result: BacktestResult) -> Self {
        self.entries.push((label.into(), result));
        self
    }

    /// Rank all added results by `metric` and return a [`ComparisonReport`].
    ///
    /// Results are sorted best-first (highest score wins for all metrics
    /// except [`OptimizeMetric::MinDrawdown`], which is already negated
    /// internally so that a lower drawdown yields a higher score).
    pub fn ranked_by(self, metric: OptimizeMetric) -> ComparisonReport {
        let mut scored: Vec<(f64, ComparisonRow)> = self
            .entries
            .iter()
            .map(|(label, result)| {
                (
                    metric.score(result),
                    ComparisonRow::from_result(label, result, metric),
                )
            })
            .collect();

        // Sort best-first; use total_return as a tie-breaker.
        scored.sort_by(|(score_a, a), (score_b, b)| {
            score_b
                .total_cmp(score_a)
                .then_with(|| b.total_return.total_cmp(&a.total_return))
        });

        let rows = scored
            .into_iter()
            .enumerate()
            .map(|(idx, (_, row))| ComparisonRow {
                rank: idx + 1,
                ..row
            })
            .collect();

        ComparisonReport { rows, metric }
    }
}

// ── ComparisonReport ──────────────────────────────────────────────────────────

/// Ranked comparison of multiple backtest results produced by
/// [`BacktestComparison::ranked_by`].
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonReport {
    /// Rows sorted best-first by the chosen metric.
    pub rows: Vec<ComparisonRow>,
    /// The metric used for ranking.
    pub metric: OptimizeMetric,
}

impl ComparisonReport {
    /// Label of the best-performing strategy.
    ///
    /// `None` when the report contains no entries.
    pub fn winner(&self) -> Option<&str> {
        self.rows.first().map(|r| r.label.as_str())
    }

    /// All rows sorted best-first (rank 1 = winner).
    pub fn table(&self) -> &[ComparisonRow] {
        &self.rows
    }

    /// Returns the row for the winning strategy, if any.
    pub fn winner_row(&self) -> Option<&ComparisonRow> {
        self.rows.first()
    }

    /// Returns the number of strategies in the comparison.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Returns `true` when no results were added.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BacktestConfig,
        optimizer::OptimizeMetric,
        result::{BacktestResult, EquityPoint, PerformanceMetrics},
    };

    /// Build a minimal `PerformanceMetrics` with only the fields under test set.
    fn metrics_with(total_return: f64, sharpe_ratio: f64, max_drawdown: f64) -> PerformanceMetrics {
        PerformanceMetrics {
            total_return,
            annualized_return: Some(total_return),
            annualized_volatility: None,
            sharpe_ratio: Some(sharpe_ratio),
            sortino_ratio: Some(0.0),
            calmar_ratio: Some(0.0),
            max_drawdown,
            max_drawdown_bars: 0,
            win_rate: None,
            profit_factor: Some(1.0),
            avg_trade_return: None,
            avg_win_return: None,
            avg_loss_return: None,
            payoff_ratio: None,
            avg_trade_duration_secs: None,
            total_trades: 1,
            winning_trades: 1,
            losing_trades: 0,
            largest_win: None,
            largest_loss: None,
            max_consecutive_wins: 0,
            max_consecutive_losses: 0,
            total_commission: 0.0,
            total_financing_cost: 0.0,
            long_trades: 1,
            short_trades: 0,
            total_signals: 1,
            executed_signals: 1,
            avg_win_duration_secs: None,
            avg_loss_duration_secs: None,
            time_in_market: 0.5,
            max_idle_secs: 0,
            total_dividend_income: 0.0,
            kelly_criterion: Some(0.0),
            sqn: None,
            expectancy: None,
            omega_ratio: Some(1.0),
            tail_ratio: Some(1.0),
            recovery_factor: Some(1.0),
            ulcer_index_percent: 0.0,
            martin_ratio: Some(0.0),
        }
    }

    fn make_result(strategy_name: &str, total_return: f64, sharpe: f64, dd: f64) -> BacktestResult {
        BacktestResult {
            symbol: "TEST".to_owned(),
            strategy_name: strategy_name.to_owned(),
            config: BacktestConfig::default(),
            start_timestamp: 0,
            end_timestamp: 1_000_000,
            initial_capital: 10_000.0,
            final_equity: 10_000.0 * (1.0 + total_return),
            metrics: metrics_with(total_return, sharpe, dd),
            trades: vec![],
            equity_curve: vec![EquityPoint {
                timestamp: 0,
                equity: 10_000.0,
                drawdown: 0.0,
            }],
            signals: vec![],
            open_position: None,
            benchmark: None,
            diagnostics: vec![],
            max_leverage_used: 0.0,
        }
    }

    #[test]
    fn a_short_gain_whose_annual_rate_overflows_ranks_first_by_calmar() {
        let mut fast = make_result("fast", 0.2, 1.0, 0.05);
        fast.metrics.annualized_return = None;
        fast.metrics.calmar_ratio = None;
        fast.equity_curve = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10_000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 7_200,
                equity: 12_000.0,
                drawdown: 0.0,
            },
        ];
        let mut losing = make_result("losing", -0.1, 0.5, 0.2);
        losing.metrics.calmar_ratio = Some(-0.5);

        let report = BacktestComparison::new()
            .add("losing", losing)
            .add("fast", fast)
            .ranked_by(OptimizeMetric::CalmarRatio);

        assert_eq!(report.winner(), Some("fast"));
    }

    #[test]
    fn empty_comparison() {
        let report = BacktestComparison::new().ranked_by(OptimizeMetric::SharpeRatio);
        assert!(report.is_empty());
        assert_eq!(report.winner(), None);
        assert!(report.winner_row().is_none());
        assert_eq!(report.table().len(), 0);
    }

    #[test]
    fn single_entry_is_winner() {
        let result = make_result("SMA", 0.1, 1.5, 0.05);
        let report = BacktestComparison::new()
            .add("SMA 10/50", result)
            .ranked_by(OptimizeMetric::SharpeRatio);

        assert_eq!(report.winner(), Some("SMA 10/50"));
        assert_eq!(report.len(), 1);
        assert_eq!(report.table()[0].rank, 1);
    }

    #[test]
    fn ranked_by_sharpe() {
        let r1 = make_result("SMA", 0.1, 0.8, 0.10);
        let r2 = make_result("MACD", 0.15, 1.5, 0.12);
        let r3 = make_result("RSI", 0.05, 1.2, 0.08);

        let report = BacktestComparison::new()
            .add("SMA 10/50", r1)
            .add("MACD Signal", r2)
            .add("RSI Mean Rev", r3)
            .ranked_by(OptimizeMetric::SharpeRatio);

        assert_eq!(report.winner(), Some("MACD Signal"));
        let table = report.table();
        assert_eq!(table[0].label, "MACD Signal");
        assert_eq!(table[1].label, "RSI Mean Rev");
        assert_eq!(table[2].label, "SMA 10/50");
        assert_eq!(table[0].rank, 1);
        assert_eq!(table[1].rank, 2);
        assert_eq!(table[2].rank, 3);
    }

    #[test]
    fn ranked_by_total_return() {
        let r1 = make_result("SMA", 0.1, 0.8, 0.10);
        let r2 = make_result("MACD", 0.25, 0.6, 0.20);

        let report = BacktestComparison::new()
            .add("SMA", r1)
            .add("MACD", r2)
            .ranked_by(OptimizeMetric::TotalReturn);

        assert_eq!(report.winner(), Some("MACD"));
    }

    #[test]
    fn ranked_by_min_drawdown() {
        // Lower drawdown should rank higher.
        let r1 = make_result("SMA", 0.1, 0.8, 0.20);
        let r2 = make_result("MACD", 0.1, 0.8, 0.05);

        let report = BacktestComparison::new()
            .add("High DD", r1)
            .add("Low DD", r2)
            .ranked_by(OptimizeMetric::MinDrawdown);

        assert_eq!(report.winner(), Some("Low DD"));
    }

    #[test]
    fn tie_broken_by_total_return() {
        // Both have identical Sharpe; higher return should win.
        let r1 = make_result("A", 0.2, 1.0, 0.10);
        let r2 = make_result("B", 0.05, 1.0, 0.10);

        let report = BacktestComparison::new()
            .add("A", r1)
            .add("B", r2)
            .ranked_by(OptimizeMetric::SharpeRatio);

        assert_eq!(report.winner(), Some("A"));
    }

    #[test]
    fn table_returns_all_rows() {
        let n = 5;
        let mut comparison = BacktestComparison::new();
        for i in 0..n {
            comparison = comparison.add(
                format!("Strategy {i}"),
                make_result(&format!("S{i}"), i as f64 * 0.02, i as f64 * 0.5, 0.1),
            );
        }
        let report = comparison.ranked_by(OptimizeMetric::SharpeRatio);
        assert_eq!(report.table().len(), n);
        assert_eq!(report.len(), n);
    }

    #[test]
    fn row_fields_populated_correctly() {
        let result = make_result("SMA", 0.12, 1.3, 0.07);
        let report = BacktestComparison::new()
            .add("My Strategy", result)
            .ranked_by(OptimizeMetric::SharpeRatio);

        let row = &report.table()[0];
        assert_eq!(row.label, "My Strategy");
        assert_eq!(row.strategy_name, "SMA");
        assert_eq!(row.symbol, "TEST");
        assert!((row.total_return - 0.12).abs() < 1e-10);
        assert!((row.sharpe_ratio.unwrap() - 1.3).abs() < 1e-10);
        assert!((row.max_drawdown - 0.07).abs() < 1e-10);
        assert_eq!(row.rank, 1);
    }

    #[test]
    fn unbounded_profit_factor_ranks_first() {
        let mut bounded = make_result("SMA", 0.2, 1.0, 0.1);
        bounded.metrics.profit_factor = Some(50.0);
        let mut unbounded = make_result("RSI", 0.1, 1.0, 0.1);
        unbounded.metrics.profit_factor = None;

        let report = BacktestComparison::new()
            .add("bounded", bounded)
            .add("unbounded", unbounded)
            .ranked_by(OptimizeMetric::ProfitFactor);

        assert_eq!(report.winner(), Some("unbounded"));
        assert_eq!(report.table()[0].rank_score, None);
        assert_eq!(report.table()[1].rank_score, Some(50.0));
    }

    #[test]
    fn unbounded_sharpe_ranks_first() {
        let bounded = make_result("SMA", 0.2, 3.0, 0.1);
        let mut unbounded = make_result("RSI", 0.1, 0.0, 0.0);
        unbounded.metrics.sharpe_ratio = None;
        unbounded.equity_curve = [10_000.0, 10_100.0, 10_201.0]
            .into_iter()
            .enumerate()
            .map(|(i, equity)| EquityPoint {
                timestamp: i as i64,
                equity,
                drawdown: 0.0,
            })
            .collect();

        let report = BacktestComparison::new()
            .add("bounded", bounded)
            .add("unbounded", unbounded)
            .ranked_by(OptimizeMetric::SharpeRatio);

        assert_eq!(report.winner(), Some("unbounded"));
        assert_eq!(report.table()[0].sharpe_ratio, None);
        assert_eq!(report.table()[1].rank_score, Some(3.0));
    }

    #[test]
    fn a_profit_factor_with_no_trades_ranks_last() {
        let mut traded = make_result("SMA", 0.0, 1.0, 0.1);
        traded.metrics.profit_factor = Some(0.5);
        let mut idle = make_result("RSI", 0.0, 1.0, 0.0);
        idle.metrics.profit_factor = None;
        idle.metrics.winning_trades = 0;
        idle.metrics.total_trades = 0;

        let report = BacktestComparison::new()
            .add("idle", idle)
            .add("traded", traded)
            .ranked_by(OptimizeMetric::ProfitFactor);

        assert_eq!(report.winner(), Some("traded"));
        assert_eq!(report.table()[1].rank_score, None);
    }
}
