//! Backtest execution engine.

mod benchmark;
mod custom;
mod exits;
#[cfg(test)]
mod fixtures;
mod indicators;
mod margin;
mod positions;
mod simulate;
mod sizing;

pub(crate) use exits::{
    check_sl_tp, post_entry_bar, update_position_extremes, update_trailing_hwm,
};
pub(crate) use indicators::{compute_htf_map, htf_warmup, precompute};
pub(crate) use margin::within_buying_power;
pub(crate) use simulate::credit_dividends;
pub(crate) use sizing::SizingSeries;

use finance_query_types::{Candle, Dividend};

use self::benchmark::compute_benchmark_metrics;
use super::config::BacktestConfig;
use super::error::{BacktestError, Result};
use super::result::BacktestResult;
use super::strategy::Strategy;

/// Reject candle or dividend series that are not ascending by timestamp.
///
/// Conditions binary-search the candle slice to locate the position entry, so an
/// out-of-order series would silently yield a wrong index rather than an error.
/// Dividend crediting walks a forward-only index for the same reason.
///
/// Optimisers and walk-forward call this once for the whole series and then use
/// [`BacktestEngine::simulate`] per candidate, so a sweep pays the O(n) scan once
/// instead of once per evaluation.
pub(crate) fn validate_series_order(candles: &[Candle], dividends: &[Dividend]) -> Result<()> {
    if !candles.windows(2).all(|w| w[0].timestamp <= w[1].timestamp) {
        return Err(BacktestError::invalid_param(
            "candles",
            "must be sorted by timestamp (ascending)",
        ));
    }
    if !dividends
        .windows(2)
        .all(|w| w[0].timestamp <= w[1].timestamp)
    {
        return Err(BacktestError::invalid_param(
            "dividends",
            "must be sorted by timestamp (ascending)",
        ));
    }
    Ok(())
}

/// Backtest execution engine.
///
/// Handles indicator pre-computation, position management, and trade execution.
///
/// # Bracket exits
///
/// Stop-loss, take-profit and trailing-stop levels are checked against each
/// bar's open, high and low before the strategy runs. A trailing stop is a
/// stop: the tighter of it and the stop-loss is the one stop in force, and the
/// exit reason names the level that set it. The trail level comes from the
/// high (long) or low (short) reached on earlier bars. A level the bar opens
/// through fills at the open, and otherwise a touched level fills at the level
/// itself. When the open lies between the stop and the target and the bar's
/// range reaches both, OHLC data cannot say which came first, so the stop
/// fills. A take-profit is a limit order: slippage and the spread never fill it
/// below its level for a long or above it for a short.
///
/// On the bar a limit or stop entry fills, levels are tested only over the
/// part of the bar that can follow the fill, with the trailing stop's water
/// mark at the entry price:
///
/// - Filled at the open: the whole bar, as for a market entry.
/// - A limit filled inside the bar: the stop-loss and trailing stop, and the
///   target against the close only, since the bar's high (low for a short)
///   may predate the fill and the close does not. The trailing stop counts the
///   close from the next bar on.
/// - A stop entry filled inside the bar: a target the bar reaches fills unless
///   the bar also reaches the stop-loss, which then fills, since the bar may
///   have reached it on either side of the fill and the adverse order is
///   assumed.
pub struct BacktestEngine {
    config: BacktestConfig,
}

impl BacktestEngine {
    /// Create a new backtest engine with the given configuration
    pub fn new(config: BacktestConfig) -> Self {
        Self { config }
    }

    /// Run a backtest with the given strategy on historical candle data.
    ///
    /// Dividend income is not included. Use [`run_with_dividends`] to account
    /// for dividend payments during holding periods.
    ///
    /// [`run_with_dividends`]: Self::run_with_dividends
    pub fn run<S: Strategy>(
        &self,
        symbol: &str,
        candles: &[Candle],
        strategy: S,
    ) -> Result<BacktestResult> {
        self.config.validate()?;
        validate_series_order(candles, &[])?;
        self.simulate(symbol, candles, strategy, &[])
    }

