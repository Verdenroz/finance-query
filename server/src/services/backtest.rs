use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use finance_query::backtesting::{
    BacktestConfig, BacktestEngine, BacktestError, BacktestResult, BollingerMeanReversion,
    DonchianBreakout, MacdSignal, RsiReversal, SmaCrossover, Strategy, StrategySpec,
    SupertrendFollow,
};
use finance_query::{Candle, ChartMeta, Dividend, FinanceError, Interval, Ticker, TimeRange};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tracing::{error, warn};

use super::{ServiceError, ServiceResult};
use crate::graphql::types::backtest::{
    GqlBacktestConfig, GqlStrategy, GqlStrategyChoice, GqlStrategyParams,
};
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

/// Build a prebuilt strategy, each unset knob taking the strategy's default.
pub fn build_prebuilt(strategy: GqlStrategy, p: &GqlStrategyParams) -> Box<dyn Strategy> {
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
        GqlStrategy::SupertrendFollow => Box::new(SupertrendFollow::new(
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
/// size rather than assuming daily bars. [`simulate`] moves it onto the
/// symbol's trading calendar once the chart is fetched.
pub fn build_config(
    p: &GqlBacktestConfig,
    interval: Interval,
) -> Result<BacktestConfig, ServiceError> {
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
/// and a wait past [`PERMIT_WAIT`] fails with [`BacktestBusy`]. A chart fetch
/// failure keeps its [`FinanceError`] (an unknown symbol stays a 404), and a
/// series longer than [`MAX_BACKTEST_BARS`] is rejected as a bad request. A
/// symbol whose provider serves no dividends runs without them; any other
/// dividend fetch failure runs without them and says so in `diagnostics`.
/// `config.bars_per_year` is replaced by `interval` bars in a year of the
/// calendar the charted instrument trades on, so crypto annualises over 365
/// days and currency pairs over 260.
pub async fn simulate<S: Strategy + 'static>(
    symbol: &str,
    strategy: S,
    interval: Interval,
    range: TimeRange,
    config: BacktestConfig,
) -> Result<Simulation, ServiceError> {
    config.validate()?;
    let permit = acquire_slot(backtest_permits(), PERMIT_WAIT).await?;
    let ticker = Ticker::new(symbol).await?;
    let (chart, dividends) = tokio::join!(ticker.chart(interval, range), ticker.dividends(range));
    let (candles, config) = match chart {
        Ok(chart) => {
            let config = on_calendar(config, &chart.meta, interval);
            (Ok(chart.candles), config)
        }
        Err(error) => (Err(error), config),
    };
    simulate_fetched(
        permit,
        ticker.symbol(),
        candles,
        dividends,
        strategy,
        config,
    )
    .await
}

fn on_calendar(mut config: BacktestConfig, meta: &ChartMeta, interval: Interval) -> BacktestConfig {
    config.bars_per_year = meta.bars_per_year(interval);
    config
}

/// A finished simulation and whether it ran on every input it asked for.
pub struct Simulation {
    /// The backtest itself.
    pub result: BacktestResult,
    /// `false` when the dividend fetch failed and the run went without dividends.
    pub complete: bool,
}

async fn simulate_fetched<S: Strategy + 'static>(
    permit: OwnedSemaphorePermit,
    symbol: &str,
    candles: Result<Vec<Candle>, FinanceError>,
    dividends: Result<Vec<Dividend>, FinanceError>,
    strategy: S,
    config: BacktestConfig,
) -> Result<Simulation, ServiceError> {
    let candles = candles?;
    let (dividends, failure) = match dividends {
        Ok(dividends) => (dividends, None),
        Err(error) if error.is_not_served() => (Vec::new(), None),
        Err(error) => (Vec::new(), Some(error)),
    };
    let mut result = simulate_bars(permit, symbol, candles, dividends, strategy, config).await?;
    let complete = failure.is_none();
    if let Some(error) = failure {
        result.diagnostics.push(format!(
            "dividend fetch failed, dividend income omitted: {error}"
        ));
    }
    Ok(Simulation { result, complete })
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
        return Err(Box::new(FinanceError::invalid_parameter(
            "range",
            format!(
                "{} bars exceeds the {MAX_BACKTEST_BARS}-bar backtest limit; use a coarser interval or shorter range",
                candles.len()
            ),
        )));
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

/// The caller named both a prebuilt strategy and a spec, or neither.
pub fn needs_one_strategy() -> ServiceError {
    Box::new(FinanceError::invalid_parameter(
        "strategy, spec",
        "give exactly one of `strategy` or `spec`",
    ))
}

/// Validate a caller-supplied spec against the default limits.
pub fn parse_spec(value: Value) -> Result<StrategySpec, ServiceError> {
    StrategySpec::from_value(value).map_err(|e| Box::new(e) as ServiceError)
}

/// A spec carries its own parameters, so prebuilt-strategy knobs have no meaning with it.
pub fn reject_strategy_knobs(set: &[&str]) -> Result<(), ServiceError> {
    match set.is_empty() {
        true => Ok(()),
        false => Err(Box::new(FinanceError::invalid_parameter(
            set.join(", "),
            "strategy-specific parameters cannot be combined with `spec`",
        ))),
    }
}

fn spec_digest(spec: &StrategySpec) -> String {
    Sha256::digest(spec.to_value().to_string())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

enum Chosen {
    Prebuilt(GqlStrategy, GqlStrategyParams),
    Spec(Box<StrategySpec>),
}

impl Chosen {
    fn key(&self) -> String {
        match self {
            Self::Prebuilt(strategy, params) => format!(
                "{}-{}",
                strategy.as_str(),
                serde_json::to_string(params).unwrap_or_default()
            ),
            Self::Spec(spec) => format!("spec-{}", spec_digest(spec)),
        }
    }

    fn build(&self) -> Result<Box<dyn Strategy>, ServiceError> {
        match self {
            Self::Prebuilt(strategy, params) => Ok(build_prebuilt(*strategy, params)),
            Self::Spec(spec) => Ok(spec.build()?),
        }
    }
}

fn choose(
    strategy: Option<GqlStrategyChoice>,
    spec: Option<Value>,
    config: GqlBacktestConfig,
) -> Result<(Chosen, GqlBacktestConfig), ServiceError> {
    let value = match (strategy, spec) {
        (Some(choice), None) => return Ok((Chosen::Prebuilt(choice.id, choice.params), config)),
        (None, Some(value)) => value,
        _ => return Err(needs_one_strategy()),
    };
    let spec = parse_spec(value)?;
    let allow_short = config.allow_short.or(spec.has_short().then_some(true));
    Ok((
        Chosen::Spec(Box::new(spec)),
        GqlBacktestConfig {
            allow_short,
            ..config
        },
    ))
}

fn backtest_key(
    symbol: &str,
    chosen: &Chosen,
    interval: &str,
    range: &str,
    config: &GqlBacktestConfig,
) -> String {
    // A run is fully determined by its inputs, so the knobs belong in the key.
    let knobs = serde_json::to_string(config).unwrap_or_default();
    crate::cache::Cache::key(
        "backtest",
        &[
            &symbol.to_uppercase(),
            &chosen.key(),
            interval,
            range,
            &knobs,
        ],
    )
}

pub async fn run_backtest(
    cache: &crate::cache::Cache,
    symbol: &str,
    strategy: Option<GqlStrategyChoice>,
    spec: Option<Value>,
    interval: GqlInterval,
    range: GqlTimeRange,
    config: GqlBacktestConfig,
) -> ServiceResult {
    let (chosen, config) = choose(strategy, spec, config)?;
    let cache_key = backtest_key(symbol, &chosen, interval.as_str(), range.as_str(), &config);
    let (interval, range) = (interval.into(), range.into());
    let symbol = symbol.to_string();

    let complete = AtomicBool::new(true);
    let complete = &complete;
    cache
        .get_or_fetch_complete(
            &cache_key,
            crate::cache::ttl::HISTORICAL,
            crate::cache::is_market_open(),
            |_| complete.load(Ordering::Relaxed),
            || async move {
                let config = build_config(&config, interval)?;
                let simulation =
                    simulate(&symbol, chosen.build()?, interval, range, config).await?;
                complete.store(simulation.complete, Ordering::Relaxed);
                serde_json::to_value(&simulation.result).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::error::to_gql_error;
    use finance_query::QuoteType;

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

        fn required_indicators(&self) -> Vec<finance_query::indicators::Indicator> {
            self.inner.required_indicators()
        }

        fn setup(
            &mut self,
            indicators: finance_query::backtesting::IndicatorSeries<'_>,
        ) -> finance_query::backtesting::Result<()> {
            self.started.lock().unwrap().send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            self.inner.setup(indicators)?;
            Ok(())
        }

        fn on_candle(
            &self,
            ctx: &finance_query::backtesting::StrategyContext,
        ) -> finance_query::backtesting::Result<finance_query::backtesting::Signal> {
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

    async fn run_fetched(
        dividends: Result<Vec<Dividend>, FinanceError>,
    ) -> Result<BacktestResult, ServiceError> {
        Ok(simulate_dividends(dividends).await?.result)
    }

    async fn simulate_dividends(
        dividends: Result<Vec<Dividend>, FinanceError>,
    ) -> Result<Simulation, ServiceError> {
        let permit = Arc::new(Semaphore::new(1)).acquire_owned().await?;
        simulate_fetched(
            permit,
            "TEST",
            Ok(candles(60)),
            dividends,
            SmaCrossover::new(5, 10),
            BacktestConfig::default(),
        )
        .await
    }

    #[tokio::test]
    async fn only_a_failed_dividend_fetch_leaves_a_run_incomplete() {
        let failure = FinanceError::invalid_parameter("range", "no dividends");
        assert!(!simulate_dividends(Err(failure)).await.unwrap().complete);
        let unsupported = FinanceError::not_supported(
            finance_query::Provider::CoinGecko,
            finance_query::Operation::Chart,
            Vec::new(),
        );
        assert!(simulate_dividends(Err(unsupported)).await.unwrap().complete);
        assert!(simulate_dividends(Ok(Vec::new())).await.unwrap().complete);
    }

    fn mentions_dividends(result: &BacktestResult) -> bool {
        result.diagnostics.iter().any(|d| d.contains("dividend"))
    }

    #[tokio::test]
    async fn a_provider_without_dividends_runs_without_them() {
        let unsupported = FinanceError::not_supported(
            finance_query::Provider::CoinGecko,
            finance_query::Operation::Chart,
            Vec::new(),
        );
        let result = run_fetched(Err(unsupported)).await.unwrap();
        assert!(!mentions_dividends(&result));
        assert!(!mentions_dividends(
            &run_fetched(Ok(Vec::new())).await.unwrap()
        ));
    }

    #[tokio::test]
    async fn a_failed_dividend_fetch_runs_with_a_diagnostic() {
        let failure = FinanceError::invalid_parameter("range", "no dividends");
        let result = run_fetched(Err(failure)).await.unwrap();
        assert!(mentions_dividends(&result));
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

    fn spec_value() -> Value {
        serde_json::json!({
            "entry": {"crossesAbove": [{"sma": 5}, {"sma": 10}]},
            "exit": {"crossesBelow": [{"sma": 5}, {"sma": 10}]},
        })
    }

    fn status_and_message(err: ServiceError) -> (Option<async_graphql::Value>, String) {
        let gql = to_gql_error(err);
        let status = gql
            .extensions
            .as_ref()
            .and_then(|e| e.get("status").cloned());
        (status, gql.message)
    }

    fn choose_with(
        spec: Value,
        config: GqlBacktestConfig,
    ) -> Result<(Chosen, GqlBacktestConfig), ServiceError> {
        choose(None, Some(spec), config)
    }

    fn short_spec() -> Value {
        serde_json::json!({
            "entry": {"above": ["close", {"sma": 5}]},
            "exit": {"below": ["close", {"sma": 5}]},
            "short": {
                "entry": {"below": ["close", {"sma": 5}]},
                "exit": {"above": ["close", {"sma": 5}]},
            },
        })
    }

    fn key_of(spec: Value, config: GqlBacktestConfig) -> String {
        let (chosen, config) = choose_with(spec, config).ok().unwrap();
        backtest_key("AAPL", &chosen, "1d", "1y", &config)
    }

    #[test]
    fn crypto_and_currency_annualise_on_their_own_calendars() {
        let config = build_config(&GqlBacktestConfig::default(), Interval::OneHour).unwrap();
        for (instrument_type, bars_per_year) in [
            (QuoteType::Equity, 1_764.0),
            (QuoteType::Cryptocurrency, 8_760.0),
            (QuoteType::Currency, 6_240.0),
        ] {
            let meta = finance_query::init!(ChartMeta {
                instrument_type: Some(instrument_type),
                ..Default::default()
            });
            let config = on_calendar(config.clone(), &meta, Interval::OneHour);
            assert_eq!(config.bars_per_year, bars_per_year);
        }
    }

    #[test]
    fn naming_both_or_neither_is_a_bad_request() {
        let sma = || GqlStrategyChoice {
            id: GqlStrategy::SmaCrossover,
            params: GqlStrategyParams::default(),
        };
        for (strategy, spec) in [(Some(sma()), Some(spec_value())), (None, None)] {
            let err = choose(strategy, spec, GqlBacktestConfig::default())
                .err()
                .unwrap();
            let (status, message) = status_and_message(err);
            assert_eq!(status, Some(async_graphql::Value::from(400)));
            assert!(message.contains("strategy") && message.contains("spec"));
        }
    }

    #[test]
    fn an_invalid_spec_is_a_bad_request_naming_its_path() {
        let spec = serde_json::json!({"entry": {"above": ["close", {"nope": 1}]}, "exit": {"stopLoss": 0.05}});
        let err = choose_with(spec, GqlBacktestConfig::default())
            .err()
            .unwrap();
        let (status, message) = status_and_message(err);
        assert_eq!(status, Some(async_graphql::Value::from(400)));
        assert!(message.contains("entry"), "{message}");
    }

    #[test]
    fn two_spellings_of_one_spec_share_a_key_that_no_prebuilt_strategy_has() {
        let long = serde_json::json!({
            "entry": {"crossesAbove": [{"sma": {"period": 5}}, {"sma": {"period": 10}}]},
            "exit": {"crossesBelow": [{"sma": 5}, {"sma": 10}]},
        });
        let config = GqlBacktestConfig::default();
        let a = key_of(spec_value(), config.clone());
        assert_eq!(a, key_of(long, config.clone()));
        let prebuilt = backtest_key(
            "AAPL",
            &Chosen::Prebuilt(GqlStrategy::SmaCrossover, GqlStrategyParams::default()),
            "1d",
            "1y",
            &config,
        );
        assert_ne!(a, prebuilt);
        assert!(a.contains(":spec-"));
    }

    #[test]
    fn a_spec_with_short_rules_turns_shorting_on_unless_told_otherwise() {
        let (_, config) = choose_with(short_spec(), GqlBacktestConfig::default())
            .ok()
            .unwrap();
        assert_eq!(config.allow_short, Some(true));
        let off = GqlBacktestConfig {
            allow_short: Some(false),
            ..Default::default()
        };
        let (_, config) = choose_with(short_spec(), off).ok().unwrap();
        assert_eq!(config.allow_short, Some(false));
    }

    #[test]
    fn an_unset_and_an_explicit_allow_short_share_a_key_for_a_short_spec() {
        let explicit = GqlBacktestConfig {
            allow_short: Some(true),
            ..Default::default()
        };
        assert_eq!(
            key_of(short_spec(), GqlBacktestConfig::default()),
            key_of(short_spec(), explicit)
        );
    }

    #[tokio::test]
    async fn a_spec_simulates_over_candles_under_its_name() {
        let spec_value = serde_json::json!({
            "name": "Fast cross",
            "entry": {"crossesAbove": [{"sma": 5}, {"sma": 10}]},
            "exit": {"crossesBelow": [{"sma": 5}, {"sma": 10}]},
        });
        let (chosen, _) = choose_with(spec_value, GqlBacktestConfig::default())
            .ok()
            .unwrap();
        let permit = Arc::new(Semaphore::new(1)).acquire_owned().await.unwrap();
        let result = simulate_bars(
            permit,
            "TEST",
            candles(200),
            Vec::new(),
            chosen.build().ok().unwrap(),
            BacktestConfig::default(),
        )
        .await
        .unwrap();
        assert_eq!(result.strategy_name, "Fast cross");
        assert!(!result.trades.is_empty());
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
