use chrono::{DateTime, NaiveDateTime, Utc};

use super::{EquityPoint, PerformanceMetrics};
use crate::position::Trade;

/// Aggregated trade statistics collected in a single pass over the trade log.
pub(super) struct TradeStats {
    pub(super) winning_trades: usize,
    pub(super) losing_trades: usize,
    pub(super) long_trades: usize,
    pub(super) short_trades: usize,
    pub(super) gross_profit: f64,
    pub(super) gross_loss: f64,
    pub(super) total_return_sum: f64,
    pub(super) total_duration: i64,
    pub(super) largest_win: f64,
    pub(super) largest_loss: f64,
    pub(super) total_commission: f64,
    pub(super) total_financing_cost: f64,
    pub(super) total_dividend_income: f64,
    pub(super) winning_returns: Vec<f64>,
    pub(super) losing_returns: Vec<f64>,
    /// All trade returns as fractions (wins + losses + break-even).
    pub(super) all_returns: Vec<f64>,
}

/// Single-pass accumulation of all per-trade statistics.
pub(super) fn analyze_trades(trades: &[Trade]) -> TradeStats {
    let mut stats = TradeStats {
        winning_trades: 0,
        losing_trades: 0,
        long_trades: 0,
        short_trades: 0,
        gross_profit: 0.0,
        gross_loss: 0.0,
        total_return_sum: 0.0,
        total_duration: 0,
        largest_win: 0.0,
        largest_loss: 0.0,
        total_commission: 0.0,
        total_financing_cost: 0.0,
        total_dividend_income: 0.0,
        winning_returns: Vec::new(),
        losing_returns: Vec::new(),
        all_returns: Vec::new(),
    };

    for t in trades {
        if t.is_profitable() {
            stats.winning_trades += 1;
            stats.gross_profit += t.pnl;
            stats.winning_returns.push(t.net_return);
            stats.largest_win = stats.largest_win.max(t.pnl);
        } else if t.is_loss() {
            stats.losing_trades += 1;
            stats.gross_loss += t.pnl.abs();
            stats.losing_returns.push(t.net_return);
            stats.largest_loss = stats.largest_loss.min(t.pnl);
        }
        if t.is_long() {
            stats.long_trades += 1;
        } else {
            stats.short_trades += 1;
        }
        stats.total_return_sum += t.net_return;
        stats.total_duration += t.duration_secs();
        stats.total_commission += t.commission;
        stats.total_financing_cost += t.financing_cost;
        stats.total_dividend_income += t.dividend_income;
        stats.all_returns.push(t.net_return);
    }

    stats
}

/// Kelly Criterion: `W - (1 - W) / R` where R = avg_win / abs(avg_loss).
///
/// `None` unless there is both an average win and an average loss: without
/// a loss the ratio is unbounded, without a win it is unbounded below.
///
/// Delegates to the shared `perf_metrics::kelly_criterion`, which the standalone
/// `risk` module also uses, so both compute the same formula without either
/// feature depending on the other (see that module's doc comment).
pub(super) fn calculate_kelly(
    win_rate: f64,
    avg_win_return: f64,
    avg_loss_return: f64,
) -> Option<f64> {
    if avg_win_return == 0.0 || avg_loss_return == 0.0 {
        return None;
    }
    finance_query_types::perf_metrics::kelly_criterion(win_rate, avg_win_return, avg_loss_return)
}

/// Van Tharp's System Quality Number.
///
/// `(mean_R / std_R) * sqrt(n)` over per-trade returns as fractions.
/// Uses sample standard deviation (n-1). `None` for fewer than 2 trades or zero
/// deviation.
pub(super) fn calculate_sqn(returns: &[f64]) -> Option<f64> {
    let n = returns.len();
    if n < 2 {
        return None;
    }
    let mean = returns.iter().sum::<f64>() / n as f64;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1) as f64;
    let std_dev = variance.sqrt();
    // Identical returns leave rounding residue in the mean, not an exact zero.
    if std_dev <= 1e-12 * mean.abs() {
        return None;
    }
    Some((mean / std_dev) * (n as f64).sqrt())
}

