use std::sync::{Arc, OnceLock};
use std::time::Duration;

use finance_query::backtesting::{
    BacktestConfig, BacktestEngine, BacktestError, BacktestResult, BollingerMeanReversion,
    DonchianBreakout, MacdSignal, RsiReversal, SmaCrossover, Strategy, SuperTrendFollow,
};
use finance_query::{Candle, Dividend, FinanceError, Interval, Ticker, TimeRange};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tracing::{error, warn};

use super::{ServiceError, ServiceResult};
use crate::graphql::types::backtest::{GqlBacktestParams, GqlStrategy};
use crate::graphql::types::enums::{GqlInterval, GqlTimeRange};

/// Most bars a single simulation may run over. Yahoo's longest daily history
/// (`^GSPC`, back to 1927) is about 24,900 bars and grows by roughly 252 a year.
pub const MAX_BACKTEST_BARS: usize = 50_000;

/// How long a request waits for a simulation slot before it is turned away.
const PERMIT_WAIT: Duration = Duration::from_secs(30);

/// Every simulation slot was taken for [`PERMIT_WAIT`].
#[derive(Debug)]
pub struct BacktestBusy;

impl std::fmt::Display for BacktestBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Backtest capacity busy, retry shortly")
    }
}

impl std::error::Error for BacktestBusy {}

fn parse_limit(raw: Option<&str>, default: usize) -> usize {
    let Some(raw) = raw else { return default };
    match raw.trim().parse::<usize>() {
        Ok(n) if n > 0 => n.min(Semaphore::MAX_PERMITS),
        _ => {
            warn!("BACKTEST_MAX_CONCURRENT={raw:?} is not a positive integer; using {default}");
            default
        }
    }
}

fn backtest_permits() -> &'static Arc<Semaphore> {
    static PERMITS: OnceLock<Arc<Semaphore>> = OnceLock::new();
    PERMITS.get_or_init(|| {
        let default = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));
        let raw = std::env::var("BACKTEST_MAX_CONCURRENT").ok();
        Arc::new(Semaphore::new(parse_limit(raw.as_deref(), default)))
    })
}

async fn acquire_slot(
    permits: &Arc<Semaphore>,
    wait: Duration,
) -> Result<OwnedSemaphorePermit, ServiceError> {
    match tokio::time::timeout(wait, permits.clone().acquire_owned()).await {
        Ok(permit) => Ok(permit?),
        Err(_) => Err(Box::new(BacktestBusy)),
    }
}

fn build_strategy(strategy: GqlStrategy, p: &GqlBacktestParams) -> Box<dyn Strategy> {
    match strategy {
        GqlStrategy::SmaCrossover => Box::new(SmaCrossover::new(
            p.fast_period.unwrap_or(10) as usize,
            p.slow_period.unwrap_or(20) as usize,
        )),
        GqlStrategy::RsiReversal => {
            let mut s = RsiReversal::new(p.period.unwrap_or(14) as usize);
            if p.oversold.is_some() || p.overbought.is_some() {
                s = s.with_thresholds(p.oversold.unwrap_or(30.0), p.overbought.unwrap_or(70.0));
            }
            Box::new(s)
        }
        GqlStrategy::MacdSignal => Box::new(MacdSignal::new(
            p.fast_period.unwrap_or(12) as usize,
            p.slow_period.unwrap_or(26) as usize,
            p.signal_period.unwrap_or(9) as usize,
        )),
        GqlStrategy::BollingerMeanReversion => {
            let mut s = BollingerMeanReversion::new(
                p.period.unwrap_or(20) as usize,
                p.std_dev.unwrap_or(2.0),
            );
            if let Some(exit) = p.exit_at_middle {
                s = s.exit_at_middle(exit);
            }
            Box::new(s)
        }
        GqlStrategy::SupertrendFollow => Box::new(SuperTrendFollow::new(
            p.period.unwrap_or(10) as usize,
            p.multiplier.unwrap_or(3.0),
        )),
        GqlStrategy::DonchianBreakout => {
            let mut s = DonchianBreakout::new(p.period.unwrap_or(20) as usize);
            if let Some(exit) = p.exit_at_middle {
                s = s.exit_at_middle(exit);
            }
            Box::new(s)
        }
    }
}

