//! Standalone risk analytics.
//!
//! Requires the `risk` feature flag.
//!
//! Provides Value at Risk, Conditional VaR (Expected Shortfall),
//! Sharpe/Sortino/Calmar ratios, Omega Ratio, Kelly Criterion, beta, max
//! drawdown, Ulcer Index, Information Ratio, and tracking error as standalone
//! metrics, independent of the backtesting engine.
//!
//! # Quick Start
//!
//! ```no_run
//! use finance_query::{Ticker, Interval, TimeRange};
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let ticker = Ticker::new("AAPL").await?;
//! let summary = ticker.risk(Interval::OneDay, TimeRange::OneYear, None).await?;
//!
//! if let Some(var_95) = summary.var_95 {
//!     println!("VaR (95%):      {:.2}%", var_95 * 100.0);
//! }
//! println!("Max drawdown:   {:.2}%", summary.max_drawdown * 100.0);
//! if let Some(sharpe) = summary.sharpe_ratio {
//!     println!("Sharpe ratio:   {sharpe:.2}");
//! }
//! # Ok(())
//! # }
//! ```

mod beta;
mod cvar;
mod drawdown;
mod ratios;
mod var;

pub use self::beta::beta;
pub use self::cvar::{historical_cvar, parametric_cvar};
pub use self::drawdown::{DrawdownResult, DrawdownSpan, max_drawdown, max_drawdown_span};
pub use self::ratios::{
    WinLossStats, calmar_ratio, information_ratio, kelly_criterion, omega_ratio, sharpe_ratio,
    sortino_ratio, tracking_error, ulcer_index, win_loss_stats,
};
pub use self::var::{historical_var, parametric_var};

use crate::models::chart::Candle;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Comprehensive risk summary for a symbol.
///
/// Obtain via `Ticker::risk`. VaR and CVaR cover a horizon of one bar of the
/// chart interval: one day for daily candles, one hour for hourly. Ratios are
/// annualised by the number of bars in a year for that interval and the
/// asset's trading calendar (252 trading days of 6.5 hours for exchange-traded
/// assets, 260 days of 24 hours for forex, 365 days of 24 hours for crypto).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct RiskSummary {
    /// Historical one-bar Value at Risk at 95% confidence, as a positive loss
    /// fraction. `None` when there are no returns.
    pub var_95: Option<f64>,
    /// Historical one-bar Value at Risk at 99% confidence. `None` when there
    /// are no returns.
    pub var_99: Option<f64>,
    /// Parametric one-bar VaR at 95% confidence (assumes normally distributed
    /// returns). `None` when fewer than 2 returns.
    pub parametric_var_95: Option<f64>,
    /// Historical one-bar Conditional VaR (Expected Shortfall) at 95%
    /// confidence, the average loss in the worst 5% of bars. `None` when there
    /// are no returns.
    pub cvar_95: Option<f64>,
    /// Historical one-bar Conditional VaR at 99% confidence. `None` when there
    /// are no returns.
    pub cvar_99: Option<f64>,
    /// Parametric one-bar Conditional VaR at 95% confidence (assumes normally
    /// distributed returns). `None` when fewer than 2 returns.
    pub parametric_cvar_95: Option<f64>,
    /// Omega Ratio at a 0.0 threshold: probability-weighted ratio of gains to
    /// losses over the full return distribution. `None` when there are no
    /// returns, or when unbounded: no negative-return periods and at least one
    /// positive.
    pub omega_ratio: Option<f64>,
    /// Kelly Criterion: optimal fraction of capital to risk, treating each
    /// positive-return period as a "win" and each negative-return period as a
    /// "loss". `None` when there are no returns, or when unbounded: no losing
    /// periods and positive wins.
    pub kelly_criterion: Option<f64>,
    /// Annualised Sharpe Ratio with a risk-free rate of 0. `None` when fewer
    /// than 2 periods or zero volatility.
    pub sharpe_ratio: Option<f64>,
    /// Annualised Sortino Ratio with a 0 target, penalising only downside
    /// volatility; see [`sortino_ratio`]. `None` when fewer than 2 periods or
    /// zero downside deviation.
    pub sortino_ratio: Option<f64>,
    /// Calmar Ratio (annualised return / max drawdown). `None` when max
    /// drawdown is zero.
    pub calmar_ratio: Option<f64>,
    /// Beta vs benchmark. `None` when no benchmark is provided or data is insufficient.
    pub beta: Option<f64>,
    /// Maximum drawdown as a positive fraction (e.g., 0.30 = 30%), 0.0 when
    /// there is no drawdown.
    pub max_drawdown: f64,
    /// Number of trading periods to recover from the maximum drawdown.
    /// `None` when no recovery occurred within the data window.
    pub max_drawdown_recovery_periods: Option<u64>,
    /// Ulcer Index: root-mean-square of drawdown depth across all periods,
    /// expressed as a percentage (0 to 100). Penalises both depth and duration of
    /// drawdowns, unlike `max_drawdown` which only reports the worst single one.
    pub ulcer_index: f64,
    /// Information Ratio vs benchmark: annualised mean excess return divided by
    /// tracking error. `None` when no benchmark is provided or data is insufficient.
    pub information_ratio: Option<f64>,
    /// Tracking error vs benchmark: annualised standard deviation of
    /// (asset - benchmark) periodic returns. `None` when no benchmark is
    /// provided or data is insufficient.
    pub tracking_error: Option<f64>,
}