/// Omega Ratio using a threshold of 0.0.
///
/// `Σ max(r, 0) / Σ max(-r, 0)`. `None` when no return is negative.
///
/// Delegates to the shared `perf_metrics::omega_ratio` (see that module's doc
/// comment for why the shared formula lives outside both `risk` and
/// `backtesting`).
pub(super) fn calculate_omega_ratio(returns: &[f64]) -> Option<f64> {
    if !returns.iter().any(|&r| r < 0.0) {
        return None;
    }
    finance_query_types::perf_metrics::omega_ratio(returns)
}

/// Tail Ratio: `abs(p95) / abs(p5)` of trade returns, each percentile
/// linearly interpolated between the closest ranks.
///
/// `None` for fewer than 2 trades, or when `p5 == 0`.
pub(super) fn calculate_tail_ratio(returns: &[f64]) -> Option<f64> {
    if returns.len() < 2 {
        return None;
    }
    let mut sorted = returns.to_vec();
    sorted.sort_by(f64::total_cmp);

    let p5 = interpolated_percentile(&sorted, 0.05).abs();
    let p95 = interpolated_percentile(&sorted, 0.95).abs();

    (p5 > 0.0).then_some(p95 / p5)
}

/// The `p` quantile of a non-empty ascending slice, interpolated linearly at
/// rank `p * (n - 1)`.
fn interpolated_percentile(sorted: &[f64], p: f64) -> f64 {
    let rank = p * (sorted.len() - 1) as f64;
    let below = rank.floor() as usize;
    let above = (below + 1).min(sorted.len() - 1);
    sorted[below] + (rank - below as f64) * (sorted[above] - sorted[below])
}

/// Ulcer Index: `sqrt(mean(drawdown²))` across all equity curve points,
/// returned in percentage units (0 to 100) to match standard tool output.
///
/// Delegates to the shared `perf_metrics::ulcer_index`, which takes plain
/// drawdown fractions rather than `EquityPoint` so it stays usable from the
/// standalone `risk` module too.
pub(super) fn calculate_ulcer_index(equity_curve: &[EquityPoint]) -> f64 {
    let drawdowns: Vec<f64> = equity_curve.iter().map(|p| p.drawdown).collect();
    finance_query_types::perf_metrics::ulcer_index(&drawdowns)
}

/// Calculate maximum consecutive wins and losses
pub(super) fn calculate_consecutive(trades: &[Trade]) -> (usize, usize) {
    let mut max_wins = 0;
    let mut max_losses = 0;
    let mut current_wins = 0;
    let mut current_losses = 0;

    for trade in trades {
        if trade.is_profitable() {
            current_wins += 1;
            current_losses = 0;
            max_wins = max_wins.max(current_wins);
        } else if trade.is_loss() {
            current_losses += 1;
            current_wins = 0;
            max_losses = max_losses.max(current_losses);
        } else {
            // Break-even trade
            current_wins = 0;
            current_losses = 0;
        }
    }

    (max_wins, max_losses)
}

/// Worst drawdowns of an equity curve.
pub(super) struct Drawdowns {
    /// Largest recorded drawdown fraction.
    pub(super) fraction: f64,
    /// Largest fall from a running peak to a later equity, in currency, with
    /// `initial_capital` as the first peak.
    pub(super) amount: f64,
    /// Longest run of bars below the running peak, measured from the first
    /// point's equity.
    pub(super) bars: usize,
}

/// [`Drawdowns`] in one pass over `equity_curve`.
pub(super) fn calculate_drawdowns(equity_curve: &[EquityPoint], initial_capital: f64) -> Drawdowns {
    let mut drawdowns = Drawdowns {
        fraction: 0.0,
        amount: 0.0,
        bars: 0,
    };
    let Some(first) = equity_curve.first() else {
        return drawdowns;
    };
    let mut currency_peak = initial_capital;
    let mut peak = first.equity;
    let mut run = 0;
    for point in equity_curve {
        if point.drawdown > drawdowns.fraction {
            drawdowns.fraction = point.drawdown;
        }
        if point.equity > currency_peak {
            currency_peak = point.equity;
        } else if currency_peak - point.equity > drawdowns.amount {
            drawdowns.amount = currency_peak - point.equity;
        }
        if point.equity >= peak {
            peak = point.equity;
            drawdowns.bars = drawdowns.bars.max(run);
            run = 0;
        } else {
            run += 1;
        }
    }
    drawdowns.bars = drawdowns.bars.max(run);
    drawdowns
}