/// Every knob falls back to the library default, except `bars_per_year`, which
/// follows the interval so annualized metrics and financing costs match the bar
/// size rather than assuming daily bars.
fn build_config(p: &GqlBacktestParams, interval: Interval) -> Result<BacktestConfig, ServiceError> {
    let mut builder = BacktestConfig::builder().bars_per_year(interval.bars_per_year());
    if let Some(v) = p.initial_capital {
        builder = builder.initial_capital(v);
    }
    if let Some(v) = p.commission_rate {
        builder = builder.commission_rate(v);
    }
    if let Some(v) = p.slippage_rate {
        builder = builder.slippage_rate(v);
    }
    if let Some(v) = p.position_size_fraction {
        builder = builder.position_size_fraction(v);
    }
    if let Some(v) = p.allow_short {
        builder = builder.allow_short(v);
    }
    if let Some(v) = p.stop_loss_rate {
        builder = builder.stop_loss_rate(v);
    }
    if let Some(v) = p.take_profit_rate {
        builder = builder.take_profit_rate(v);
    }
    if let Some(v) = p.max_leverage {
        builder = builder.max_leverage(v);
    }
    if let Some(v) = p.maintenance_margin_rate {
        builder = builder.maintenance_margin_rate(v);
    }
    if let Some(v) = p.short_borrow_rate {
        builder = builder.short_borrow_rate(v);
    }
    if let Some(v) = p.margin_interest_rate {
        builder = builder.margin_interest_rate(v);
    }
    builder.build().map_err(|e| Box::new(e) as ServiceError)
}

/// Fetch `symbol`'s bars and dividends, then run `strategy` over them on the
/// blocking pool, at most `BACKTEST_MAX_CONCURRENT` simulations at a time.
///
/// A slot is taken before the fetch so a burst does not buffer every chart,
/// and a wait past [`PERMIT_WAIT`] fails with [`BacktestBusy`]. Fetch failures
/// keep their [`FinanceError`] (an unknown symbol stays a 404), and a series
/// longer than [`MAX_BACKTEST_BARS`] is rejected as a bad request.
pub async fn simulate<S: Strategy + 'static>(
    symbol: &str,
    strategy: S,
    interval: Interval,
    range: TimeRange,
    config: BacktestConfig,
) -> Result<BacktestResult, ServiceError> {
    config.validate()?;
    let permit = acquire_slot(backtest_permits(), PERMIT_WAIT).await?;
    let ticker = Ticker::new(symbol).await?;
    let (chart, dividends) = tokio::join!(ticker.chart(interval, range), ticker.dividends(range));
    let chart = chart?;
    simulate_bars(
        permit,
        ticker.symbol(),
        chart.candles,
        dividends.unwrap_or_default(),
        strategy,
        config,
    )
    .await
}

/// The slot moves into the blocking closure so it frees when the simulation
/// ends, even if the request is cancelled while the closure still runs.
async fn simulate_bars<S: Strategy + 'static>(
    permit: OwnedSemaphorePermit,
    symbol: &str,
    candles: Vec<Candle>,
    dividends: Vec<Dividend>,
    strategy: S,
    config: BacktestConfig,
) -> Result<BacktestResult, ServiceError> {
    if candles.len() > MAX_BACKTEST_BARS {
        return Err(Box::new(FinanceError::InvalidParameter {
            param: "range".into(),
            reason: format!(
                "{} bars exceeds the {MAX_BACKTEST_BARS}-bar backtest limit; use a coarser interval or shorter range",
                candles.len()
            ),
        }));
    }
    let symbol = symbol.to_string();
    let joined = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        BacktestEngine::new(config).run_with_dividends(&symbol, &candles, strategy, &dividends)
    })
    .await;
    match joined {
        Ok(result) => Ok(result?),
        Err(e) => {
            error!("backtest simulation aborted: {e}");
            Err(Box::new(BacktestError::strategy("simulation aborted")))
        }
    }
}

