use serde::{Deserialize, Serialize};

use super::EquityPoint;
use super::stats::{
    Drawdowns, RiskRatios, analyze_trades, calculate_consecutive, calculate_drawdowns,
    calculate_kelly, calculate_max_idle_secs, calculate_omega_ratio, calculate_periodic_returns,
    calculate_risk_ratios, calculate_sqn, calculate_tail_ratio, calculate_time_in_market,
    calculate_ulcer_index, calculate_win_loss_durations, years_spanned,
};
use crate::position::{Position, Trade};

/// Performance metrics summary
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "dataframe",
    derive(finance_query_types::ToDataFrame),
    dataframe(crate = "finance_query_types")
)]
pub struct PerformanceMetrics {
    /// Total return as a fraction (`0.1652` means +16.52%).
    pub total_return: f64,

    /// Annualized return as a fraction (`0.1652` means +16.52%).
    ///
    /// Compounds `total_return` over the calendar time between the first and
    /// last equity points, `(1 + total_return)^(1 / years) - 1` with `years`
    /// in 365.25-day years, so it does not depend on `bars_per_year`. A span
    /// shorter than a year is extrapolated by the same formula: +5% over one
    /// month reports about `0.796`. Period breakdowns such as
    /// [`BacktestResult::by_year`](super::BacktestResult::by_year) report
    /// `None` for a slice shorter than half a year.
    ///
    /// `None` when the curve spans no time or the compounded rate overflows
    /// `f64`, which a large gain over a very short span does (20% over two
    /// hours compounds past `f64::MAX`). A loss never overflows: it tends to
    /// `-1.0`.
    pub annualized_return: Option<f64>,

    /// Annualised volatility as a fraction: the sample standard deviation of
    /// bar returns times `sqrt(bars_per_year)`.
    ///
    /// `None` with fewer than two bar returns.
    pub annualized_volatility: Option<f64>,

    /// Sharpe ratio (uses the configured `risk_free_rate`).
    ///
    /// `None` when it has no finite value: fewer than two periodic returns, or
    /// zero volatility.
    pub sharpe_ratio: Option<f64>,

    /// Sortino ratio: mean excess return over the downside deviation
    /// `sqrt(sum(min(r - rf, 0)^2) / n)` across all `n` bar returns, annualised
    /// by `sqrt(bars_per_year)`.
    ///
    /// `None` when it has no finite value: fewer than two periodic returns, or
    /// no return below the risk-free rate.
    pub sortino_ratio: Option<f64>,

    /// Maximum drawdown as a fraction (0.0 to 1.0).
    ///
    /// A value of `0.2` means the equity fell 20% from its peak at most. A
    /// single-symbol run stops when equity reaches zero at a finite, positive
    /// close, closing any open position at that bar's close and flooring
    /// equity at zero, so a ruined account reports `1.0` and `diagnostics`
    /// says when it happened. The equity curve continues at zero through the
    /// last bar.
    pub max_drawdown: f64,

    /// Longest drawdown in bars (not calendar time): consecutive bars from a
    /// peak until full recovery.
    pub max_drawdown_bars: usize,

    /// Win rate as a fraction (0.0-1.0): `winning_trades / total_trades`.
    ///
    /// The denominator is `total_trades`, which includes break-even trades
    /// (`pnl == 0.0`).  Break-even trades are neither wins nor losses, so they
    /// reduce the win rate without appearing in `winning_trades` or
    /// `losing_trades`. `None` without trades.
    pub win_rate: Option<f64>,

    /// Profit factor: `gross_profit / gross_loss`.
    ///
    /// `None` when there is no losing trade: unbounded with a profitable
    /// trade, undefined without one.
    pub profit_factor: Option<f64>,

    /// Average trade return as a fraction (see `Trade::net_return`), `None`
    /// without trades.
    pub avg_trade_return: Option<f64>,

    /// Average winning trade return as a fraction, `None` without a winning
    /// trade.
    pub avg_win_return: Option<f64>,

    /// Average losing trade return as a fraction (negative), `None` without a
    /// losing trade.
    pub avg_loss_return: Option<f64>,

    /// Payoff ratio: `avg_win_return / abs(avg_loss_return)`.
    ///
    /// `None` without a winning and a losing trade.
    pub payoff_ratio: Option<f64>,

    /// Average trade duration in seconds, `None` without trades.
    pub avg_trade_duration_secs: Option<f64>,

    /// Total number of trades.
    ///
    /// Each scale-out partial exit is its own trade, so one position can
    /// contribute several here and to every per-trade statistic.
    pub total_trades: usize,

    /// Number of winning trades (`pnl > 0.0`).
    ///
    /// Break-even trades (`pnl == 0.0`) are counted in neither `winning_trades`
    /// nor `losing_trades`, so `winning_trades + losing_trades <= total_trades`.
    pub winning_trades: usize,