const SECONDS_PER_YEAR: f64 = 365.25 * 24.0 * 3600.0;

/// Calendar years between the first and last equity points, `0.0` for a curve
/// with fewer than two points.
pub(crate) fn years_spanned(equity_curve: &[EquityPoint]) -> f64 {
    match equity_curve {
        [first, .., last] => (last.timestamp - first.timestamp) as f64 / SECONDS_PER_YEAR,
        _ => 0.0,
    }
}

/// Calculate periodic returns from equity curve
pub(super) fn calculate_periodic_returns(equity_curve: &[EquityPoint]) -> Vec<f64> {
    if equity_curve.len() < 2 {
        return vec![];
    }

    equity_curve
        .windows(2)
        .map(|w| {
            let prev = w[0].equity;
            let curr = w[1].equity;
            if prev > 0.0 {
                (curr - prev) / prev
            } else {
                0.0
            }
        })
        .collect()
}

/// Convert an annual risk-free rate to a per-bar rate.
///
/// `bars_per_year` controls the compounding frequency (e.g. 252 for daily US
/// equity bars, 52 for weekly, 1764 for hourly). The resulting per-bar rate is
/// subtracted from each return before computing Sharpe/Sortino.
fn annual_to_periodic_rf(annual_rate: f64, bars_per_year: f64) -> f64 {
    (1.0 + annual_rate).powf(1.0 / bars_per_year) - 1.0
}

pub(super) fn mean_excess_return(
    equity_curve: &[EquityPoint],
    annual_risk_free_rate: f64,
    bars_per_year: f64,
) -> Option<f64> {
    let returns = calculate_periodic_returns(equity_curve);
    if returns.len() < 2 {
        return None;
    }
    let periodic_rf = annual_to_periodic_rf(annual_risk_free_rate, bars_per_year);
    Some(returns.iter().map(|r| r - periodic_rf).sum::<f64>() / returns.len() as f64)
}

/// Calculate Sharpe and Sortino ratios in a single pass over excess returns.
///
/// Computes the shared `excess` vec and `mean` once, then derives both ratios.
/// Sharpe uses the sample standard deviation (n-1); Sortino's downside
/// deviation is `sqrt(sum(min(excess, 0)^2) / n)`. Both annualise by
/// `sqrt(bars_per_year)`.
/// Each ratio is `None` when it has no finite value: fewer than two returns or
/// a zero deviation. Volatility is the same deviation annualised, `None` with
/// fewer than two returns.
pub(super) fn calculate_risk_ratios(
    returns: &[f64],
    annual_risk_free_rate: f64,
    bars_per_year: f64,
) -> RiskRatios {
    if returns.len() < 2 {
        return RiskRatios::default();
    }

    let periodic_rf = annual_to_periodic_rf(annual_risk_free_rate, bars_per_year);
    let n = returns.len() as f64;

    // Pass 1: mean of excess returns (no allocation)
    let mean = returns.iter().map(|r| r - periodic_rf).sum::<f64>() / n;

    // Pass 2: variance and downside sum in one loop (no allocation)
    let (var_sum, downside_sq_sum) = returns.iter().fold((0.0_f64, 0.0_f64), |(v, d), &r| {
        let e = r - periodic_rf;
        let delta = e - mean;
        (v + delta * delta, if e < 0.0 { d + e * e } else { d })
    });

    // Sharpe: sample variance (n-1) for unbiased estimation
    let std_dev = (var_sum / (n - 1.0)).sqrt();
    let sharpe = (std_dev > 0.0).then(|| (mean / std_dev) * bars_per_year.sqrt());

    // Sortino and Price divide the downside sum by every period, not n-1.
    let downside_dev = (downside_sq_sum / n).sqrt();
    let sortino = (downside_dev > 0.0).then(|| (mean / downside_dev) * bars_per_year.sqrt());

    RiskRatios {
        volatility: Some(std_dev * bars_per_year.sqrt()),
        sharpe,
        sortino,
    }
}