pub async fn run_backtest(
    cache: &crate::cache::Cache,
    symbol: &str,
    strategy: GqlStrategy,
    interval: GqlInterval,
    range: GqlTimeRange,
    params: GqlBacktestParams,
) -> ServiceResult {
    let (interval_str, range_str) = (interval.as_str(), range.as_str());
    let (interval, range) = (interval.into(), range.into());
    // A run is fully determined by its inputs, so the knobs belong in the key.
    let knobs = serde_json::to_string(&params).unwrap_or_default();
    let cache_key = crate::cache::Cache::key(
        "backtest",
        &[
            &symbol.to_uppercase(),
            strategy.as_str(),
            interval_str,
            range_str,
            &knobs,
        ],
    );
    let symbol = symbol.to_string();

    cache
        .get_or_fetch(
            &cache_key,
            crate::cache::ttl::HISTORICAL,
            crate::cache::is_market_open(),
            || async move {
                let config = build_config(&params, interval)?;
                let result = simulate(
                    &symbol,
                    build_strategy(strategy, &params),
                    interval,
                    range,
                    config,
                )
                .await?;
                serde_json::to_value(&result).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::error::to_gql_error;

    fn candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let close = 100.0 + (i as f64 / 5.0).sin() * 10.0;
                Candle::__new(
                    1_600_000_000 + i as i64 * 86_400,
                    close,
                    close + 1.0,
                    close - 1.0,
                    close,
                    1_000.0,
                    None,
                    None,
                )
            })
            .collect()
    }

    async fn run(permits: &Arc<Semaphore>, n: usize) -> Result<BacktestResult, ServiceError> {
        let permit = permits.clone().acquire_owned().await?;
        simulate_bars(
            permit,
            "TEST",
            candles(n),
            Vec::new(),
            SmaCrossover::new(5, 10),
            BacktestConfig::default(),
        )
        .await
    }

    fn status_of(err: ServiceError) -> Option<async_graphql::Value> {
        to_gql_error(err)
            .extensions
            .and_then(|ext| ext.get("status").cloned())
    }

    struct Gated {
        inner: SmaCrossover,
        started: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
        release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl Strategy for Gated {
        fn name(&self) -> &str {
            self.inner.name()
        }

        fn required_indicators(&self) -> Vec<(String, finance_query::indicators::Indicator)> {
            self.inner.required_indicators()
        }

        fn setup(&mut self, indicators: &std::collections::HashMap<String, Vec<Option<f64>>>) {
            self.started.lock().unwrap().send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            self.inner.setup(indicators);
        }

        fn on_candle(
            &self,
            ctx: &finance_query::backtesting::StrategyContext,
        ) -> finance_query::backtesting::Signal {
            self.inner.on_candle(ctx)
        }

        fn warmup_period(&self) -> usize {
            self.inner.warmup_period()
        }
    }

    #[tokio::test]
    async fn a_series_over_the_bar_cap_is_a_bad_request() {
        let err = run(&Arc::new(Semaphore::new(1)), MAX_BACKTEST_BARS + 1)
            .await
            .unwrap_err();
        assert_eq!(status_of(err), Some(async_graphql::Value::from(400)));
    }

    #[tokio::test]
    async fn a_series_within_the_cap_simulates() {
        let result = run(&Arc::new(Semaphore::new(1)), 60).await.unwrap();
        assert_eq!(result.symbol, "TEST");
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_past_the_deadline_is_service_unavailable() {
        let permits = Arc::new(Semaphore::new(1));
        let _held = permits.acquire().await.unwrap();
        let err = acquire_slot(&permits, PERMIT_WAIT).await.unwrap_err();
        assert!(err.downcast_ref::<BacktestBusy>().is_some());
        assert_eq!(status_of(err), Some(async_graphql::Value::from(503)));
    }

    #[tokio::test]
    async fn a_free_slot_is_acquired() {
        let permits = Arc::new(Semaphore::new(1));
        assert!(acquire_slot(&permits, PERMIT_WAIT).await.is_ok());
    }

    #[tokio::test]
    async fn a_cancelled_request_keeps_its_slot_until_the_simulation_ends() {
        let permits = Arc::new(Semaphore::new(1));
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let strategy = Gated {
            inner: SmaCrossover::new(5, 10),
            started: std::sync::Mutex::new(started_tx),
            release: std::sync::Mutex::new(release_rx),
        };
        let permit = permits.clone().acquire_owned().await.unwrap();
        let request = tokio::spawn(simulate_bars(
            permit,
            "TEST",
            candles(60),
            Vec::new(),
            strategy,
            BacktestConfig::default(),
        ));
        tokio::task::spawn_blocking(move || started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        assert_eq!(permits.available_permits(), 0);

        release_tx.send(()).unwrap();
        let _slot = permits.acquire().await.unwrap();
    }

    #[test]
    fn the_concurrency_limit_is_parsed_clamped_and_defaulted() {
        assert_eq!(parse_limit(None, 3), 3);
        assert_eq!(parse_limit(Some(" 8 "), 3), 8);
        assert_eq!(parse_limit(Some("0"), 3), 3);
        assert_eq!(parse_limit(Some("many"), 3), 3);
        assert_eq!(
            parse_limit(Some("18446744073709551615"), 3),
            Semaphore::MAX_PERMITS
        );
    }
}