/// Simple close-to-close returns of a candle series.
///
/// Candles whose close is not finite and positive are skipped, so the result
/// has one fewer element than the valid closes. These are the returns every
/// function in this module is computed from. `close` is not dividend-adjusted,
/// so returns exclude dividends.
pub fn returns(candles: &[Candle]) -> Vec<f64> {
    let closes: Vec<f64> = candles
        .iter()
        .map(|c| c.close)
        .filter(|&c| is_valid_close(c))
        .collect();
    close_returns(&closes)
}

fn is_valid_close(close: f64) -> bool {
    close.is_finite() && close > 0.0
}

fn close_returns(closes: &[f64]) -> Vec<f64> {
    closes.windows(2).map(|w| (w[1] - w[0]) / w[0]).collect()
}

/// Returns of `candles` and `benchmark` over the bars both series share,
/// joined on the bar timestamp, or on the UTC date for daily and coarser bars.
fn aligned_returns(
    candles: &[Candle],
    benchmark: &[Candle],
    interval: crate::Interval,
) -> (Vec<f64>, Vec<f64>) {
    let key = |timestamp: i64| {
        if interval.duration_secs() >= crate::Interval::OneDay.duration_secs() {
            timestamp.div_euclid(86_400)
        } else {
            timestamp
        }
    };
    let benchmark_closes: HashMap<i64, f64> = benchmark
        .iter()
        .map(|c| (key(c.timestamp), c.close))
        .collect();
    let (asset, bench): (Vec<f64>, Vec<f64>) = candles
        .iter()
        .filter_map(|c| Some((c.close, *benchmark_closes.get(&key(c.timestamp))?)))
        .filter(|&(a, b)| is_valid_close(a) && is_valid_close(b))
        .unzip();
    (close_returns(&asset), close_returns(&bench))
}

/// Trading calendar used to annualise risk ratios: different asset classes
/// have different period counts per year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TradingCalendar {
    /// Exchange-traded (equities, indices, futures, commodities): 252 trading
    /// days, ~6.5h sessions.
    Exchange,
    /// Foreign exchange: 24h trading, 5 days/week (~260 days/year).
    Forex,
    /// Crypto: continuous 24/7 trading (365 days/year).
    Crypto,
}

impl TradingCalendar {
    fn trading_days(self) -> f64 {
        match self {
            TradingCalendar::Exchange => 252.0,
            TradingCalendar::Forex => 260.0,
            TradingCalendar::Crypto => 365.0,
        }
    }