    /// Number of losing trades (`pnl < 0.0`).
    ///
    /// Break-even trades (`pnl == 0.0`) are counted in neither `winning_trades`
    /// nor `losing_trades`. See [`winning_trades`](Self::winning_trades).
    pub losing_trades: usize,

    /// Largest winning trade P&L, `None` without a winning trade.
    pub largest_win: Option<f64>,

    /// Largest losing trade P&L (negative), `None` without a losing trade.
    pub largest_loss: Option<f64>,

    /// Maximum consecutive wins
    pub max_consecutive_wins: usize,

    /// Maximum consecutive losses
    pub max_consecutive_losses: usize,

    /// Calmar ratio: `annualized_return / max_drawdown`.
    ///
    /// `None` when max drawdown is zero or `annualized_return` is `None`.
    /// Ranking by Calmar puts a `None` from an overflowing positive
    /// `annualized_return` above every finite value.
    pub calmar_ratio: Option<f64>,

    /// Total commission paid
    pub total_commission: f64,

    /// Total cost of borrowed capital over the run: short borrow fees and
    /// margin interest. Already subtracted from each trade's P&L, and includes
    /// what a still-open position has accrued so far.
    #[serde(default)]
    pub total_financing_cost: f64,

    /// Number of long trades
    pub long_trades: usize,

    /// Number of short trades
    pub short_trades: usize,

    /// Total signals generated
    pub total_signals: usize,

    /// Signals that were executed
    pub executed_signals: usize,

    /// Average duration of winning trades in seconds, `None` without a
    /// winning trade.
    pub avg_win_duration_secs: Option<f64>,

    /// Average duration of losing trades in seconds, `None` without a losing
    /// trade.
    pub avg_loss_duration_secs: Option<f64>,

    /// Fraction of backtest time spent with an open position (0.0-1.0)
    pub time_in_market: f64,

    /// Longest period with no position open, in seconds (0 if fewer than 2
    /// positions). Overlapping positions, across symbols in a portfolio, count
    /// as held, and so does one still open at the end.
    pub max_idle_secs: i64,

    /// Total dividend income received across all trades
    pub total_dividend_income: f64,

    /// Kelly Criterion: optimal fraction of capital to risk per trade.
    ///
    /// Computed as `W - (1 - W) / R` where `R` is `avg_win_return /
    /// abs(avg_loss_return)` and `W` is the win rate over decisive
    /// (non-break-even) trades, unlike [`win_rate`](Self::win_rate) which is
    /// diluted by break-even trades. A positive value suggests the strategy
    /// has an edge; a negative value suggests it does not. Values above 1
    /// indicate extreme edge (rare in practice). `None` unless there is at
    /// least one winning and one losing trade.
    pub kelly_criterion: Option<f64>,

    /// Van Tharp's System Quality Number.
    ///
    /// `SQN = (mean_R / std_R) * sqrt(n_trades)` where `R` is the
    /// distribution of per-trade returns. Interpretation:
    /// `>1.6` = below average, `>2.0` = average, `>2.5` = good,
    /// `>3.0` = excellent, `>5.0` = superb, `>7.0` = holy grail.
    /// `None` when fewer than 2 trades exist or every trade return is
    /// identical (zero deviation).
    ///
    /// Note: Van Tharp's original definition uses *R-multiples*
    /// (profit/loss normalised by initial risk per trade, i.e. entry-to-stop
    /// distance). Since the engine does not track per-trade initial risk,
    /// this implementation uses `net_return` as a proxy. Values will
    /// therefore not match Van Tharp's published benchmarks exactly.
    /// At least 30 trades are recommended for statistical reliability.
    pub sqn: Option<f64>,

    /// Expectancy: expected profit per trade in dollar terms.
    ///
    /// `P(win) × avg_win_dollar + P(loss) × avg_loss_dollar` where each
    /// probability is computed independently (`winning_trades / total` and
    /// `losing_trades / total`). Unlike `avg_trade_return` (which is a
    /// fraction), this gives the expected monetary gain or loss per trade
    /// in the same currency as `initial_capital`. A positive value means the
    /// strategy has a statistical edge; e.g. `+$25` means you expect to make
    /// $25 on average per trade taken. `None` without trades.
    pub expectancy: Option<f64>,

    /// Omega Ratio: probability-weighted ratio of gains to losses.
    ///
    /// `Σ max(r, 0) / Σ max(-r, 0)` computed over bar-by-bar periodic
    /// returns from the equity curve (consistent with Sharpe/Sortino),
    /// using a threshold of `0.0`. More general than Sharpe, since it considers the
    /// full return distribution rather than only mean and standard deviation.
    /// `None` when no bar has a negative return.
    pub omega_ratio: Option<f64>,