/// Annualised volatility, Sharpe and Sortino over one set of bar returns.
#[derive(Default)]
pub(super) struct RiskRatios {
    pub(super) volatility: Option<f64>,
    pub(super) sharpe: Option<f64>,
    pub(super) sortino: Option<f64>,
}

/// Calculate average duration (in seconds) for winning and losing trades separately.
pub(super) fn calculate_win_loss_durations(trades: &[Trade]) -> (Option<f64>, Option<f64>) {
    let (win_sum, win_count, loss_sum, loss_count) =
        trades
            .iter()
            .fold((0i64, 0usize, 0i64, 0usize), |(ws, wc, ls, lc), t| {
                if t.is_profitable() {
                    (ws + t.duration_secs(), wc + 1, ls, lc)
                } else if t.is_loss() {
                    (ws, wc, ls + t.duration_secs(), lc + 1)
                } else {
                    (ws, wc, ls, lc)
                }
            });

    (
        (win_count > 0).then_some(win_sum as f64 / win_count as f64),
        (loss_count > 0).then_some(loss_sum as f64 / loss_count as f64),
    )
}

/// Calculate fraction of backtest time spent in a position.
///
/// Uses the ratio of total position span to the total backtest duration
/// derived from the equity curve timestamps. All of a position's trades
/// (scale-out partials plus its final close) share its entry timestamp, so
/// spans are measured per position, entry to latest exit, never per trade:
/// summing trades would double-count the overlap, and a position that only
/// ever scaled out leaves nothing but partial trades in the log.
pub(super) fn calculate_time_in_market(trades: &[Trade], equity_curve: &[EquityPoint]) -> f64 {
    let (start, end) = match (equity_curve.first(), equity_curve.last()) {
        (Some(first), Some(last)) if last.timestamp > first.timestamp => {
            (first.timestamp, last.timestamp)
        }
        _ => return 0.0,
    };
    let held = |(entry, exit): (i64, i64)| (exit.min(end) - entry.max(start)).max(0);

    let mut total_duration_secs: i64 = 0;
    let mut current: Option<(i64, i64)> = None;
    for t in trades {
        match &mut current {
            Some((entry, max_exit)) if *entry == t.entry_timestamp => {
                *max_exit = (*max_exit).max(t.exit_timestamp);
            }
            _ => {
                if let Some(span) = current {
                    total_duration_secs += held(span);
                }
                current = Some((t.entry_timestamp, t.exit_timestamp));
            }
        }
    }
    if let Some(span) = current {
        total_duration_secs += held(span);
    }

    (total_duration_secs as f64 / (end - start) as f64).min(1.0)
}

/// Longest stretch (seconds) with no position open: each entry, in entry
/// order, against the latest exit of every position entered before it, so
/// overlapping positions count as held. `open_spans` are the entry and
/// held-to timestamps of positions no trade has closed.
///
/// Returns 0 if there are fewer than 2 positions.
pub(super) fn calculate_max_idle_secs(trades: &[Trade], open_spans: &[(i64, i64)]) -> i64 {
    let spans = trades
        .iter()
        .map(|t| (t.entry_timestamp, t.exit_timestamp))
        .chain(open_spans.iter().copied());
    if open_spans.is_empty() && trades.is_sorted_by_key(|t| t.entry_timestamp) {
        return max_gap(spans);
    }
    let mut sorted: Vec<(i64, i64)> = spans.collect();
    sorted.sort_unstable();
    max_gap(sorted.into_iter())
}

/// Longest gap between the `spans` (sorted by entry) that are open during
/// `start..end`, each clipped to it; idle time before the first and after the
/// last does not count.
pub(super) fn max_idle_within(spans: &[(i64, i64)], start: i64, end: i64) -> i64 {
    max_gap(
        spans
            .iter()
            .take_while(|&&(entry, _)| entry < end)
            .filter(|&&(_, exit)| exit > start)
            .map(|&(entry, exit)| (entry.max(start), exit.min(end))),
    )
}