    fn session_hours(self) -> f64 {
        match self {
            TradingCalendar::Exchange => 6.5,
            TradingCalendar::Forex | TradingCalendar::Crypto => 24.0,
        }
    }
}

/// Number of `interval` periods in a trading year for the given calendar, the
/// annualisation factor for Sharpe/Sortino/Calmar. Day/week/month/quarter are
/// exact; intraday scales the daily count by the session length.
pub(crate) fn periods_per_year(interval: crate::Interval, cal: TradingCalendar) -> f64 {
    use crate::Interval;
    let days = cal.trading_days();
    match interval {
        Interval::OneDay => days,
        Interval::FiveDays | Interval::OneWeek => 52.0,
        Interval::OneMonth => 12.0,
        Interval::ThreeMonths => 4.0,
        intraday => days * cal.session_hours() * 3600.0 / intraday.duration_secs() as f64,
    }
}

impl RiskSummary {
    /// Build a summary from candles of the given `interval`, annualised with the
    /// exchange-traded calendar (252 trading days, 6.5h sessions).
    ///
    /// `benchmark` is a candle series for the same interval; `beta`,
    /// `information_ratio` and `tracking_error` are `None` without it. They
    /// are computed over the bars both series share, matched by timestamp, or
    /// by UTC date for daily and coarser intervals.
    pub fn from_candles(
        candles: &[Candle],
        benchmark: Option<&[Candle]>,
        interval: crate::Interval,
    ) -> Self {
        let aligned = benchmark.map(|b| aligned_returns(candles, b, interval));
        compute_risk_summary_with_periods(
            candles,
            aligned.as_ref().map(|(a, b)| (a.as_slice(), b.as_slice())),
            periods_per_year(interval, TradingCalendar::Exchange),
        )
    }
}

/// Build a [`RiskSummary`] from candle data and optional aligned asset and
/// benchmark returns, using the default daily exchange calendar (252 periods/year).
#[cfg(test)]
pub(crate) fn compute_risk_summary(
    candles: &[Candle],
    aligned: Option<(&[f64], &[f64])>,
) -> RiskSummary {
    compute_risk_summary_with_periods(candles, aligned, 252.0)
}