    /// Tail Ratio: ratio of right tail to left tail of trade returns.
    ///
    /// `abs(p95) / abs(p5)` of the trade return distribution, each percentile
    /// interpolated linearly at the 0-based rank `p × (n - 1)`.
    /// A value `>1` means large wins are more extreme than large losses
    /// (favourable asymmetry). `None` when fewer than 2 trades exist or the
    /// 5th-percentile return is zero.
    ///
    /// Note: Reliable interpretation requires at least ~20 trades;
    /// with fewer trades the percentile estimates are dominated by
    /// individual outliers.
    pub tail_ratio: Option<f64>,

    /// Recovery Factor: net profit over the largest peak-to-trough drawdown,
    /// both in currency.
    ///
    /// `(final_equity - initial_capital) / max(peak - equity)` over the equity
    /// curve. Start 10,000, peak 20,000, trough 15,000 and end 18,000 gives
    /// `8,000 / 5,000 = 1.6`. `None` when there is no drawdown.
    pub recovery_factor: Option<f64>,

    /// Ulcer Index: root-mean-square of drawdown depth across all bars,
    /// expressed as a percentage (0 to 100), consistent with backtesting.py
    /// and Peter Martin's original 1987 definition. It is the only 0 to 100 value
    /// among the metrics; every other return or drawdown is a fraction.
    ///
    /// `sqrt(mean((drawdown × 100)²))` computed from the equity curve.
    /// Unlike max drawdown, it penalises both depth and duration: a long
    /// shallow drawdown scores higher than a brief deep one. A lower value
    /// indicates a smoother equity curve.
    pub ulcer_index_percent: f64,

    /// Martin Ratio (Ulcer Performance Index, Martin and McCann 1989): excess
    /// annualised return per unit of Ulcer Index risk.
    ///
    /// `(annualized_return - risk_free_rate) * 100 / ulcer_index_percent`, so numerator
    /// and denominator are both in percentage units. Analogous to
    /// the Sharpe Ratio but uses the Ulcer Index as the risk measure,
    /// penalising prolonged drawdowns more heavily than short-term volatility.
    /// `None` when the Ulcer Index is zero or `annualized_return` is `None`.
    pub martin_ratio: Option<f64>,
}

impl PerformanceMetrics {
    /// Construct the result of a flat equity curve with no trades: every ratio
    /// is `None` (each is 0/0) and every count and sum is zero.
    pub(super) fn empty(
        initial_capital: f64,
        equity_curve: &[EquityPoint],
        total_signals: usize,
        executed_signals: usize,
    ) -> Self {
        let final_equity = equity_curve
            .last()
            .map(|e| e.equity)
            .unwrap_or(initial_capital);
        // A portfolio symbol allocated nothing starts and ends with zero capital.
        let total_return = if initial_capital > 0.0 {
            (final_equity / initial_capital) - 1.0
        } else {
            0.0
        };
        Self {
            total_return,
            annualized_return: (years_spanned(equity_curve) > 0.0).then_some(0.0),
            annualized_volatility: (equity_curve.len() > 2).then_some(0.0),
            sharpe_ratio: None,
            sortino_ratio: None,
            max_drawdown: 0.0,
            max_drawdown_bars: 0,
            win_rate: None,
            profit_factor: None,
            avg_trade_return: None,
            avg_win_return: None,
            avg_loss_return: None,
            payoff_ratio: None,
            avg_trade_duration_secs: None,
            total_trades: 0,
            winning_trades: 0,
            losing_trades: 0,
            largest_win: None,
            largest_loss: None,
            max_consecutive_wins: 0,
            max_consecutive_losses: 0,
            calmar_ratio: None,
            total_commission: 0.0,
            total_financing_cost: 0.0,
            long_trades: 0,
            short_trades: 0,
            total_signals,
            executed_signals,
            avg_win_duration_secs: None,
            avg_loss_duration_secs: None,
            time_in_market: 0.0,
            max_idle_secs: 0,
            total_dividend_income: 0.0,
            kelly_criterion: None,
            sqn: None,
            expectancy: None,
            omega_ratio: None,
            tail_ratio: None,
            recovery_factor: None,
            ulcer_index_percent: 0.0,
            martin_ratio: None,
        }
    }

    /// Add the costs and income a still-open position has accrued, which no
    /// trade carries yet.
    pub(crate) fn add_open_position_totals(&mut self, pos: &Position) {
        self.total_financing_cost += pos.financing_cost_accrued;
        self.total_dividend_income += pos.dividend_income;
        self.total_commission += pos.entry_commission;
    }

    /// Add the span a still-open position has held since its last logged exit
    /// to `time_in_market`, over the `first`..`last` timestamps of the run.
    pub(crate) fn add_open_position_time(
        &mut self,
        pos: &Position,
        trades: &[Trade],
        first: i64,
        last: i64,
    ) {
        if last <= first {
            return;
        }
        let open_span = (last - last_logged_exit(pos, trades).max(first)).max(0) as f64;
        self.time_in_market = (self.time_in_market + open_span / (last - first) as f64).min(1.0);
    }