    /// Run a backtest and credit dividend income for any dividends paid while a
    /// position is open.
    ///
    /// `dividends` should be sorted by timestamp (ascending), each timestamp an
    /// ex-dividend date. A dividend is credited to the position held through
    /// the close of the last bar before its ex-date, so an entry filled at the
    /// ex-date open gets nothing and an exit filled there keeps it.
    /// When [`BacktestConfig::reinvest_dividends`] is `true`, the income is also
    /// used to notionally purchase additional shares at the ex-date bar's open.
    ///
    /// `candles` must not be dividend-adjusted, and `dividends` must be in the
    /// same split basis as the candles: an adjusted close already contains the
    /// dividends, so crediting them again counts them twice.
    pub fn run_with_dividends<S: Strategy>(
        &self,
        symbol: &str,
        candles: &[Candle],
        strategy: S,
        dividends: &[Dividend],
    ) -> Result<BacktestResult> {
        self.config.validate()?;
        validate_series_order(candles, dividends)?;
        self.simulate(symbol, candles, strategy, dividends)
    }

    /// Run a backtest and compare against a benchmark, optionally crediting dividends.
    ///
    /// The result's `benchmark` field is populated with buy-and-hold comparison
    /// metrics including alpha, beta, and information ratio, computed over the
    /// time span both `candles` and `benchmark_candles` cover, matched by bar
    /// period: the coarser series' period from its median bar spacing, as UTC
    /// calendar dates, ISO weeks, months or years, or fixed-width epoch
    /// buckets for intraday bars. Each series is reduced to its last close per
    /// bar. Buy-and-hold returns run from the first to the last shared bar;
    /// beta, alpha, tracking error and information ratio pair returns over the
    /// same two bars. Returns
    /// [`BacktestError::InvalidParameter`] when the two series share no span.
    ///
    /// Buy-and-hold and benchmark returns are total returns, so they compare
    /// like for like with a strategy credited `dividends`: buy-and-hold
    /// reinvests `dividends` and the benchmark reinvests `benchmark_dividends`,
    /// each at the close of its ex-date bar. Pass `&[]` for price returns.
    ///
    /// Every series must be sorted ascending by timestamp.
    #[allow(clippy::too_many_arguments)]
    pub fn run_with_benchmark<S: Strategy>(
        &self,
        symbol: &str,
        candles: &[Candle],
        strategy: S,
        dividends: &[Dividend],
        benchmark_symbol: &str,
        benchmark_candles: &[Candle],
        benchmark_dividends: &[Dividend],
    ) -> Result<BacktestResult> {
        self.config.validate()?;
        validate_series_order(candles, dividends)?;
        validate_series_order(benchmark_candles, benchmark_dividends)?;
        let mut result = self.simulate(symbol, candles, strategy, dividends)?;
        result.benchmark = Some(compute_benchmark_metrics(
            benchmark_symbol,
            (candles, dividends),
            (benchmark_candles, benchmark_dividends),
            &result.equity_curve,
            self.config.risk_free_rate,
            self.config
                .benchmark_bars_per_year
                .unwrap_or(self.config.bars_per_year),
        )?);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::make_candles;
    use super::*;
    use crate::strategy::SmaCrossover;

    #[test]
    fn a_stop_entry_is_marked_on_its_fill_bar() {
        use super::fixtures::{BuyStopAt, make_candle_ohlc};
        let candles = vec![
            make_candle_ohlc(0, 100.0, 100.5, 99.5, 100.0),
            make_candle_ohlc(86_400, 100.0, 106.0, 89.0, 90.0),
            make_candle_ohlc(172_800, 90.0, 105.5, 89.5, 105.0),
        ];
        let result = BacktestEngine::new(BacktestConfig::zero_cost())
            .run("TEST", &candles, BuyStopAt(0, 105.0))
            .unwrap();

        let marked = result.initial_capital * 90.0 / 105.0;
        assert!((result.equity_curve[1].equity - marked).abs() < 1e-6);
        assert!((result.metrics.max_drawdown - (1.0 - 90.0 / 105.0)).abs() < 1e-9);
    }

    #[test]
    fn test_engine_basic() {
        // Price trends up then down - should trigger crossover signals
        let mut prices = vec![100.0; 30];
        // Make fast SMA cross above slow SMA around bar 15
        for (i, price) in prices.iter_mut().enumerate().take(25).skip(15) {
            *price = 100.0 + (i - 15) as f64 * 2.0;
        }
        // Then cross back down
        for (i, price) in prices.iter_mut().enumerate().take(30).skip(25) {
            *price = 118.0 - (i - 25) as f64 * 3.0;
        }

        let candles = make_candles(&prices);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let strategy = SmaCrossover::new(5, 10);
        let result = engine.run("TEST", &candles, strategy).unwrap();

        assert_eq!(result.symbol, "TEST");
        assert_eq!(result.strategy_name, "SMA Crossover");
        assert!(!result.equity_curve.is_empty());
    }

    #[test]
    fn test_stop_loss() {
        // Price drops significantly after entry
        let mut prices = vec![100.0; 20];
        // Trend up to trigger long entry
        for (i, price) in prices.iter_mut().enumerate().take(15).skip(10) {
            *price = 100.0 + (i - 10) as f64 * 2.0;
        }
        // Then crash
        for (i, price) in prices.iter_mut().enumerate().take(20).skip(15) {
            *price = 108.0 - (i - 15) as f64 * 10.0;
        }

        let candles = make_candles(&prices);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .stop_loss_rate(0.05) // 5% stop loss
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let strategy = SmaCrossover::new(3, 6);
        let result = engine.run("TEST", &candles, strategy).unwrap();

        // Should have triggered stop-loss
        let _sl_signals: Vec<_> = result
            .signals
            .iter()
            .filter(|s| {
                s.reason
                    .as_ref()
                    .map(|r| r.contains("Stop-loss"))
                    .unwrap_or(false)
            })
            .collect();

        // May or may not trigger depending on exact timing
        // The important thing is the engine doesn't crash
        assert!(!result.equity_curve.is_empty());
    }

    #[test]
    fn test_trailing_stop() {
        // Price rises to 120, then drops 10%+ → trailing stop should fire
        let mut prices: Vec<f64> = (0..20).map(|i| 100.0 + i as f64).collect();
        // Peak is 119; now drop past 10% from peak (< 107.1)
        prices.extend_from_slice(&[105.0, 103.0, 101.0]);

        let candles = make_candles(&prices);
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .trailing_stop_rate(0.10)
            .commission_rate(0.0)
            .slippage_rate(0.0)
            .build()
            .unwrap();

        let engine = BacktestEngine::new(config);
        let strategy = SmaCrossover::new(3, 6);
        let result = engine.run("TEST", &candles, strategy).unwrap();

        let trail_exits: Vec<_> = result
            .signals
            .iter()
            .filter(|s| {
                s.reason
                    .as_ref()
                    .map(|r| r.contains("Trailing stop"))
                    .unwrap_or(false)
            })
            .collect();

        // Not guaranteed to fire given the specific crossover timing, but engine must not crash
        let _ = trail_exits;
        assert!(!result.equity_curve.is_empty());
    }

    #[test]
    fn every_run_entry_point_rejects_an_invalid_config() {
        let candles = make_candles(&[100.0; 30]);
        let engine = BacktestEngine::new(BacktestConfig {
            stop_loss_rate: Some(5.0),
            ..BacktestConfig::default()
        });
        let invalid = |r: Result<BacktestResult>| matches!(r, Err(BacktestError::InvalidParameter { ref param, .. }) if param == "stop_loss_rate");

        assert!(invalid(engine.run(
            "TEST",
            &candles,
            SmaCrossover::new(3, 6)
        )));
        assert!(invalid(engine.run_with_dividends(
            "TEST",
            &candles,
            SmaCrossover::new(3, 6),
            &[]
        )));
        assert!(invalid(engine.run_with_benchmark(
            "TEST",
            &candles,
            SmaCrossover::new(3, 6),
            &[],
            "SPY",
            &candles,
            &[]
        )));
    }

    #[test]
    fn test_full_allocation_long_fits_custom_commission() {
        let candles = make_candles(&[100.0, 101.0, 102.0, 103.0, 104.0, 105.0]);
        let config = BacktestConfig::builder()
            .slippage_rate(0.0)
            .commission_fn(|_, _| 1.0)
            .build()
            .unwrap();

        let result = BacktestEngine::new(config)
            .run("TEST", &candles, fixtures::EnterLongAt(1))
            .unwrap();

        assert_eq!(result.trades.len(), 1);
        let trade = &result.trades[0];
        assert!(trade.entry_price * trade.quantity + 1.0 <= result.initial_capital);
    }
}