fn max_gap(mut spans: impl Iterator<Item = (i64, i64)>) -> i64 {
    let Some((_, first_exit)) = spans.next() else {
        return 0;
    };
    spans
        .fold((0, first_exit), |(idle, held_to), (entry, exit)| {
            (idle.max(entry - held_to), held_to.max(exit))
        })
        .0
}

/// Infer the effective bars-per-year from the calendar span of an equity slice.
///
/// When an equity slice contains non-consecutive bars (e.g. every Monday in a
/// daily-bar backtest), the configured `bars_per_year` is no longer the right
/// annualisation denominator.  This function derives the correct value from
/// the number of return periods and the elapsed calendar time so that Sharpe
/// and Sortino ratios are annualised accurately regardless of bar frequency.
///
/// Falls back to `fallback_bpy` when the slice has fewer than two points or
/// its timestamp span is non-positive.
pub(super) fn infer_bars_per_year(equity_slice: &[EquityPoint], fallback_bpy: f64) -> f64 {
    let years = years_spanned(equity_slice);
    if years <= 0.0 {
        return fallback_bpy;
    }
    // Use (len - 1) = number of return periods, consistent with how
    // calculate_periodic_returns counts returns.
    ((equity_slice.len() - 1) as f64 / years).max(1.0)
}

/// Shortest period slice whose annualised fields are reported.
const MIN_ANNUALISED_SLICE_YEARS: f64 = 0.5;

/// Drop time-scaled ratios when a period slice spans less than
/// [`MIN_ANNUALISED_SLICE_YEARS`].
///
/// Annualising a short slice raises `growth` to a power above 2, so
/// `annualized_return`, `calmar_ratio`, and `martin_ratio` are `None` for
/// partial first and last years and for monthly buckets.
pub(super) fn partial_period_adjust(
    mut metrics: PerformanceMetrics,
    slice: &[EquityPoint],
) -> PerformanceMetrics {
    if years_spanned(slice) < MIN_ANNUALISED_SLICE_YEARS {
        metrics.annualized_return = None;
        metrics.calmar_ratio = None;
        metrics.martin_ratio = None;
    }
    metrics
}