    /// Add the span a still-open position has held from its last logged exit
    /// until `held_to` to `time_in_market`, as a share of `run_span` seconds.
    pub(crate) fn add_open_position_span(
        &mut self,
        pos: &Position,
        trades: &[Trade],
        held_to: i64,
        run_span: i64,
    ) {
        if run_span <= 0 {
            return;
        }
        let open_span = (held_to - last_logged_exit(pos, trades)).max(0) as f64;
        self.time_in_market = (self.time_in_market + open_span / run_span as f64).min(1.0);
    }

    /// Recompute `max_idle_secs` from `trades` with positions still open at
    /// the end held over their `(entry, held_to)` spans.
    pub(crate) fn add_open_position_idle(&mut self, trades: &[Trade], open_spans: &[(i64, i64)]) {
        self.max_idle_secs = calculate_max_idle_secs(trades, open_spans);
    }

    /// Calculate performance metrics from trades and equity curve.
    ///
    /// `risk_free_rate` is the annual rate (e.g. `0.05` for 5%). It is
    /// converted to a per-bar rate internally before computing Sharpe/Sortino.
    ///
    /// `bars_per_year` annualises the per-bar Sharpe and Sortino and the
    /// risk-free rate (e.g. `252.0` for daily US equity bars, `365.0` for daily
    /// bars that trade every day). The annualised return uses the curve's
    /// timestamps instead.
    pub(crate) fn calculate(
        trades: &[Trade],
        equity_curve: &[EquityPoint],
        initial_capital: f64,
        total_signals: usize,
        executed_signals: usize,
        risk_free_rate: f64,
        bars_per_year: f64,
    ) -> Self {
        // Total return
        let final_equity = equity_curve
            .last()
            .map(|e| e.equity)
            .unwrap_or(initial_capital);

        // Zero drawdown with both endpoints at initial capital means a flat
        // curve: any excursion draws down or moves an endpoint. Flat with no
        // trades leaves every ratio undefined, so skip the risk block.
        if trades.is_empty()
            && risk_free_rate >= 0.0
            && final_equity == initial_capital
            && equity_curve
                .first()
                .is_none_or(|f| f.equity == initial_capital)
            && equity_curve.iter().all(|e| e.drawdown == 0.0)
        {
            return Self::empty(
                initial_capital,
                equity_curve,
                total_signals,
                executed_signals,
            );
        }

        let total_trades = trades.len();
        let stats = analyze_trades(trades);
        let Drawdowns {
            fraction: max_drawdown,
            amount: max_drawdown_amount,
            bars: max_drawdown_bars,
        } = calculate_drawdowns(equity_curve, initial_capital);

        let total_return = (final_equity / initial_capital) - 1.0;

        let years = years_spanned(equity_curve);
        let growth = final_equity / initial_capital;
        let annualized_return = (years > 0.0)
            .then(|| {
                if growth <= 0.0 {
                    -1.0
                } else {
                    growth.powf(1.0 / years) - 1.0
                }
            })
            .filter(|r| r.is_finite());

        // Sharpe and Sortino ratios (computed in one pass over shared excess returns)
        let returns: Vec<f64> = calculate_periodic_returns(equity_curve);
        let RiskRatios {
            volatility: annualized_volatility,
            sharpe: sharpe_ratio,
            sortino: sortino_ratio,
        } = calculate_risk_ratios(&returns, risk_free_rate, bars_per_year);

        let calmar_ratio = annualized_return
            .filter(|_| max_drawdown > 0.0)
            .map(|r| r / max_drawdown);

        // Omega uses the same bar-by-bar returns as Sharpe/Sortino; per-trade
        // returns vary by holding period and are incomparable across strategies.
        let omega_ratio = calculate_omega_ratio(&returns);
        let recovery_factor = (max_drawdown_amount > 0.0)
            .then_some((final_equity - initial_capital) / max_drawdown_amount);
        // ulcer_index is already in percentage units (see calculate_ulcer_index).
        let ulcer_index = calculate_ulcer_index(equity_curve);
        let martin_ratio = annualized_return
            .filter(|_| ulcer_index > 0.0)
            .map(|r| (r - risk_free_rate) * 100.0 / ulcer_index);

        if total_trades == 0 {
            return Self {
                total_return,
                annualized_return,
                annualized_volatility,
                sharpe_ratio,
                sortino_ratio,
                max_drawdown,
                max_drawdown_bars,
                win_rate: None,
                profit_factor: None,
                avg_trade_return: None,
                avg_win_return: None,
                avg_loss_return: None,
                payoff_ratio: None,
                avg_trade_duration_secs: None,
                total_trades: 0,
                winning_trades: 0,
                losing_trades: 0,
                largest_win: None,
                largest_loss: None,
                max_consecutive_wins: 0,
                max_consecutive_losses: 0,
                calmar_ratio,
                total_commission: 0.0,
                total_financing_cost: 0.0,
                long_trades: 0,
                short_trades: 0,
                total_signals,
                executed_signals,
                avg_win_duration_secs: None,
                avg_loss_duration_secs: None,
                time_in_market: 0.0,
                max_idle_secs: 0,
                total_dividend_income: 0.0,
                kelly_criterion: None,
                sqn: None,
                expectancy: None,
                omega_ratio,
                tail_ratio: None,
                recovery_factor,
                ulcer_index_percent: ulcer_index,
                martin_ratio,
            };
        }

        let win_rate = stats.winning_trades as f64 / total_trades as f64;

        let profit_factor =
            (stats.gross_loss > 0.0).then_some(stats.gross_profit / stats.gross_loss);

        let avg_trade_return = stats.total_return_sum / total_trades as f64;

        let avg_win_return = (!stats.winning_returns.is_empty()).then(|| {
            stats.winning_returns.iter().sum::<f64>() / stats.winning_returns.len() as f64
        });

        let avg_loss_return = (!stats.losing_returns.is_empty())
            .then(|| stats.losing_returns.iter().sum::<f64>() / stats.losing_returns.len() as f64);

        let payoff_ratio = avg_win_return
            .zip(avg_loss_return)
            .map(|(win, loss)| win / loss.abs());

        let avg_trade_duration_secs = stats.total_duration as f64 / total_trades as f64;

        // Consecutive wins/losses
        let (max_consecutive_wins, max_consecutive_losses) = calculate_consecutive(trades);

        // Trade duration analysis
        let (avg_win_duration_secs, avg_loss_duration_secs) = calculate_win_loss_durations(trades);
        let time_in_market = calculate_time_in_market(trades, equity_curve);
        let max_idle_secs = calculate_max_idle_secs(trades, &[]);

        // Extended metrics
        let decisive_trades = stats.winning_trades + stats.losing_trades;
        let kelly_win_rate = if decisive_trades > 0 {
            stats.winning_trades as f64 / decisive_trades as f64
        } else {
            0.0
        };
        let kelly_criterion = avg_win_return
            .zip(avg_loss_return)
            .and_then(|(win, loss)| calculate_kelly(kelly_win_rate, win, loss));
        let sqn = calculate_sqn(&stats.all_returns);
        // Dollar expectancy: expected profit per trade in the same currency as
        // initial_capital. This is distinct from avg_trade_return (which
        // is a fraction). Break-even trades reduce both probabilities without
        // contributing to either avg, so each outcome is weighted independently.
        let loss_rate = stats.losing_trades as f64 / total_trades as f64;
        let avg_win_dollar = if stats.winning_trades > 0 {
            stats.gross_profit / stats.winning_trades as f64
        } else {
            0.0
        };
        let avg_loss_dollar = if stats.losing_trades > 0 {
            -(stats.gross_loss / stats.losing_trades as f64)
        } else {
            0.0
        };
        let expectancy = win_rate * avg_win_dollar + loss_rate * avg_loss_dollar;
        let tail_ratio = calculate_tail_ratio(&stats.all_returns);

        Self {
            total_return,
            annualized_return,
            annualized_volatility,
            sharpe_ratio,
            sortino_ratio,
            max_drawdown,
            max_drawdown_bars,
            win_rate: Some(win_rate),
            profit_factor,
            avg_trade_return: Some(avg_trade_return),
            avg_win_return,
            avg_loss_return,
            payoff_ratio,
            avg_trade_duration_secs: Some(avg_trade_duration_secs),
            total_trades,
            winning_trades: stats.winning_trades,
            losing_trades: stats.losing_trades,
            largest_win: (stats.winning_trades > 0).then_some(stats.largest_win),
            largest_loss: (stats.losing_trades > 0).then_some(stats.largest_loss),
            max_consecutive_wins,
            max_consecutive_losses,
            calmar_ratio,
            total_commission: stats.total_commission,
            total_financing_cost: stats.total_financing_cost,
            long_trades: stats.long_trades,
            short_trades: stats.short_trades,
            total_signals,
            executed_signals,
            avg_win_duration_secs,
            avg_loss_duration_secs,
            time_in_market,
            max_idle_secs,
            total_dividend_income: stats.total_dividend_income,
            kelly_criterion,
            sqn,
            expectancy: Some(expectancy),
            omega_ratio,
            tail_ratio,
            recovery_factor,
            ulcer_index_percent: ulcer_index,
            martin_ratio,
        }
    }
}