/// Build a [`RiskSummary`] with an explicit annualisation factor
/// (`periods_per_year`), so non-daily intervals and non-equity asset classes
/// annualise correctly. See [`periods_per_year`]. `aligned` holds the asset
/// and benchmark returns over their shared bars.
pub(crate) fn compute_risk_summary_with_periods(
    candles: &[Candle],
    aligned: Option<(&[f64], &[f64])>,
    periods_per_year: f64,
) -> RiskSummary {
    let returns = returns(candles);

    let mut sorted = returns.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let stats = ratios::mean_and_std(&returns);

    let has_returns = !returns.is_empty();
    let wl = win_loss_stats(&returns);
    let dd = max_drawdown(&returns);
    let total_return = returns.iter().fold(1.0_f64, |acc, r| acc * (1.0 + r)) - 1.0;
    let years = returns.len() as f64 / periods_per_year;

    RiskSummary {
        var_95: var::historical_var_sorted(&sorted, 0.95),
        var_99: var::historical_var_sorted(&sorted, 0.99),
        parametric_var_95: stats.map(|(m, s)| var::parametric_var_with_stats(m, s, 0.95)),
        cvar_95: cvar::historical_cvar_sorted(&sorted, 0.95),
        cvar_99: cvar::historical_cvar_sorted(&sorted, 0.99),
        parametric_cvar_95: stats.map(|(m, s)| cvar::parametric_cvar_with_stats(m, s, 0.95)),
        omega_ratio: omega_ratio(&returns).filter(|_| has_returns),
        kelly_criterion: kelly_criterion(wl.win_rate, wl.avg_win_percent, wl.avg_loss_percent)
            .filter(|_| has_returns),
        sharpe_ratio: stats
            .and_then(|(m, s)| ratios::sharpe_with_stats(m, s, 0.0, periods_per_year)),
        sortino_ratio: sortino_ratio(&returns, 0.0, periods_per_year),
        calmar_ratio: calmar_ratio(total_return, years, dd.max_drawdown),
        beta: aligned.and_then(|(a, b)| beta(a, b)),
        max_drawdown: dd.max_drawdown,
        max_drawdown_recovery_periods: dd.recovery_periods,
        ulcer_index: ulcer_index(&returns),
        information_ratio: aligned.and_then(|(a, b)| information_ratio(a, b, periods_per_year)),
        tracking_error: aligned.and_then(|(a, b)| tracking_error(a, b, periods_per_year)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_candle(close: f64) -> Candle {
        Candle::__new(0, close, close, close, close, 1_000_000.0, None, None)
    }

    #[test]
    fn test_compute_risk_summary_flat() {
        // Constant prices → zero returns → zero VaR, no ratios
        let candles: Vec<Candle> = (0..=252).map(|_| make_candle(100.0)).collect();
        let summary = compute_risk_summary(&candles, None);
        assert_eq!(summary.var_95, Some(0.0));
        assert_eq!(summary.max_drawdown, 0.0);
        assert!(summary.sharpe_ratio.is_none());
        assert_eq!(summary.cvar_95, Some(0.0));
        assert_eq!(summary.cvar_99, Some(0.0));
        assert_eq!(summary.parametric_cvar_95, Some(0.0));
        assert_eq!(summary.omega_ratio, Some(0.0));
        assert_eq!(summary.kelly_criterion, Some(0.0));
        assert_eq!(summary.ulcer_index, 0.0);
        assert!(summary.information_ratio.is_none());
        assert!(summary.tracking_error.is_none());
    }

    #[test]
    fn test_cvar_at_least_as_severe_as_var() {
        // A volatile, mostly-declining series should have CVaR >= VaR (CVaR
        // averages the tail beyond the VaR threshold, so it's at least as bad).
        let closes: Vec<f64> = (0..60)
            .map(|i| 100.0 - i as f64 * 0.5 + if i % 5 == 0 { -8.0 } else { 0.0 })
            .collect();
        let candles: Vec<Candle> = closes.into_iter().map(make_candle).collect();
        let summary = compute_risk_summary(&candles, None);
        assert!(
            summary.cvar_95 >= summary.var_95,
            "cvar_95 ({:?}) should be >= var_95 ({:?})",
            summary.cvar_95,
            summary.var_95
        );
        assert!(summary.parametric_cvar_95 >= summary.parametric_var_95);
    }

    #[test]
    fn test_drawdown_produces_positive_ulcer_index() {
        // A single sharp drawdown followed by recovery should score a
        // positive (nonzero) Ulcer Index.
        let closes = [100.0, 110.0, 80.0, 85.0, 105.0, 115.0];
        let candles: Vec<Candle> = closes.into_iter().map(make_candle).collect();
        let summary = compute_risk_summary(&candles, None);
        assert!(summary.ulcer_index > 0.0);
        assert!(summary.max_drawdown > 0.0);
    }

    #[test]
    fn test_information_ratio_and_tracking_error_with_benchmark() {
        let asset_closes: Vec<f64> = (0..30).map(|i| 100.0 + i as f64 * 1.2).collect();
        let bench_closes: Vec<f64> = (0..30).map(|i| 100.0 + i as f64 * 0.8).collect();
        let candles: Vec<Candle> = asset_closes.into_iter().map(make_candle).collect();
        let bench_candles: Vec<Candle> = bench_closes.into_iter().map(make_candle).collect();
        let bench_returns = returns(&bench_candles);

        let summary = compute_risk_summary(&candles, Some((&returns(&candles), &bench_returns)));
        assert!(summary.information_ratio.is_some());
        assert!(summary.tracking_error.is_some());
        assert!(summary.tracking_error.unwrap() > 0.0);
        // Asset outperforms the benchmark every period -> positive excess return.
        assert!(summary.information_ratio.unwrap() > 0.0);
    }

    #[test]
    fn from_candles_annualises_by_interval() {
        use crate::Interval;
        let candles: Vec<Candle> = (0..50).map(|i| make_candle(100.0 + i as f64)).collect();
        let weekly = RiskSummary::from_candles(&candles, None, Interval::OneWeek);
        let expected = compute_risk_summary_with_periods(&candles, None, 52.0);
        assert_eq!(weekly.sharpe_ratio, expected.sharpe_ratio);
        let daily = RiskSummary::from_candles(&candles, None, Interval::OneDay);
        assert!(daily.sharpe_ratio.unwrap() > weekly.sharpe_ratio.unwrap());
    }

    fn daily(day: i64, seconds: i64, close: f64) -> Candle {
        Candle::__new(
            day * 86_400 + seconds,
            close,
            close,
            close,
            close,
            1.0,
            None,
            None,
        )
    }

    fn closes_from_returns(returns: &[f64]) -> Vec<f64> {
        let path = returns.iter().scan(100.0, |close, r| {
            *close *= 1.0 + r;
            Some(*close)
        });
        std::iter::once(100.0).chain(path).collect()
    }

    #[test]
    fn from_candles_joins_the_benchmark_on_utc_date() {
        let bench_returns = [0.01, -0.02, 0.03, -0.01, 0.02];
        let asset_returns: Vec<f64> = bench_returns.iter().map(|r| 2.0 * r).collect();
        let shared_days = [0, 1, 2, 4, 5, 6];
        let asset_closes = closes_from_returns(&asset_returns);
        let bench_closes = closes_from_returns(&bench_returns);

        let mut asset: Vec<Candle> = shared_days
            .iter()
            .zip(&asset_closes)
            .map(|(&d, &c)| daily(d, 52_200, c))
            .collect();
        asset.insert(3, daily(3, 52_200, 500.0));
        let mut bench: Vec<Candle> = shared_days
            .iter()
            .zip(&bench_closes)
            .map(|(&d, &c)| daily(d, 75_600, c))
            .collect();
        bench.push(daily(7, 75_600, 1.0));

        let summary = RiskSummary::from_candles(&asset, Some(&bench), crate::Interval::OneDay);
        assert!((summary.beta.unwrap() - 2.0).abs() < 1e-12);
        let expected_te = tracking_error(&asset_returns, &bench_returns, 252.0);
        assert!((summary.tracking_error.unwrap() - expected_te.unwrap()).abs() < 1e-12);
        let unbenchmarked = RiskSummary::from_candles(&asset, None, crate::Interval::OneDay);
        assert_eq!(unbenchmarked.beta, None);
    }

    #[test]
    fn from_candles_joins_intraday_bars_on_exact_timestamp() {
        let asset: Vec<Candle> = (0..5)
            .map(|i| daily(0, i * 3_600, 100.0 + i as f64))
            .collect();
        let shifted: Vec<Candle> = (0..5)
            .map(|i| daily(0, i * 3_600 + 60, 100.0 + i as f64))
            .collect();
        let hourly = crate::Interval::OneHour;
        assert_eq!(
            RiskSummary::from_candles(&asset, Some(&shifted), hourly).beta,
            None
        );
        let same = RiskSummary::from_candles(&asset, Some(&asset), hourly).beta;
        assert!((same.unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn test_candles_to_returns_basic() {
        let candles = vec![make_candle(100.0), make_candle(110.0), make_candle(99.0)];
        let returns = returns(&candles);
        assert_eq!(returns.len(), 2);
        assert!((returns[0] - 0.10).abs() < 1e-9);
        assert!((returns[1] - (-0.1)).abs() < 0.01);
    }

    #[test]
    fn returns_skip_non_finite_and_non_positive_closes() {
        let candles: Vec<Candle> = [100.0, f64::NAN, 110.0, 0.0, -5.0, f64::INFINITY, 99.0]
            .into_iter()
            .map(make_candle)
            .collect();
        let returns = returns(&candles);
        assert_eq!(returns.len(), 2);
        assert!((returns[0] - 0.10).abs() < 1e-12);
        assert!((returns[1] + 0.10).abs() < 1e-12);
        let summary = compute_risk_summary(&candles, None);
        assert!(summary.sharpe_ratio.is_some_and(f64::is_finite));
    }

    #[test]
    fn test_candles_to_returns_empty_and_single() {
        assert!(returns(&[]).is_empty());
        assert!(returns(&[make_candle(100.0)]).is_empty());

        for candles in [vec![], vec![make_candle(100.0)]] {
            let summary = compute_risk_summary(&candles, None);
            assert_eq!(summary.var_95, None);
            assert_eq!(summary.var_99, None);
            assert_eq!(summary.parametric_var_95, None);
            assert_eq!(summary.cvar_95, None);
            assert_eq!(summary.cvar_99, None);
            assert_eq!(summary.parametric_cvar_95, None);
            assert_eq!(summary.omega_ratio, None);
            assert_eq!(summary.kelly_criterion, None);
            assert_eq!(summary.sharpe_ratio, None);
        }

        let two = compute_risk_summary(&[make_candle(100.0), make_candle(90.0)], None);
        assert_eq!(two.var_95, Some(0.1));
        assert_eq!(two.parametric_var_95, None);
    }

    #[test]
    fn test_periods_per_year_by_calendar() {
        use crate::Interval;
        // Daily differs by asset class; calendar periodicity is shared.
        assert_eq!(
            periods_per_year(Interval::OneDay, TradingCalendar::Exchange),
            252.0
        );
        assert_eq!(
            periods_per_year(Interval::OneDay, TradingCalendar::Forex),
            260.0
        );
        assert_eq!(
            periods_per_year(Interval::OneDay, TradingCalendar::Crypto),
            365.0
        );
        assert_eq!(
            periods_per_year(Interval::OneWeek, TradingCalendar::Crypto),
            52.0
        );
        // Intraday scales daily count by session length (24h crypto > 6.5h exchange).
        assert!(
            periods_per_year(Interval::OneHour, TradingCalendar::Crypto)
                > periods_per_year(Interval::OneHour, TradingCalendar::Exchange)
        );
    }

    #[test]
    fn test_annualization_factor_changes_sharpe() {
        // Same returns, different periods_per_year → different annualised Sharpe.
        let candles: Vec<Candle> = (0..50).map(|i| make_candle(100.0 + i as f64)).collect();
        let daily = compute_risk_summary_with_periods(&candles, None, 252.0);
        let crypto = compute_risk_summary_with_periods(&candles, None, 365.0);
        assert!(daily.sharpe_ratio.is_some() && crypto.sharpe_ratio.is_some());
        assert!(crypto.sharpe_ratio.unwrap() > daily.sharpe_ratio.unwrap());
    }

    #[test]
    fn shared_stats_match_standalone_functions() {
        let returns: Vec<f64> = (0..2_000)
            .map(|i| ((i as f64 * 0.37).sin()) * 0.02 - 0.0001)
            .collect();

        let mut sorted = returns.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let (mean, std_dev) = crate::risk::ratios::mean_and_std(&returns).unwrap();

        assert_eq!(
            crate::risk::var::historical_var_sorted(&sorted, 0.95),
            crate::risk::historical_var(&returns, 0.95)
        );
        assert_eq!(
            crate::risk::var::historical_var_sorted(&sorted, 0.99),
            crate::risk::historical_var(&returns, 0.99)
        );
        assert_eq!(
            Some(crate::risk::var::parametric_var_with_stats(
                mean, std_dev, 0.95
            )),
            crate::risk::parametric_var(&returns, 0.95)
        );
        assert_eq!(
            crate::risk::ratios::sharpe_with_stats(mean, std_dev, 0.0, 252.0),
            crate::risk::sharpe_ratio(&returns, 0.0, 252.0)
        );
    }
}

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;