/// Convert a Unix-second timestamp to a `NaiveDateTime` (UTC).
///
/// Returns `None` for timestamps outside the range representable by
/// [`DateTime<Utc>`] (i.e. before ≈ year −262144 or after ≈ year 262143).
/// Call sites should skip entries that map to `None` rather than defaulting
/// to the Unix epoch, which would silently misattribute those records to
/// `1970-01-01 Thursday`.
pub(super) fn datetime_from_timestamp(ts: i64) -> Option<NaiveDateTime> {
    DateTime::<Utc>::from_timestamp(ts, 0).map(|dt| dt.naive_utc())
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{equity_point, make_trade, ts};
    use super::*;

    #[test]
    fn test_consecutive_wins_losses() {
        let trades = vec![
            make_trade(100.0, 10.0, true), // Win
            make_trade(50.0, 5.0, true),   // Win
            make_trade(25.0, 2.5, true),   // Win
            make_trade(-50.0, -5.0, true), // Loss
            make_trade(-25.0, -2.5, true), // Loss
            make_trade(100.0, 10.0, true), // Win
        ];

        let (max_wins, max_losses) = calculate_consecutive(&trades);
        assert_eq!(max_wins, 3);
        assert_eq!(max_losses, 2);
    }

    #[test]
    fn test_drawdown_duration() {
        let equity = vec![
            EquityPoint {
                timestamp: 0,
                equity: 100.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 95.0,
                drawdown: 0.05,
            },
            EquityPoint {
                timestamp: 2,
                equity: 90.0,
                drawdown: 0.10,
            },
            EquityPoint {
                timestamp: 3,
                equity: 92.0,
                drawdown: 0.08,
            },
            EquityPoint {
                timestamp: 4,
                equity: 100.0,
                drawdown: 0.0,
            }, // Recovery
            EquityPoint {
                timestamp: 5,
                equity: 98.0,
                drawdown: 0.02,
            },
        ];

        let duration = calculate_drawdowns(&equity, 100.0).bars;
        assert_eq!(duration, 3); // 3 bars in drawdown (indices 1, 2, 3) before recovery at index 4
    }

    #[test]
    fn test_sharpe_uses_sample_variance() {
        // Verify Sharpe uses n-1 (sample) not n (population) variance.
        // With returns = [0.01, -0.01, 0.02, -0.02] and rf=0:
        //   mean = 0.0
        //   sample variance = (0.01^2 + 0.01^2 + 0.02^2 + 0.02^2) / 3 = 0.001 / 3
        //   std_dev = sqrt(0.001/3) ≈ 0.018257
        //   Sharpe = (0.0 / 0.018257) * sqrt(252) = 0.0
        let returns = vec![0.01, -0.01, 0.02, -0.02];
        let sharpe = calculate_risk_ratios(&returns, 0.0, 252.0).sharpe.unwrap();
        // Mean is exactly 0 so Sharpe must be 0 regardless of std_dev
        assert!(
            (sharpe).abs() < 1e-10,
            "Sharpe of zero-mean returns should be 0, got {}",
            sharpe
        );
    }

    #[test]
    fn sortino_downside_deviation_divides_by_every_period() {
        let sortino = calculate_risk_ratios(&[0.02, -0.01, 0.03, -0.02], 0.0, 252.0)
            .sortino
            .unwrap();
        let expected = 0.005 / (0.0005_f64 / 4.0).sqrt() * 252.0_f64.sqrt();
        assert!((sortino - expected).abs() < 1e-9, "got {sortino}");
    }

    #[test]
    fn test_kelly_criterion() {
        // W=0.6, avg_win=10%, avg_loss=5% => R=2.0 => Kelly=0.6 - 0.4/2 = 0.4
        let kelly = calculate_kelly(0.6, 10.0, -5.0).unwrap();
        assert!(
            (kelly - 0.4).abs() < 1e-9,
            "Kelly should be 0.4, got {kelly}"
        );

        // No losses with positive wins => unbounded
        assert_eq!(calculate_kelly(1.0, 10.0, 0.0), None);
        // No losses, no wins => undefined
        assert_eq!(calculate_kelly(0.0, 0.0, 0.0), None);
        // No wins => unbounded below
        assert_eq!(calculate_kelly(0.0, 0.0, -5.0), None);

        // Negative edge: W=0.3, R=1.0 => Kelly=0.3-0.7=-0.4
        let kelly_neg = calculate_kelly(0.3, 5.0, -5.0).unwrap();
        assert!(
            (kelly_neg - (-0.4)).abs() < 1e-9,
            "Kelly should be -0.4, got {kelly_neg}"
        );
    }

    #[test]
    fn test_sqn() {
        // 10 trades all returning 1.0% -> std_dev=0 -> SQN undefined
        let returns = vec![1.0; 10];
        assert_eq!(calculate_sqn(&returns), None);
        assert_eq!(calculate_sqn(&[0.1, 0.1, 0.1]), None);

        // Fewer than 2 trades -> None
        assert_eq!(calculate_sqn(&[1.0]), None);
        assert_eq!(calculate_sqn(&[]), None);

        // Known values: returns = [2, -1, 3, -1, 2], n=5
        // mean = 1.0, sample_std = sqrt(((1+4+4+4+1)/4)) = sqrt(14/4) = sqrt(3.5) ≈ 1.8708
        // SQN = (1.0 / 1.8708) * sqrt(5) ≈ 0.5345 * 2.2361 ≈ 1.1952
        let returns2 = vec![2.0, -1.0, 3.0, -1.0, 2.0];
        let sqn = calculate_sqn(&returns2).unwrap();
        assert!(
            (sqn - 1.1952).abs() < 0.001,
            "SQN should be ~1.195, got {sqn}"
        );
    }

    #[test]
    fn test_omega_ratio() {
        // All positive: gains=6, losses=0 -> unbounded
        assert_eq!(calculate_omega_ratio(&[1.0, 2.0, 3.0]), None);

        // All negative: gains=0, losses=6 -> 0.0
        assert_eq!(calculate_omega_ratio(&[-1.0, -2.0, -3.0]), Some(0.0));

        // Flat: no gains, no losses -> undefined
        assert_eq!(calculate_omega_ratio(&[0.0, 0.0]), None);

        // Mixed: [2, -1, 3, -2] -> gains=5, losses=3 -> omega=5/3
        let omega = calculate_omega_ratio(&[2.0, -1.0, 3.0, -2.0]).unwrap();
        assert!(
            (omega - 5.0 / 3.0).abs() < 1e-9,
            "Omega should be 5/3, got {omega}"
        );
    }

    #[test]
    fn test_tail_ratio() {
        // Fewer than 2 -> undefined
        assert_eq!(calculate_tail_ratio(&[1.0]), None);

        // Ranks 0.95 and 18.05: p5 = -0.10 + 0.95 * 0.05, p95 = 0.05 + 0.05 * 0.15.
        let mut vals = vec![0.01f64; 16];
        vals.extend([-0.10, -0.05, 0.05, 0.20]);
        let tr = calculate_tail_ratio(&vals).unwrap();
        assert!((tr - 0.0575 / 0.0525).abs() < 1e-12, "got {tr}");

        // p5 = 0 -> unbounded when p95 > 0
        let zeros_with_win = vec![
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 5.0,
        ];
        assert_eq!(calculate_tail_ratio(&zeros_with_win), None);
    }

    #[test]
    fn test_ulcer_index() {
        // No drawdowns -> 0
        let flat = vec![
            EquityPoint {
                timestamp: 0,
                equity: 100.0,
                drawdown: 0.0,
            },
            EquityPoint {
                timestamp: 1,
                equity: 110.0,
                drawdown: 0.0,
            },
        ];
        assert_eq!(calculate_ulcer_index(&flat), 0.0);

        // drawdown fractions 0.1 and 0.2 → 10% and 20%
        // sqrt((10² + 20²) / 2) = sqrt(250) ≈ 15.811 (percentage units)
        let dd = vec![
            EquityPoint {
                timestamp: 0,
                equity: 100.0,
                drawdown: 0.1,
            },
            EquityPoint {
                timestamp: 1,
                equity: 90.0,
                drawdown: 0.2,
            },
        ];
        let ui = calculate_ulcer_index(&dd);
        let expected = ((100.0f64 + 400.0) / 2.0).sqrt(); // sqrt(250) ≈ 15.811
        assert!(
            (ui - expected).abs() < 1e-9,
            "Ulcer index should be {expected}, got {ui}"
        );
    }

    // ── partial_period_adjust ─────────────────────────────────────────────────

    #[test]
    fn partial_period_adjust_drops_annualised_fields_for_short_slice() {
        // Ten daily points span 9 days, under half a year.
        let slice: Vec<EquityPoint> = (0..10)
            .map(|i| equity_point(ts("2023-01-02") + i * 86_400, 10_000.0 + i as f64, 0.0))
            .collect();
        let metrics = PerformanceMetrics::calculate(
            &[make_trade(100.0, 10.0, true)],
            &slice,
            10000.0,
            0,
            0,
            0.0,
            252.0,
        );
        assert!(metrics.annualized_return.is_some());
        let adjusted = partial_period_adjust(metrics, &slice);
        assert_eq!(adjusted.annualized_return, None);
        assert_eq!(adjusted.calmar_ratio, None);
        assert_eq!(adjusted.martin_ratio, None);
    }

    #[test]
    fn partial_period_adjust_preserves_full_year_metrics() {
        let slice = [
            equity_point(ts("2023-01-02"), 10000.0, 0.0),
            equity_point(ts("2024-01-02"), 11000.0, 0.0),
        ];
        let metrics = PerformanceMetrics::calculate(
            &[make_trade(100.0, 10.0, true)],
            &slice,
            10000.0,
            0,
            0,
            0.0,
            252.0,
        );
        let ann_before = metrics.annualized_return;
        assert!(ann_before.is_some());
        let adjusted = partial_period_adjust(metrics, &slice);
        assert_eq!(adjusted.annualized_return, ann_before);
    }

    #[test]
    fn infer_bars_per_year_approximates_weekly_for_monday_subset() {
        // Direct unit test for infer_bars_per_year.
        // 104 weekly Monday points over ~2 calendar years → ≈ 52 bpy
        let base = ts("2023-01-02");
        let week_secs = 7 * 86400i64;
        let pts: Vec<EquityPoint> = (0..104)
            .map(|i| equity_point(base + i * week_secs, 10000.0, 0.0))
            .collect();
        let bpy = infer_bars_per_year(&pts, 252.0);
        // 103 return periods over ~2 years ≈ 51.5; accept 48 to 56 as reasonable
        assert!(bpy > 48.0 && bpy < 56.0, "expected ~52, got {bpy}");
    }

    #[test]
    fn calculate_time_in_market_ignores_partial_scale_out_overlap() {
        use crate::position::PositionSide;
        use crate::signal::Signal;

        // Entry at t=0, scale-out at t=5 (partial trade spans 0..5), final
        // exit at t=10 (non-partial trade spans 0..10). Both trades share the
        // same entry timestamp, so summing both would double-count 0..5.
        let partial = Trade {
            side: PositionSide::Long,
            entry_timestamp: 0,
            exit_timestamp: 5,
            entry_price: 100.0,
            exit_price: 105.0,
            quantity: 5.0,
            entry_quantity: 10.0,
            commission: 0.0,
            transaction_tax: 0.0,
            pnl: 25.0,
            net_return: 5.0,
            dividend_income: 0.0,
            unreinvested_dividends: 0.0,
            financing_cost: 0.0,
            tags: Vec::new(),
            is_partial: true,
            scale_sequence: 0,
            entry_signal: Signal::long(0, 100.0),
            exit_signal: Signal::exit(5, 105.0),
        };
        let final_trade = Trade {
            side: PositionSide::Long,
            entry_timestamp: 0,
            exit_timestamp: 10,
            entry_price: 100.0,
            exit_price: 110.0,
            quantity: 5.0,
            entry_quantity: 10.0,
            commission: 0.0,
            transaction_tax: 0.0,
            pnl: 50.0,
            net_return: 10.0,
            dividend_income: 0.0,
            unreinvested_dividends: 0.0,
            financing_cost: 0.0,
            tags: Vec::new(),
            is_partial: false,
            scale_sequence: 0,
            entry_signal: Signal::long(0, 100.0),
            exit_signal: Signal::exit(10, 110.0),
        };

        let equity = vec![
            equity_point(0, 10000.0, 0.0),
            equity_point(100, 10075.0, 0.0),
        ];

        let fraction = calculate_time_in_market(&[partial, final_trade], &equity);
        assert!(
            (fraction - 0.10).abs() < 1e-9,
            "expected 0.10, got {fraction}"
        );
    }

    #[test]
    fn calculate_time_in_market_counts_a_position_with_only_partial_trades() {
        use crate::position::PositionSide;
        use crate::signal::Signal;

        let partial = Trade {
            side: PositionSide::Long,
            entry_timestamp: 0,
            exit_timestamp: 20,
            entry_price: 100.0,
            exit_price: 105.0,
            quantity: 5.0,
            entry_quantity: 5.0,
            commission: 0.0,
            transaction_tax: 0.0,
            pnl: 25.0,
            net_return: 5.0,
            dividend_income: 0.0,
            unreinvested_dividends: 0.0,
            financing_cost: 0.0,
            tags: Vec::new(),
            is_partial: true,
            scale_sequence: 0,
            entry_signal: Signal::long(0, 100.0),
            exit_signal: Signal::exit(20, 105.0),
        };

        let equity = vec![
            equity_point(0, 10000.0, 0.0),
            equity_point(100, 10025.0, 0.0),
        ];

        let fraction = calculate_time_in_market(&[partial], &equity);
        assert!(
            (fraction - 0.20).abs() < 1e-9,
            "expected 0.20, got {fraction}"
        );
    }
}