/// The latest exit of a trade scaled out of `pos`, or its entry if none was.
fn last_logged_exit(pos: &Position, trades: &[Trade]) -> i64 {
    trades
        .iter()
        .filter(|t| t.entry_timestamp == pos.entry_timestamp)
        .map(|t| t.exit_timestamp)
        .max()
        .unwrap_or(pos.entry_timestamp)
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::make_trade;
    use super::*;

    #[test]
    fn test_metrics_no_trades() {
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 10100.0,
                drawdown: 0.0,
            },
        ];

        let metrics = PerformanceMetrics::calculate(&[], &equity, 10000.0, 0, 0, 0.0, 252.0);

        assert_eq!(metrics.total_trades, 0);
        assert!((metrics.total_return - 0.01).abs() < 1e-4);
        assert_eq!(metrics.win_rate, None);
        assert_eq!(metrics.avg_trade_return, None);
        assert_eq!(metrics.avg_trade_duration_secs, None);
    }

    #[test]
    fn volatility_and_payoff_ratio_from_bar_returns_and_trades() {
        let trades = vec![
            make_trade(300.0, 0.06, true),
            make_trade(-100.0, -0.02, true),
            make_trade(-200.0, -0.04, true),
        ];
        let equity: Vec<EquityPoint> = [10_000.0, 10_200.0, 10_098.0, 10_400.94]
            .into_iter()
            .enumerate()
            .map(|(i, equity)| EquityPoint {
                timestamp: i as i64 * 86_400,
                equity,
                drawdown: 0.0,
            })
            .collect();

        let m = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 3, 3, 0.0, 252.0);

        // Bar returns 0.02, -0.01, 0.03: sample variance 0.00043333.
        let vol = (0.013 / 30.0_f64 * 252.0).sqrt();
        assert!((m.annualized_volatility.unwrap() - vol).abs() < 1e-9);
        assert!((m.payoff_ratio.unwrap() - 2.0).abs() < 1e-12);
    }

    #[test]
    fn averages_without_a_losing_trade_leave_the_loss_side_none() {
        let trades = vec![make_trade(100.0, 0.10, true), make_trade(50.0, 0.04, true)];
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10_000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 100,
                equity: 10_150.0,
                drawdown: 0.0,
            },
        ];

        let metrics = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 2, 2, 0.0, 252.0);
        assert_eq!(metrics.win_rate, Some(1.0));
        assert!((metrics.avg_trade_return.unwrap() - 0.07).abs() < 1e-12);
        assert!((metrics.avg_win_return.unwrap() - 0.07).abs() < 1e-12);
        assert_eq!(metrics.avg_loss_return, None);
        assert_eq!(metrics.payoff_ratio, None);
        assert_eq!(metrics.avg_trade_duration_secs, Some(100.0));
        assert_eq!(metrics.avg_win_duration_secs, Some(100.0));
        assert_eq!(metrics.avg_loss_duration_secs, None);
    }

    #[test]
    fn extremes_and_expectancy_without_a_side_are_none() {
        let trades = vec![make_trade(100.0, 0.10, true), make_trade(50.0, 0.04, true)];
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10_000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 100,
                equity: 10_150.0,
                drawdown: 0.0,
            },
        ];

        let wins = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 2, 2, 0.0, 252.0);
        assert_eq!(wins.largest_win, Some(100.0));
        assert_eq!(wins.largest_loss, None);
        assert_eq!(wins.expectancy, Some(75.0));

        let none = PerformanceMetrics::calculate(&[], &equity, 10_000.0, 0, 0, 0.0, 252.0);
        assert_eq!(none.largest_win, None);
        assert_eq!(none.largest_loss, None);
        assert_eq!(none.expectancy, None);
    }

    #[test]
    fn a_flat_curve_without_trades_has_no_ratio() {
        let equity: Vec<EquityPoint> = (0..3)
            .map(|i| EquityPoint {
                timestamp: i,
                equity: 10_000.0,
                drawdown: 0.0,
            })
            .collect();

        let m = PerformanceMetrics::calculate(&[], &equity, 10_000.0, 0, 0, 0.0, 252.0);

        assert_eq!(m.annualized_return, Some(0.0));
        for ratio in [
            m.sharpe_ratio,
            m.sortino_ratio,
            m.calmar_ratio,
            m.profit_factor,
            m.kelly_criterion,
            m.omega_ratio,
            m.recovery_factor,
            m.martin_ratio,
        ] {
            assert_eq!(ratio, None);
        }
    }

    #[test]
    fn a_losing_run_without_wins_has_no_kelly_and_finite_ratios() {
        let trades = vec![make_trade(-100.0, -0.01, true)];
        let equity: Vec<EquityPoint> = [10_000.0, 9_950.0, 9_900.0]
            .into_iter()
            .enumerate()
            .map(|(i, equity)| EquityPoint {
                timestamp: i as i64,
                equity,
                drawdown: 1.0 - equity / 10_000.0,
            })
            .collect();

        let m = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 1, 1, 0.0, 252.0);

        assert_eq!(m.kelly_criterion, None);
        assert_eq!(m.profit_factor, Some(0.0));
        assert_eq!(m.omega_ratio, Some(0.0));
        assert!((m.recovery_factor.unwrap() - (-0.01 / 0.01)).abs() < 1e-12);
    }

    #[test]
    fn test_metrics_with_trades() {
        let trades = vec![
            make_trade(100.0, 10.0, true), // Win
            make_trade(-50.0, -5.0, true), // Loss
            make_trade(75.0, 7.5, false),  // Win (short)
            make_trade(25.0, 2.5, true),   // Win
        ];

        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 10100.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 2,
                equity: 10050.0,
                drawdown: 0.005,
            },
            EquityPoint {
                timestamp: 3,
                equity: 10125.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 4,
                equity: 10150.0,
                drawdown: 0.0,
            },
        ];

        let metrics = PerformanceMetrics::calculate(&trades, &equity, 10000.0, 10, 4, 0.0, 252.0);

        assert_eq!(metrics.total_trades, 4);
        assert_eq!(metrics.winning_trades, 3);
        assert_eq!(metrics.losing_trades, 1);
        assert!((metrics.win_rate.unwrap() - 0.75).abs() < 0.01);
        assert_eq!(metrics.long_trades, 3);
        assert_eq!(metrics.short_trades, 1);
    }

    #[test]
    fn test_drawdown_ratios_match_percent_formulas() {
        let trade = make_trade(100.0, 0.1, true);
        let year = 31_557_600;
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: year / 2,
                equity: 9500.0,
                drawdown: 0.05,
            },
            EquityPoint {
                timestamp: year,
                equity: 11000.0,
                drawdown: 0.0,
            },
        ];
        let m = PerformanceMetrics::calculate(&[trade], &equity, 10000.0, 1, 1, 0.02, 2.0);
        assert!((m.max_drawdown - 0.05).abs() < 1e-12);
        assert!((m.total_return - 0.1).abs() < 1e-12);
        assert!((m.annualized_return.unwrap() - 0.1).abs() < 1e-12);
        assert!((m.calmar_ratio.unwrap() - 2.0).abs() < 1e-9);
        assert!((m.recovery_factor.unwrap() - 2.0).abs() < 1e-9);
        let ulcer = (25.0f64 / 3.0).sqrt();
        assert!((m.ulcer_index_percent - ulcer).abs() < 1e-9);
        assert!((m.martin_ratio.unwrap() - 8.0 / ulcer).abs() < 1e-9);
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(
            json["ulcerIndexPercent"].as_f64(),
            Some(m.ulcer_index_percent)
        );
        assert_eq!(json["martinRatio"].as_f64(), m.martin_ratio);
        assert!(json.get("serenityRatio").is_none());
    }

    #[test]
    fn annualized_return_compounds_over_the_calendar_span() {
        // Two points four calendar years apart: four years at 10%, whatever
        // bars_per_year says.
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10_000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 4 * 31_557_600,
                equity: 14_641.0,
                drawdown: 0.0,
            },
        ];
        let m = PerformanceMetrics::calculate(&[], &equity, 10_000.0, 0, 0, 0.0, 252.0);
        assert!((m.annualized_return.unwrap() - 0.1).abs() < 1e-12);
    }

    #[test]
    fn recovery_factor_divides_net_profit_by_the_currency_drawdown() {
        let equity: Vec<EquityPoint> = [
            (10_000.0, 0.0),
            (20_000.0, 0.0),
            (15_000.0, 0.25),
            (18_000.0, 0.1),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (equity, drawdown))| EquityPoint {
            timestamp: i as i64,
            equity,
            drawdown,
        })
        .collect();
        let trades = [make_trade(8_000.0, 0.8, true)];
        let m = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 1, 1, 0.0, 252.0);
        assert!((m.recovery_factor.unwrap() - 1.6).abs() < 1e-12);
    }

    #[test]
    fn annualized_return_extrapolates_a_span_under_a_year() {
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10_000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 31_557_600 / 12,
                equity: 10_500.0,
                drawdown: 0.0,
            },
        ];
        let m = PerformanceMetrics::calculate(&[], &equity, 10_000.0, 0, 0, 0.0, 252.0);
        assert!((m.annualized_return.unwrap() - (1.05_f64.powi(12) - 1.0)).abs() < 1e-12);
    }

    #[test]
    fn test_new_metrics_in_calculate() {
        // Mixed trades: 2 wins (+10%, +20%), 1 loss (-5%) with known equity curve
        let trades = vec![
            make_trade(100.0, 10.0, true),
            make_trade(200.0, 20.0, true),
            make_trade(-50.0, -5.0, true),
        ];
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 10100.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 2,
                equity: 10300.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 3,
                equity: 10250.0,
                drawdown: 0.005,
            },
        ];
        let m = PerformanceMetrics::calculate(&trades, &equity, 10000.0, 3, 3, 0.0, 252.0);

        // win_rate=2/3, avg_win=(10+20)/2=15, avg_loss=-5
        // Kelly = 2/3 - (1/3)/(15/5) = 0.6667 - 0.3333/3 = 0.6667 - 0.1111 ≈ 0.5556
        assert!(
            m.kelly_criterion.unwrap() > 0.0,
            "Kelly should be positive for profitable strategy"
        );

        // SQN with 3 trades
        assert!(m.sqn.unwrap().is_finite(), "SQN should be finite");

        // Dollar expectancy: win_rate=2/3, avg_win=$100+$200)/2=$150, avg_loss=-$50
        // = (2/3)*150 + (1/3)*(-50) = 100 - 16.67 ≈ 83.33
        assert!(
            m.expectancy.unwrap() > 0.0,
            "Expectancy should be positive in dollar terms"
        );

        // Omega ratio is computed on periodic equity curve returns, not
        // trade returns, so only check that it is positive or unbounded.
        assert!(m.omega_ratio.is_none_or(|o| o > 0.0 && o.is_finite()));

        // Ulcer index from equity curve (max_drawdown=0.5%)
        assert!(m.ulcer_index_percent >= 0.0);

        // Recovery factor: profitable with non-zero drawdown -> positive
        assert!(m.recovery_factor.unwrap() > 0.0);
    }

    #[test]
    fn profit_factor_with_no_losses_is_unbounded() {
        let trades = vec![make_trade(100.0, 10.0, true), make_trade(50.0, 5.0, true)];
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 10150.0,
                drawdown: 0.0,
            },
        ];

        let metrics = PerformanceMetrics::calculate(&trades, &equity, 10000.0, 2, 2, 0.0, 252.0);
        assert_eq!(metrics.profit_factor, None);
    }

    #[test]
    fn steady_gains_without_losses_leave_ratios_unbounded() {
        let trades = vec![make_trade(100.0, 10.0, true), make_trade(50.0, 5.0, true)];
        let equity: Vec<EquityPoint> = [10_000.0, 20_000.0, 40_000.0]
            .into_iter()
            .enumerate()
            .map(|(i, equity)| EquityPoint {
                timestamp: i as i64,
                equity,
                drawdown: 0.0,
            })
            .collect();

        let metrics = PerformanceMetrics::calculate(&trades, &equity, 10_000.0, 2, 2, 0.0, 252.0);
        assert_eq!(metrics.sharpe_ratio, None);
        assert_eq!(metrics.sortino_ratio, None);
        assert_eq!(metrics.kelly_criterion, None);
        assert_eq!(metrics.recovery_factor, None);
        assert_eq!(metrics.martin_ratio, None);
    }

    #[test]
    fn test_kelly_uses_decisive_win_rate_not_diluted_win_rate() {
        // 1 win (+10%), 2 break-even, 1 loss (-5%): diluted win_rate=0.25
        // would give a negative Kelly, but the decisive win_rate (1 win of
        // 2 decisive trades = 0.5) gives Kelly = 0.5 - 0.5/2 = 0.25.
        let trades = vec![
            make_trade(10.0, 10.0, true),
            make_trade(0.0, 0.0, true),
            make_trade(0.0, 0.0, true),
            make_trade(-5.0, -5.0, true),
        ];
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 10005.0,
                drawdown: 0.0,
            },
        ];

        let metrics = PerformanceMetrics::calculate(&trades, &equity, 10000.0, 4, 4, 0.0, 252.0);

        assert!((metrics.win_rate.unwrap() - 0.25).abs() < 1e-9);
        assert!(
            (metrics.kelly_criterion.unwrap() - 0.25).abs() < 1e-9,
            "expected 0.25, got {:?}",
            metrics.kelly_criterion
        );
    }

    #[test]
    fn test_metrics_no_trades_reports_curve_drawdown_for_open_position() {
        // close_at_end = false leaves an open position with no closed trades,
        // but the equity curve still marks the position to market every bar.
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 10000.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 7000.0,
                drawdown: 0.3,
            },
            EquityPoint {
                timestamp: 2,
                equity: 10500.0,
                drawdown: 0.0,
            },
        ];

        let metrics = PerformanceMetrics::calculate(&[], &equity, 10000.0, 0, 0, 0.0, 252.0);

        assert_eq!(metrics.total_trades, 0);
        assert!((metrics.total_return - 0.05).abs() < 1e-4);
        assert!(
            (metrics.max_drawdown - 0.3).abs() < 1e-9,
            "expected 0.3, got {}",
            metrics.max_drawdown
        );
        assert!(metrics.ulcer_index_percent > 0.0);
    }
}
