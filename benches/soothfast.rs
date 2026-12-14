//! Measured regression gate (`cargo soothfast`).
//!
//! `cargo soothfast measure` counts per-iteration CPU instructions under
//! callgrind (`[gate] cpu = "portable"`, so counts are deterministic), plus
//! allocations and walltime. `cargo soothfast gate` fails CI when any
//! benchmark regresses against the PR's merge-base, measured live in a
//! temporary worktree, with no committed baseline.
//!
//! The gate spans every compute/parse/dispatch facet of the library:
//! indicators, the backtesting engine, risk analytics, streaming
//! (de)serialize, provider capability dispatch, model (de)serialization, and
//! `Ticker`/`Tickers` cache behavior (via a canned, network-free
//! `ProviderAdapter` — see `CannedProvider` below). The `benches/ticker.rs` /
//! `benches/tickers.rs` criterion benches stay separate: they compare raw
//! `std` container micro-ops (`Arc<str>` clone, `RwLock` read) that model the
//! cache's *internal allocation strategy*, not the library's own logic.
//!
//! ## Running
//!
//! ```text
//! cargo soothfast measure --features bench-gate --save-baseline base
//! cargo soothfast gate    --features bench-gate --against-ref origin/master
//! cargo bench --bench soothfast --features bench-gate    # raw runner output
//! ```
//!
//! Assertions on the annotations (`alloc = N`, `complexity = "..."`) are
//! checked on every run; a run with failing assertions is never saved as a
//! baseline.
//!
//! Allocation budgets are the measured count plus 10%, rounded up to two
//! significant figures; counts that follow from the code shape stay exact.

use finance_query::__bench;
use finance_query::Capability;
use finance_query::backtesting::condition::{
    Condition, always_false, always_true, has_position, held_for_bars, in_loss, in_profit, is_long,
    is_short, no_position, stop_loss, take_profit, trailing_stop, trailing_take_profit,
};
use finance_query::backtesting::portfolio::{PortfolioConfig, PortfolioEngine, SymbolData};
use finance_query::backtesting::refs::{
    IndicatorRefExt, accumulation_distribution as ref_accumulation_distribution, adx as ref_adx,
    alma as ref_alma, aroon as ref_aroon, atr as ref_atr,
    awesome_oscillator as ref_awesome_oscillator, balance_of_power as ref_balance_of_power,
    bollinger_bands as ref_bollinger, candle_body, candle_range, cci as ref_cci,
    chaikin_oscillator as ref_chaikin_oscillator, choppiness_index as ref_choppiness_index, close,
    cmf as ref_cmf, cmo as ref_cmo, coppock_curve as ref_coppock_curve, custom, dema as ref_dema,
    donchian_channels as ref_donchian, elder_bear_power as ref_elder_bear_power,
    elder_bull_power as ref_elder_bull_power, ema as ref_ema, gap_rate, high, hma as ref_hma, htf,
    htf_region, ichimoku as ref_ichimoku, ichimoku_custom as ref_ichimoku_custom, is_bearish,
    is_bullish, keltner_channels as ref_keltner, low, macd as ref_macd,
    mcginley_dynamic as ref_mcginley, median_price, mfi as ref_mfi, momentum as ref_momentum,
    obv as ref_obv, open, parabolic_sar as ref_parabolic_sar, price, price_change_rate,
    relative_volume, roc as ref_roc, rsi as ref_rsi, sma as ref_sma, stochastic as ref_stochastic,
    stochastic_rsi as ref_stochastic_rsi, supertrend as ref_supertrend, tema as ref_tema,
    true_range as ref_true_range, typical_price, volume, vwap as ref_vwap, vwma as ref_vwma,
    williams_r as ref_williams_r, wma as ref_wma,
};
use finance_query::backtesting::resample::{base_to_htf_index, resample};
use finance_query::backtesting::{
    BacktestConfig, BacktestEngine, BayesianSearch, EnsembleMode, EnsembleStrategy, GridSearch,
    MonteCarloConfig, OptimizeMetric, ParamRange, PositionSizing, RsiReversal, SmaCrossover,
    StrategyBuilder, StrategySpec, WalkForwardConfig,
};
use finance_query::coingecko::CoinQuote;
use finance_query::fred::{MacroSeries, TreasuryYield};
use finance_query::indicators::{
    MacdResult, accumulation_distribution, adx, alma, aroon, atr, awesome_oscillator,
    balance_of_power, bollinger_bands, cci, chaikin_oscillator, choppiness_index, cmf, cmo,
    coppock_curve, dema, donchian_channels, elder_ray, ema, fibonacci_pivot_points,
    fibonacci_retracement, heikin_ashi, hma, ichimoku, keltner_channels, last_value, macd,
    mcginley_dynamic, mfi, momentum, obv, parabolic_sar, patterns, pivot_points, roc, rsi, sma,
    stochastic, stochastic_rsi, supertrend, tema, true_range, vwap, vwma, williams_r, wma, zigzag,
};
use finance_query::quote::{InstitutionOwnership, RecommendationTrend};
use finance_query::risk::{
    beta, calmar_ratio, historical_cvar, historical_var, information_ratio, kelly_criterion,
    max_drawdown, omega_ratio, parametric_cvar, parametric_var, sharpe_ratio, sortino_ratio,
    tracking_error, ulcer_index, win_loss_stats,
};
use finance_query::streaming::{
    AlertCondition, AlertEvaluator, AlertRule, MarketHoursType, PriceUpdate,
};
use finance_query::translation::{
    Lang, TranslationBackend, set_backend, translate, translate_texts, translate_with,
};
use finance_query::{
    BatchQuotesResponse, BatchSparksResponse, Candle, Chart, CompanyFacts, CryptoCoin, CryptoQuote,
    Currency, Dividend, EarningsTranscript, EdgarSubmissions, Exchange, FearAndGreed, Fetch,
    FinanceError, FinancialStatement, ForexPair, ForexQuote, IndustryData, Interval, LookupResults,
    MarketHours, MarketSummaryQuote, News, Operation, OptionType, Options, Provider,
    ProviderAdapter, ProviderSet, Providers, Quote, QuoteSummaryResponse, Recommendation, Region,
    RetryPolicy, Routes, ScreenerResults, SearchResults, SectorData, Ticker, Tickers, TimeRange,
    TrendingQuote, analyze_sentiment, init,
};
use soothfast::{bench, fixture, keep};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

soothfast::bench_main!();

// ── Deterministic synthetic inputs (no network, no randomness) ───────────────

/// A reproducible pseudo-random walk of close prices.
#[fixture]
fn synthetic_closes(n: usize) -> Vec<f64> {
    let mut price = 100.0_f64;
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    (0..n)
        .map(|_| {
            // xorshift — deterministic, branch-light
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let step = ((state >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 2.0;
            price = (price + step).max(1.0);
            price
        })
        .collect()
}

/// Close-to-close simple returns derived from a synthetic price series.
#[fixture]
fn synthetic_returns(n: usize) -> Vec<f64> {
    let closes = synthetic_closes(n + 1);
    closes.windows(2).map(|w| (w[1] - w[0]) / w[0]).collect()
}

/// Makes the calling thread rayon's only worker, so parallel engine paths run
/// inline. Idle workers spin for a varying number of instructions, which
/// callgrind counts across every thread.
fn run_rayon_on_this_thread() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .use_current_thread()
            .build_global()
            .unwrap();
    });
}

/// Deterministic synthetic OHLCV candles. `Candle` is `#[non_exhaustive]`
/// outside the crate, so construct via `serde_json` (matches benches/backtesting.rs).
fn synthetic_candles(n: usize) -> Vec<Candle> {
    let closes = synthetic_closes(n);
    closes
        .iter()
        .enumerate()
        .map(|(i, &close)| {
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_700_000_000_i64 + i as i64 * 86_400,
                "open": close,
                "high": close + 1.0,
                "low": close - 1.0,
                "close": close,
                "volume": 1_000_000_i64,
                "adjClose": close,
            }))
            .unwrap()
        })
        .collect()
}

#[fixture]
fn returns_1000() -> Vec<f64> {
    synthetic_returns(1000)
}

/// Feeds `risk_beta` — both series scale with `n`.
fn synthetic_returns_pair(n: usize) -> (Vec<f64>, Vec<f64>) {
    (synthetic_returns(n), synthetic_returns(n))
}

// ── Indicator hot paths ──────────────────────────────────────────────────────
//
// The gate spans the whole indicator suite (all 42), grouped by family so a
// regression in any single indicator pushes its family's instruction count
// past the gate threshold. Families mirror `crates/types/src/indicators/`.
// The per-family setup extracts O/H/L/C/V
// arrays once, outside the measured region.

/// `(opens, highs, lows, closes, volumes)` — extracted from synthetic candles.
type Series = (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>);

#[fixture]
fn series_1000() -> Series {
    series_sized(1000)
}

#[fixture]
fn series_sized(n: usize) -> Series {
    let candles = synthetic_candles(n);
    let opens = candles.iter().map(|c| c.open).collect();
    let highs = candles.iter().map(|c| c.high).collect();
    let lows = candles.iter().map(|c| c.low).collect();
    let closes = candles.iter().map(|c| c.close).collect();
    let volumes = candles.iter().map(|c| c.volume).collect();
    (opens, highs, lows, closes, volumes)
}

/// Single representative indicator with verified claims: SMA is a
/// rolling-sum O(n) pass allocating only the result vector.
#[bench(
    group = "indicators",
    setup_sized = synthetic_closes,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 1,
    p99 = "1ms",
    covers = "finance_query::indicators::sma"
)]
fn ind_sma(closes: &[f64]) {
    keep(sma(keep(closes), 20)).unwrap();
}

#[bench(
    group = "indicators",
    setup_sized = series_sized,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 1,
    covers = "finance_query::indicators::ema"
)]
fn ind_ema(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(ema(keep(closes), 20)).unwrap();
}

#[bench(
    group = "indicators",
    setup_sized = series_sized,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 2,
    covers = "finance_query::indicators::rsi"
)]
fn ind_rsi(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(rsi(keep(closes), 14)).unwrap();
}

#[bench(
    group = "indicators",
    setup_sized = series_sized,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 1,
    covers = "finance_query::indicators::adx"
)]
fn ind_adx(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(adx(keep(highs), keep(lows), keep(closes), 14)).unwrap();
}

#[bench(
    group = "indicators",
    setup_sized = series_sized,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 3,
    covers = "finance_query::indicators::bollinger_bands"
)]
fn ind_bollinger_bands(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(bollinger_bands(keep(closes), 20, 2.0)).unwrap();
}

#[bench(
    group = "indicators",
    setup_sized = series_sized,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 1,
    covers = "finance_query::indicators::obv"
)]
fn ind_obv(s: &Series) {
    let (_, _, _, closes, volumes) = s;
    keep(obv(keep(closes), keep(volumes))).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::ema")]
fn ind_moving_averages(s: &Series) {
    let (_, _, _, closes, volumes) = s;
    keep(sma(keep(closes), 20)).unwrap();
    keep(sma(keep(closes), 200)).unwrap();
    keep(ema(keep(closes), 20)).unwrap();
    keep(ema(keep(closes), 200)).unwrap();
    keep(wma(keep(closes), 20)).unwrap();
    keep(hma(keep(closes), 20)).unwrap();
    keep(dema(keep(closes), 20)).unwrap();
    keep(tema(keep(closes), 20)).unwrap();
    keep(alma(keep(closes), 9, 0.85, 6.0)).unwrap();
    keep(mcginley_dynamic(keep(closes), 20)).unwrap();
    keep(vwma(keep(closes), keep(volumes), 20)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::rsi")]
fn ind_momentum(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(rsi(keep(closes), 14)).unwrap();
    keep(stochastic(keep(highs), keep(lows), keep(closes), 14, 1, 3)).unwrap();
    keep(stochastic_rsi(keep(closes), 14, 14, 3, 3)).unwrap();
    keep(cci(keep(highs), keep(lows), keep(closes), 20)).unwrap();
    keep(macd(keep(closes), 12, 26, 9)).unwrap();
    keep(williams_r(keep(highs), keep(lows), keep(closes), 14)).unwrap();
    keep(roc(keep(closes), 12)).unwrap();
    keep(momentum(keep(closes), 10)).unwrap();
    keep(cmo(keep(closes), 14)).unwrap();
    keep(awesome_oscillator(keep(highs), keep(lows), 5, 34)).unwrap();
    keep(coppock_curve(keep(closes), 14, 11, 10)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::adx")]
fn ind_trend(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(adx(keep(highs), keep(lows), keep(closes), 14)).unwrap();
    keep(aroon(keep(highs), keep(lows), 25)).unwrap();
    keep(supertrend(keep(highs), keep(lows), keep(closes), 10, 3.0)).unwrap();
    keep(ichimoku(
        keep(highs),
        keep(lows),
        keep(closes),
        9,
        26,
        52,
        26,
        26,
    ))
    .unwrap();
    keep(parabolic_sar(
        keep(highs),
        keep(lows),
        keep(closes),
        0.02,
        0.2,
    ))
    .unwrap();
    keep(elder_ray(keep(highs), keep(lows), keep(closes), 13)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::bollinger_bands"
)]
fn ind_volatility(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(bollinger_bands(keep(closes), 20, 2.0)).unwrap();
    keep(keltner_channels(
        keep(highs),
        keep(lows),
        keep(closes),
        20,
        10,
        2.0,
    ))
    .unwrap();
    keep(donchian_channels(keep(highs), keep(lows), 20)).unwrap();
    keep(atr(keep(highs), keep(lows), keep(closes), 14)).unwrap();
    keep(true_range(keep(highs), keep(lows), keep(closes))).unwrap();
    keep(choppiness_index(keep(highs), keep(lows), keep(closes), 14)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::obv")]
fn ind_volume(s: &Series) {
    let (opens, highs, lows, closes, volumes) = s;
    keep(obv(keep(closes), keep(volumes))).unwrap();
    keep(mfi(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
        14,
    ))
    .unwrap();
    keep(cmf(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
        20,
    ))
    .unwrap();
    keep(chaikin_oscillator(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
    ))
    .unwrap();
    keep(accumulation_distribution(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
    ))
    .unwrap();
    keep(vwap(keep(highs), keep(lows), keep(closes), keep(volumes))).unwrap();
    keep(balance_of_power(
        keep(opens),
        keep(highs),
        keep(lows),
        keep(closes),
        None,
    ))
    .unwrap();
}

#[bench(
    group = "indicators",
    setup_sized = synthetic_candles,
    complexity = "n",
    covers = "finance_query::indicators::patterns"
)]
fn ind_patterns(candles: &[Candle]) {
    keep(patterns(keep(candles)));
}

// ── Individual indicator claims ──────────────────────────────────────────────
//
// Every function above already runs inside its family's group bench, so
// regressions in any of them already fail the gate — these give each one its
// own measured item, so a specific indicator can carry its own claim/bind
// chip in docs/library/indicators.md instead of only being an anonymous
// contributor to its family's aggregate cost.

// Moving averages
#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::wma")]
fn ind_wma(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(wma(keep(closes), 20)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::hma")]
fn ind_hma(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(hma(keep(closes), 20)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    alloc = 3,
    covers = "finance_query::indicators::dema"
)]
fn ind_dema(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(dema(keep(closes), 20)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    alloc = 4,
    covers = "finance_query::indicators::tema"
)]
fn ind_tema(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(tema(keep(closes), 20)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::alma")]
fn ind_alma(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(alma(keep(closes), 9, 0.85, 6.0)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::mcginley_dynamic"
)]
fn ind_mcginley_dynamic(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(mcginley_dynamic(keep(closes), 20)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::vwma")]
fn ind_vwma(s: &Series) {
    let (_, _, _, closes, volumes) = s;
    keep(vwma(keep(closes), keep(volumes), 20)).unwrap();
}

// Momentum
#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::stochastic"
)]
fn ind_stochastic(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(stochastic(keep(highs), keep(lows), keep(closes), 14, 1, 3)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::stochastic_rsi"
)]
fn ind_stochastic_rsi(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(stochastic_rsi(keep(closes), 14, 14, 3, 3)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::cci")]
fn ind_cci(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(cci(keep(highs), keep(lows), keep(closes), 20)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::macd")]
fn ind_macd(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(macd(keep(closes), 12, 26, 9)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::williams_r"
)]
fn ind_williams_r(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(williams_r(keep(highs), keep(lows), keep(closes), 14)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::roc")]
fn ind_roc(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(roc(keep(closes), 12)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::momentum"
)]
fn ind_momentum_single(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(momentum(keep(closes), 10)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    alloc = 2,
    covers = "finance_query::indicators::cmo"
)]
fn ind_cmo(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(cmo(keep(closes), 14)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::awesome_oscillator"
)]
fn ind_awesome_oscillator(s: &Series) {
    let (_, highs, lows, _, _) = s;
    keep(awesome_oscillator(keep(highs), keep(lows), 5, 34)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::coppock_curve"
)]
fn ind_coppock_curve(s: &Series) {
    let (_, _, _, closes, _) = s;
    keep(coppock_curve(keep(closes), 14, 11, 10)).unwrap();
}

// Trend
#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::aroon")]
fn ind_aroon(s: &Series) {
    let (_, highs, lows, _, _) = s;
    keep(aroon(keep(highs), keep(lows), 25)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::supertrend"
)]
fn ind_supertrend(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(supertrend(keep(highs), keep(lows), keep(closes), 10, 3.0)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::ichimoku"
)]
fn ind_ichimoku(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(ichimoku(
        keep(highs),
        keep(lows),
        keep(closes),
        9,
        26,
        52,
        26,
        26,
    ))
    .unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::parabolic_sar"
)]
fn ind_parabolic_sar(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(parabolic_sar(
        keep(highs),
        keep(lows),
        keep(closes),
        0.02,
        0.2,
    ))
    .unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::elder_ray"
)]
fn ind_bull_bear_power(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(elder_ray(keep(highs), keep(lows), keep(closes), 13)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::elder_ray"
)]
fn ind_elder_ray(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(elder_ray(keep(highs), keep(lows), keep(closes), 13)).unwrap();
}

// Volatility
#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::keltner_channels"
)]
fn ind_keltner_channels(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(keltner_channels(
        keep(highs),
        keep(lows),
        keep(closes),
        20,
        10,
        2.0,
    ))
    .unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::donchian_channels"
)]
fn ind_donchian_channels(s: &Series) {
    let (_, highs, lows, _, _) = s;
    keep(donchian_channels(keep(highs), keep(lows), 20)).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::atr")]
fn ind_atr(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(atr(keep(highs), keep(lows), keep(closes), 14)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::true_range"
)]
fn ind_true_range(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(true_range(keep(highs), keep(lows), keep(closes))).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::choppiness_index"
)]
fn ind_choppiness_index(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(choppiness_index(keep(highs), keep(lows), keep(closes), 14)).unwrap();
}

// Volume
#[bench(
    group = "indicators",
    setup = series_1000,
    alloc = 2,
    covers = "finance_query::indicators::mfi"
)]
fn ind_mfi(s: &Series) {
    let (_, highs, lows, closes, volumes) = s;
    keep(mfi(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
        14,
    ))
    .unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::cmf")]
fn ind_cmf(s: &Series) {
    let (_, highs, lows, closes, volumes) = s;
    keep(cmf(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
        20,
    ))
    .unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    alloc = 4,
    covers = "finance_query::indicators::chaikin_oscillator"
)]
fn ind_chaikin_oscillator(s: &Series) {
    let (_, highs, lows, closes, volumes) = s;
    keep(chaikin_oscillator(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
    ))
    .unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::accumulation_distribution"
)]
fn ind_accumulation_distribution(s: &Series) {
    let (_, highs, lows, closes, volumes) = s;
    keep(accumulation_distribution(
        keep(highs),
        keep(lows),
        keep(closes),
        keep(volumes),
    ))
    .unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::vwap")]
fn ind_vwap(s: &Series) {
    let (_, highs, lows, closes, volumes) = s;
    keep(vwap(keep(highs), keep(lows), keep(closes), keep(volumes))).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::balance_of_power"
)]
fn ind_balance_of_power(s: &Series) {
    let (opens, highs, lows, closes, _) = s;
    keep(balance_of_power(
        keep(opens),
        keep(highs),
        keep(lows),
        keep(closes),
        None,
    ))
    .unwrap();
}

// Pivot points, Heikin-Ashi, ZigZag, Fibonacci retracement
#[fixture]
fn candles_1000() -> Vec<Candle> {
    synthetic_candles(1000)
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::pivot_points"
)]
fn ind_pivot_points(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(pivot_points(keep(highs), keep(lows), keep(closes))).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::fibonacci_pivot_points"
)]
fn ind_fibonacci_pivot_points(s: &Series) {
    let (_, highs, lows, closes, _) = s;
    keep(fibonacci_pivot_points(
        keep(highs),
        keep(lows),
        keep(closes),
    ))
    .unwrap();
}

#[bench(
    group = "indicators",
    setup = candles_1000,
    covers = "finance_query::indicators::heikin_ashi"
)]
fn ind_heikin_ashi(candles: &[Candle]) {
    keep(heikin_ashi(keep(candles))).unwrap();
}

#[bench(group = "indicators", setup = series_1000, covers = "finance_query::indicators::zigzag")]
fn ind_zigzag(s: &Series) {
    let (_, highs, lows, _, _) = s;
    keep(zigzag(keep(highs), keep(lows), 0.05)).unwrap();
}

#[bench(
    group = "indicators",
    setup = series_1000,
    covers = "finance_query::indicators::fibonacci_retracement"
)]
fn ind_fibonacci_retracement(s: &Series) {
    let (_, highs, lows, _, _) = s;
    keep(fibonacci_retracement(keep(highs), keep(lows), 50)).unwrap();
}

// ── Backtesting engine ───────────────────────────────────────────────────────

#[fixture]
fn backtest_inputs() -> (BacktestConfig, Vec<Candle>) {
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.001)
        .build()
        .unwrap();
    (config, synthetic_candles(1000))
}

/// `backtest_inputs` for the items that reach the engine's rayon paths.
#[fixture]
fn inline_rayon_backtest_inputs() -> (BacktestConfig, Vec<Candle>) {
    run_rayon_on_this_thread();
    backtest_inputs()
}

/// Sized variant of `backtest_inputs` — candle count scales with `n`, config fixed.
fn backtest_inputs_sized(n: usize) -> (BacktestConfig, Vec<Candle>) {
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.001)
        .build()
        .unwrap();
    (config, synthetic_candles(n))
}

#[bench(
    group = "backtesting",
    setup_sized = backtest_inputs_sized,
    complexity = "n",
    covers = "finance_query::backtesting::BacktestEngine::run"
)]
fn bt_sma_crossover(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    // Engine construction consumes the config; the clone is trivial next to a
    // 1000-candle strategy run.
    let engine = BacktestEngine::new(config.clone());
    let strategy = SmaCrossover::new(10, 20);
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

/// Multi-indicator strategy via the `refs` DSL — 5 distinct indicators
/// triggers the engine's parallel indicator-computation path (threshold 4).
#[bench(
    group = "backtesting",
    setup = inline_rayon_backtest_inputs,
    covers = "finance_query::backtesting::StrategyBuilder::build"
)]
fn bt_strategy_builder(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let m = ref_macd(12, 26, 9);
    let strategy = StrategyBuilder::new("multi_indicator")
        .entry(
            ref_rsi(14)
                .below(50.0)
                .and(ref_sma(50).above(ref_sma(200)))
                .and(ref_ema(20).above(ref_sma(50)))
                .and(ref_atr(14).above(1.0))
                .and(m.line().above(0.0)),
        )
        .exit(ref_rsi(14).above(70.0))
        .build();
    let engine = BacktestEngine::new(config.clone());
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

const MULTI_INDICATOR_SPEC: &str = r#"{
    "name": "multi_indicator",
    "entry": {"and": [
        {"below": [{"rsi": 14}, 50]},
        {"above": [{"sma": 50}, {"sma": 200}]},
        {"above": [{"ema": 20}, {"sma": 50}]},
        {"above": [{"atr": 14}, 1]},
        {"above": [{"macd": {"fast": 12, "slow": 26, "signal": 9, "output": "line"}}, 0]}
    ]},
    "exit": {"above": [{"rsi": 14}, 70]}
}"#;

#[fixture]
fn spec_backtest_inputs() -> (BacktestConfig, Vec<Candle>, StrategySpec) {
    run_rayon_on_this_thread();
    let (config, candles) = backtest_inputs();
    let spec = StrategySpec::from_json(MULTI_INDICATOR_SPEC).unwrap();
    (config, candles, spec)
}

/// `bt_strategy_builder`'s strategy from a JSON spec parsed in setup.
#[bench(
    group = "backtesting",
    setup = spec_backtest_inputs,
    alloc = 290,
    covers = "finance_query::backtesting::StrategySpec::build"
)]
fn bt_strategy_spec(input: &(BacktestConfig, Vec<Candle>, StrategySpec)) {
    let (config, candles, spec) = input;
    let engine = BacktestEngine::new(config.clone());
    keep(engine.run(keep("BENCH"), keep(candles), spec.build().unwrap())).unwrap();
}

#[fixture]
fn spec_json() -> &'static str {
    MULTI_INDICATOR_SPEC
}

#[bench(
    group = "backtesting",
    setup = spec_json,
    alloc = 260,
    covers = "finance_query::backtesting::StrategySpec::from_json"
)]
fn bt_strategy_spec_build(json: &&str) {
    keep(StrategySpec::from_json(keep(json)).unwrap().build()).unwrap();
}

#[bench(
    group = "backtesting",
    setup = inline_rayon_backtest_inputs,
    covers = "finance_query::backtesting::GridSearch::run"
)]
fn bt_grid_search(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    // 5x5 = 25 evaluations — the criterion bench's larger sweep.
    let search = GridSearch::new()
        .param("fast", ParamRange::int_range(5, 25, 5))
        .param("slow", ParamRange::int_range(20, 60, 10))
        .optimize_for(OptimizeMetric::SharpeRatio);
    keep(
        search
            .run(keep("BENCH"), keep(candles), config, |params| {
                SmaCrossover::new(
                    params["fast"].as_int() as usize,
                    params["slow"].as_int() as usize,
                )
            })
            .unwrap(),
    );
}

#[bench(
    group = "backtesting",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::BayesianSearch::run"
)]
fn bt_bayesian_search(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    // 2-param search, 20 evaluations (10 LHS + 10 sequential), seeded for
    // determinism.
    let search = BayesianSearch::new()
        .param("fast", ParamRange::int_bounds(5, 25))
        .param("slow", ParamRange::int_bounds(20, 60))
        .optimize_for(OptimizeMetric::SharpeRatio)
        .max_evaluations(20)
        .seed(42);
    keep(
        search
            .run(keep("BENCH"), keep(candles), config, |params| {
                SmaCrossover::new(
                    params["fast"].as_int() as usize,
                    params["slow"].as_int() as usize,
                )
            })
            .unwrap(),
    );
}

#[fixture]
fn leveraged_backtest_inputs() -> (BacktestConfig, Vec<Candle>) {
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.001)
        .max_leverage(2.0)
        .maintenance_margin_rate(0.25)
        .margin_interest_rate(0.05)
        .build()
        .unwrap();
    (config, synthetic_candles(1000))
}

#[bench(
    group = "backtesting",
    setup = leveraged_backtest_inputs,
    covers = "finance_query::backtesting::BacktestEngine::run"
)]
fn bt_leveraged_margin(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let engine = BacktestEngine::new(config.clone());
    let strategy = SmaCrossover::new(10, 20);
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

#[fixture]
fn atr_sizing_backtest_inputs() -> (BacktestConfig, Vec<Candle>) {
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.001)
        .position_sizing(PositionSizing::atr(0.02, 14, 2.0))
        .build()
        .unwrap();
    (config, synthetic_candles(1000))
}

#[bench(
    group = "backtesting",
    setup = atr_sizing_backtest_inputs,
    covers = "finance_query::backtesting::BacktestConfig::calculate_position_size_with_context"
)]
fn bt_atr_sizing(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let engine = BacktestEngine::new(config.clone());
    let strategy = SmaCrossover::new(10, 20);
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

#[fixture]
fn kelly_sizing_backtest_inputs() -> (BacktestConfig, Vec<Candle>) {
    let config = BacktestConfig::builder()
        .initial_capital(10_000.0)
        .commission_rate(0.001)
        .position_sizing(PositionSizing::fractional_kelly(0.5, 20))
        .build()
        .unwrap();
    (config, synthetic_candles(1000))
}

#[bench(
    group = "backtesting",
    setup = kelly_sizing_backtest_inputs,
    covers = "finance_query::backtesting::BacktestEngine::run"
)]
fn bt_fractional_kelly_sizing(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let engine = BacktestEngine::new(config.clone());
    let strategy = SmaCrossover::new(10, 20);
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

#[bench(
    group = "backtesting",
    setup = inline_rayon_backtest_inputs,
    covers = "finance_query::backtesting::GridSearch::run_pareto"
)]
fn bt_grid_pareto(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let search = GridSearch::new()
        .param("fast", ParamRange::int_range(5, 25, 5))
        .param("slow", ParamRange::int_range(20, 60, 10));
    keep(
        search
            .run_pareto(
                keep("BENCH"),
                keep(candles),
                config,
                &[OptimizeMetric::SharpeRatio, OptimizeMetric::MinDrawdown],
                |params| {
                    SmaCrossover::new(
                        params["fast"].as_int() as usize,
                        params["slow"].as_int() as usize,
                    )
                },
            )
            .unwrap(),
    );
}

#[fixture]
fn backtest_result() -> finance_query::backtesting::BacktestResult {
    let (config, candles) = backtest_inputs();
    let engine = BacktestEngine::new(config);
    engine
        .run("BENCH", &candles, SmaCrossover::new(10, 20))
        .unwrap()
}

#[bench(
    group = "backtesting",
    setup = backtest_result,
    covers = "finance_query::backtesting::MonteCarloConfig::run"
)]
fn bt_monte_carlo(result: &finance_query::backtesting::BacktestResult) {
    let mc_config = MonteCarloConfig::new().num_simulations(500).seed(42);
    keep(mc_config.run(keep(result)));
}

#[bench(
    group = "dataframe",
    setup = backtest_result,
    alloc = 190,
    covers = "finance_query::backtesting::BacktestResult::trades_dataframe"
)]
fn df_backtest_trades_signals(result: &finance_query::backtesting::BacktestResult) {
    keep(keep(result).trades_dataframe().unwrap());
    keep(keep(result).signals_dataframe().unwrap());
}

#[fixture]
fn optimization_report() -> finance_query::backtesting::OptimizationReport {
    let (config, candles) = backtest_inputs();
    GridSearch::new()
        .param("fast", ParamRange::int_range(5, 25, 5))
        .param("slow", ParamRange::int_range(20, 60, 10))
        .optimize_for(OptimizeMetric::SharpeRatio)
        .run("BENCH", &candles, &config, |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        })
        .unwrap()
}

#[bench(
    group = "dataframe",
    setup = optimization_report,
    alloc = 430,
    covers = "finance_query::backtesting::OptimizationReport::to_dataframe"
)]
fn df_optimization_report(report: &finance_query::backtesting::OptimizationReport) {
    keep(keep(report).to_dataframe().unwrap());
    keep(keep(report).convergence_dataframe().unwrap());
}

fn portfolio_inputs_sized(n: usize) -> (PortfolioConfig, Vec<SymbolData>) {
    let (config, _) = backtest_inputs_sized(n);
    let data = ["AAA", "BBB", "CCC"]
        .into_iter()
        .map(|symbol| SymbolData::new(symbol, synthetic_candles(n)))
        .collect();
    (PortfolioConfig::new(config), data)
}

#[bench(
    group = "backtesting",
    setup_sized = portfolio_inputs_sized,
    alloc = 86000,
    complexity = "n",
    covers = "finance_query::backtesting::portfolio::PortfolioEngine::run"
)]
fn bt_portfolio_3_symbols(input: &(PortfolioConfig, Vec<SymbolData>)) {
    let (config, data) = input;
    let engine = PortfolioEngine::new(config.clone());
    keep(engine.run(keep(data), |_| SmaCrossover::new(10, 20))).unwrap();
}

#[bench(
    group = "backtesting",
    setup = inline_rayon_backtest_inputs,
    alloc = 3000,
    covers = "finance_query::backtesting::WalkForwardConfig::run"
)]
fn bt_walk_forward(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let grid = GridSearch::new()
        .param("fast", ParamRange::int_range(5, 10, 5))
        .param("slow", ParamRange::int_range(20, 30, 10))
        .optimize_for(OptimizeMetric::SharpeRatio);
    let walk_forward = WalkForwardConfig::new(grid, config.clone())
        .in_sample_bars(300)
        .out_of_sample_bars(100);
    keep(
        walk_forward
            .run(keep("BENCH"), keep(candles), |params| {
                SmaCrossover::new(
                    params["fast"].as_int() as usize,
                    params["slow"].as_int() as usize,
                )
            })
            .unwrap(),
    );
}

#[bench(
    group = "backtesting",
    setup = backtest_inputs,
    alloc = 310,
    covers = "finance_query::backtesting::EnsembleStrategy::add"
)]
fn bt_ensemble(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let strategy = EnsembleStrategy::new("ensemble")
        .add(SmaCrossover::new(10, 20), 2.0)
        .unwrap()
        .add(RsiReversal::new(14), 1.0)
        .unwrap()
        .mode(EnsembleMode::WeightedMajority);
    let engine = BacktestEngine::new(config.clone());
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

#[fixture]
fn dividend_inputs() -> (BacktestConfig, Vec<Candle>, Vec<Dividend>) {
    let (config, candles) = backtest_inputs();
    let dividends = (1..=16)
        .map(|i| {
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_700_000_000_i64 + i * 60 * 86_400,
                "amount": 0.5,
            }))
            .unwrap()
        })
        .collect();
    (config, candles, dividends)
}

#[bench(
    group = "backtesting",
    setup = dividend_inputs,
    alloc = 180,
    covers = "finance_query::backtesting::BacktestEngine::run_with_dividends"
)]
fn bt_run_with_dividends(input: &(BacktestConfig, Vec<Candle>, Vec<Dividend>)) {
    let (config, candles, dividends) = input;
    let engine = BacktestEngine::new(config.clone());
    keep(
        engine
            .run_with_dividends(
                keep("BENCH"),
                keep(candles),
                SmaCrossover::new(10, 20),
                keep(dividends),
            )
            .unwrap(),
    );
}

#[bench(
    group = "backtesting",
    setup = inline_rayon_backtest_inputs,
    alloc = 130,
    covers = "finance_query::backtesting::StrategyBuilder::regime_filter"
)]
fn bt_regime_filter(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let strategy = StrategyBuilder::new("regime")
        .regime_filter(ref_sma(50).above(ref_sma(200)))
        .entry(ref_ema(10).crosses_above(ref_ema(30)))
        .exit(ref_ema(10).crosses_below(ref_ema(30)))
        .build();
    let engine = BacktestEngine::new(config.clone());
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

#[bench(
    group = "backtesting",
    setup_sized = backtest_inputs_sized,
    alloc = 5700,
    complexity = "n",
    covers = "finance_query::backtesting::refs::custom"
)]
fn bt_custom_indicator(input: &(BacktestConfig, Vec<Candle>)) {
    let (config, candles) = input;
    let smooth = custom("bench_smooth", |candles| {
        let mut prev = None;
        candles
            .iter()
            .map(|c| {
                let next = prev.map_or(c.close, |p: f64| p + 0.1 * (c.close - p));
                prev = Some(next);
                Some(next)
            })
            .collect()
    });
    let strategy = StrategyBuilder::new("custom")
        .regime_filter(close().below(smooth.clone().highest(20)))
        .entry(close().above(smooth.clone()))
        .exit(close().below(smooth))
        .build();
    let engine = BacktestEngine::new(config.clone());
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

// ── Strategy DSL: refs and conditions ────────────────────────────────────────
//
// `refs::*` and `condition::*` builders can't be exercised directly from an
// external bench crate — `StrategyContext` (what `IndicatorRef::value` and
// `Condition::evaluate` both take) is `#[non_exhaustive]` with no public
// constructor, so the only way to reach them from outside the crate is
// through the same public pipeline real strategies use:
// `StrategyBuilder` + `BacktestEngine::run`. Each bench below runs a minimal
// one-condition strategy so that specific builder gets its own claim.

fn run_ref_strategy<E: Condition, X: Condition>(
    input: &(BacktestConfig, Vec<Candle>),
    entry: E,
    exit: X,
) {
    let (config, candles) = input;
    let strategy = StrategyBuilder::new("bench")
        .entry(entry)
        .exit(exit)
        .build();
    let engine = BacktestEngine::new(config.clone());
    keep(engine.run(keep("BENCH"), keep(candles), strategy)).unwrap();
}

macro_rules! ref_bench {
    ($fn_name:ident, $covers:literal, $entry:expr) => {
        #[bench(group = "backtesting_refs", setup = backtest_inputs, covers = $covers)]
        fn $fn_name(input: &(BacktestConfig, Vec<Candle>)) {
            run_ref_strategy(input, $entry, always_true());
        }
    };
}

ref_bench!(
    ref_bench_accumulation_distribution,
    "finance_query::backtesting::refs::accumulation_distribution",
    ref_accumulation_distribution().above(0.0)
);
ref_bench!(
    ref_bench_adx,
    "finance_query::backtesting::refs::adx",
    ref_adx(14).above(0.0)
);
ref_bench!(
    ref_bench_alma,
    "finance_query::backtesting::refs::alma",
    ref_alma(9, 0.85, 6.0).above(0.0)
);
#[bench(
    group = "backtesting_refs",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::refs::aroon"
)]
fn ref_bench_aroon(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(input, ref_aroon(25).up().above(0.0), always_true());
}
ref_bench!(
    ref_bench_atr,
    "finance_query::backtesting::refs::atr",
    ref_atr(14).above(0.0)
);
ref_bench!(
    ref_bench_awesome_oscillator,
    "finance_query::backtesting::refs::awesome_oscillator",
    ref_awesome_oscillator(5, 34).above(0.0)
);
ref_bench!(
    ref_bench_balance_of_power,
    "finance_query::backtesting::refs::balance_of_power",
    ref_balance_of_power(None).above(0.0)
);
ref_bench!(
    ref_bench_bear_power,
    "finance_query::backtesting::refs::elder_bear_power",
    ref_elder_bear_power(13).above(0.0)
);
ref_bench!(
    ref_bench_bollinger,
    "finance_query::backtesting::refs::bollinger_bands",
    ref_bollinger(20, 2.0).middle().above(0.0)
);
ref_bench!(
    ref_bench_bull_power,
    "finance_query::backtesting::refs::elder_bull_power",
    ref_elder_bull_power(13).above(0.0)
);
ref_bench!(
    ref_bench_cci,
    "finance_query::backtesting::refs::cci",
    ref_cci(20).above(0.0)
);
ref_bench!(
    ref_bench_chaikin_oscillator,
    "finance_query::backtesting::refs::chaikin_oscillator",
    ref_chaikin_oscillator().above(0.0)
);
ref_bench!(
    ref_bench_choppiness_index,
    "finance_query::backtesting::refs::choppiness_index",
    ref_choppiness_index(14).above(0.0)
);
ref_bench!(
    ref_bench_cmf,
    "finance_query::backtesting::refs::cmf",
    ref_cmf(20).above(0.0)
);
ref_bench!(
    ref_bench_cmo,
    "finance_query::backtesting::refs::cmo",
    ref_cmo(14).above(0.0)
);
ref_bench!(
    ref_bench_coppock_curve,
    "finance_query::backtesting::refs::coppock_curve",
    ref_coppock_curve(14, 11, 10).above(0.0)
);
ref_bench!(
    ref_bench_dema,
    "finance_query::backtesting::refs::dema",
    ref_dema(20).above(0.0)
);
ref_bench!(
    ref_bench_donchian,
    "finance_query::backtesting::refs::donchian_channels",
    ref_donchian(20).middle().above(0.0)
);
ref_bench!(
    ref_bench_elder_bear_power,
    "finance_query::backtesting::refs::elder_bear_power",
    ref_elder_bear_power(13).above(0.0)
);
ref_bench!(
    ref_bench_elder_bull_power,
    "finance_query::backtesting::refs::elder_bull_power",
    ref_elder_bull_power(13).above(0.0)
);
ref_bench!(
    ref_bench_ema,
    "finance_query::backtesting::refs::ema",
    ref_ema(20).above(0.0)
);
ref_bench!(
    ref_bench_hma,
    "finance_query::backtesting::refs::hma",
    ref_hma(20).above(0.0)
);
ref_bench!(
    ref_bench_ichimoku,
    "finance_query::backtesting::refs::ichimoku",
    ref_ichimoku().conversion_line().above(0.0)
);
ref_bench!(
    ref_bench_ichimoku_custom,
    "finance_query::backtesting::refs::ichimoku_custom",
    ref_ichimoku_custom(9, 26, 52, 26, 26)
        .conversion_line()
        .above(0.0)
);
#[bench(
    group = "backtesting_refs",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::refs::keltner_channels"
)]
fn ref_bench_keltner(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(
        input,
        ref_keltner(20, 10, 2.0).middle().above(0.0),
        always_true(),
    );
}
#[bench(
    group = "backtesting_refs",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::refs::macd"
)]
fn ref_bench_macd(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(input, ref_macd(12, 26, 9).line().above(0.0), always_true());
}
ref_bench!(
    ref_bench_mcginley,
    "finance_query::backtesting::refs::mcginley_dynamic",
    ref_mcginley(20).above(0.0)
);
ref_bench!(
    ref_bench_mfi,
    "finance_query::backtesting::refs::mfi",
    ref_mfi(14).above(0.0)
);
ref_bench!(
    ref_bench_momentum,
    "finance_query::backtesting::refs::momentum",
    ref_momentum(10).above(0.0)
);
ref_bench!(
    ref_bench_obv,
    "finance_query::backtesting::refs::obv",
    ref_obv().above(0.0)
);
ref_bench!(
    ref_bench_parabolic_sar,
    "finance_query::backtesting::refs::parabolic_sar",
    ref_parabolic_sar(0.02, 0.2).above(0.0)
);
ref_bench!(
    ref_bench_roc,
    "finance_query::backtesting::refs::roc",
    ref_roc(12).above(0.0)
);
ref_bench!(
    ref_bench_rsi,
    "finance_query::backtesting::refs::rsi",
    ref_rsi(14).above(0.0)
);
ref_bench!(
    ref_bench_sma,
    "finance_query::backtesting::refs::sma",
    ref_sma(20).above(0.0)
);
ref_bench!(
    ref_bench_stochastic,
    "finance_query::backtesting::refs::stochastic",
    ref_stochastic(14, 1, 3).k().above(0.0)
);
#[bench(
    group = "backtesting_refs",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::refs::stochastic_rsi"
)]
fn ref_bench_stochastic_rsi(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(
        input,
        ref_stochastic_rsi(14, 14, 3, 3).k().above(0.0),
        always_true(),
    );
}
ref_bench!(
    ref_bench_supertrend,
    "finance_query::backtesting::refs::supertrend",
    ref_supertrend(10, 3.0).value().above(0.0)
);
ref_bench!(
    ref_bench_tema,
    "finance_query::backtesting::refs::tema",
    ref_tema(20).above(0.0)
);
ref_bench!(
    ref_bench_true_range,
    "finance_query::backtesting::refs::true_range",
    ref_true_range().above(0.0)
);
ref_bench!(
    ref_bench_vwap,
    "finance_query::backtesting::refs::vwap",
    ref_vwap().above(0.0)
);
ref_bench!(
    ref_bench_vwma,
    "finance_query::backtesting::refs::vwma",
    ref_vwma(20).above(0.0)
);
#[bench(
    group = "backtesting_refs",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::refs::williams_r"
)]
fn ref_bench_williams_r(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(input, ref_williams_r(14).above(0.0), always_true());
}
ref_bench!(
    ref_bench_wma,
    "finance_query::backtesting::refs::wma",
    ref_wma(20).above(0.0)
);

// Price/candle-field refs — all zero-arg except `relative_volume`.
#[bench(
    group = "backtesting_refs",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::refs::candle_body"
)]
fn ref_bench_candle_body(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(input, candle_body().above(0.0), always_true());
}
ref_bench!(
    ref_bench_candle_range,
    "finance_query::backtesting::refs::candle_range",
    candle_range().above(0.0)
);
ref_bench!(
    ref_bench_close,
    "finance_query::backtesting::refs::close",
    close().above(0.0)
);
ref_bench!(
    ref_bench_gap_pct,
    "finance_query::backtesting::refs::gap_rate",
    gap_rate().above(0.0)
);
ref_bench!(
    ref_bench_high,
    "finance_query::backtesting::refs::high",
    high().above(0.0)
);
ref_bench!(
    ref_bench_is_bearish,
    "finance_query::backtesting::refs::is_bearish",
    is_bearish().above(0.0)
);
#[bench(
    group = "backtesting_refs",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::refs::is_bullish"
)]
fn ref_bench_is_bullish(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(input, is_bullish().above(0.0), always_true());
}
ref_bench!(
    ref_bench_low,
    "finance_query::backtesting::refs::low",
    low().above(0.0)
);
ref_bench!(
    ref_bench_median_price,
    "finance_query::backtesting::refs::median_price",
    median_price().above(0.0)
);
ref_bench!(
    ref_bench_open,
    "finance_query::backtesting::refs::open",
    open().above(0.0)
);
ref_bench!(
    ref_bench_price,
    "finance_query::backtesting::refs::price",
    price().above(0.0)
);
ref_bench!(
    ref_bench_price_change_pct,
    "finance_query::backtesting::refs::price_change_rate",
    price_change_rate().above(0.0)
);
ref_bench!(
    ref_bench_relative_volume,
    "finance_query::backtesting::refs::relative_volume",
    relative_volume(20).above(0.0)
);
ref_bench!(
    ref_bench_typical_price,
    "finance_query::backtesting::refs::typical_price",
    typical_price().above(0.0)
);
ref_bench!(
    ref_bench_volume,
    "finance_query::backtesting::refs::volume",
    volume().above(0.0)
);

// Higher-timeframe wrappers — compose any Condition, so wrap a simple one.
ref_bench!(
    ref_bench_htf,
    "finance_query::backtesting::refs::htf",
    htf(Interval::OneWeek, price().above(0.0))
);
ref_bench!(
    ref_bench_htf_region,
    "finance_query::backtesting::refs::htf_region",
    htf_region(Interval::OneWeek, Region::UnitedStates, price().above(0.0))
);

// Condition builders (position-state predicates + thresholds) — paired with
// a trivial always-on entry so each gets a live position to evaluate against.
macro_rules! condition_bench {
    ($fn_name:ident, $covers:literal, $exit:expr) => {
        #[bench(group = "backtesting_conditions", setup = backtest_inputs, covers = $covers)]
        fn $fn_name(input: &(BacktestConfig, Vec<Candle>)) {
            run_ref_strategy(input, always_true(), $exit);
        }
    };
}

condition_bench!(
    cond_bench_has_position,
    "finance_query::backtesting::condition::has_position",
    has_position()
);
condition_bench!(
    cond_bench_held_for_bars,
    "finance_query::backtesting::condition::held_for_bars",
    held_for_bars(3)
);
condition_bench!(
    cond_bench_in_loss,
    "finance_query::backtesting::condition::in_loss",
    in_loss()
);
condition_bench!(
    cond_bench_in_profit,
    "finance_query::backtesting::condition::in_profit",
    in_profit()
);
condition_bench!(
    cond_bench_is_long,
    "finance_query::backtesting::condition::is_long",
    is_long()
);
condition_bench!(
    cond_bench_is_short,
    "finance_query::backtesting::condition::is_short",
    is_short()
);
condition_bench!(
    cond_bench_no_position,
    "finance_query::backtesting::condition::no_position",
    no_position()
);
condition_bench!(
    cond_bench_stop_loss,
    "finance_query::backtesting::condition::stop_loss",
    stop_loss(0.05)
);
condition_bench!(
    cond_bench_take_profit,
    "finance_query::backtesting::condition::take_profit",
    take_profit(0.10)
);
condition_bench!(
    cond_bench_trailing_stop,
    "finance_query::backtesting::condition::trailing_stop",
    trailing_stop(0.05)
);
condition_bench!(
    cond_bench_trailing_take_profit,
    "finance_query::backtesting::condition::trailing_take_profit",
    trailing_take_profit(0.05)
);

#[bench(
    group = "backtesting_conditions",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::condition::always_false"
)]
fn cond_bench_always_false(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(input, always_false(), always_true());
}

#[bench(
    group = "backtesting_conditions",
    setup = backtest_inputs,
    covers = "finance_query::backtesting::condition::always_true"
)]
fn cond_bench_always_true(input: &(BacktestConfig, Vec<Candle>)) {
    run_ref_strategy(input, always_true(), always_true());
}

// ── Resampling utilities (pure functions on candle data — no context) ────────

#[bench(
    group = "backtesting_resample",
    setup_sized = synthetic_candles,
    complexity = "n",
    covers = "finance_query::backtesting::resample::resample"
)]
fn bt_resample(candles: &[Candle]) {
    keep(resample(keep(candles), Interval::OneWeek, 0));
}

/// Feeds `bt_base_to_htf_index` — base candle count scales with `n`; the
/// HTF series is derived from it, so it scales proportionally too.
fn resampled_pair_sized(n: usize) -> (Vec<Candle>, Vec<Candle>) {
    let base = synthetic_candles(n);
    let htf = resample(&base, Interval::OneWeek, 0);
    (base, htf)
}

#[bench(
    group = "backtesting_resample",
    setup_sized = resampled_pair_sized,
    complexity = "n",
    covers = "finance_query::backtesting::resample::base_to_htf_index"
)]
fn bt_base_to_htf_index(pair: &(Vec<Candle>, Vec<Candle>)) {
    keep(base_to_htf_index(keep(&pair.0), keep(&pair.1)));
}

// ── Indicators utility ───────────────────────────────────────────────────────

#[fixture]
fn optional_series_1000() -> Vec<Option<f64>> {
    (0..1000)
        .map(|i| if i % 7 == 0 { None } else { Some(i as f64) })
        .collect()
}

#[bench(
    group = "indicators",
    setup = optional_series_1000,
    covers = "finance_query::indicators::last_value"
)]
fn ind_last_value(values: &[Option<f64>]) {
    keep(last_value(keep(values)));
}

// ── Risk metric hot paths ────────────────────────────────────────────────────

/// Clone + stable sort of the return series — the claims pin the class and
/// the two allocations (the clone and the merge-sort scratch buffer).
#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    sizes(1000, 10000, 100000),
    complexity = "n log n",
    alloc = 2,
    covers = "finance_query::risk::historical_var"
)]
fn risk_historical_var(returns: &[f64]) {
    keep(historical_var(keep(returns), 0.95));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    complexity = "n",
    alloc = 0,
    covers = "finance_query::risk::parametric_var"
)]
fn risk_parametric_var(returns: &[f64]) {
    keep(parametric_var(keep(returns), 0.95));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    complexity = "n",
    alloc = 0,
    covers = "finance_query::risk::sharpe_ratio"
)]
fn risk_sharpe(returns: &[f64]) {
    keep(sharpe_ratio(keep(returns), 0.0, 252.0));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    complexity = "n",
    alloc = 0,
    covers = "finance_query::risk::sortino_ratio"
)]
fn risk_sortino(returns: &[f64]) {
    keep(sortino_ratio(keep(returns), 0.0, 252.0));
}

#[bench(
    group = "risk",
    setup = returns_1000,
    alloc = 1,
    covers = "finance_query::risk::max_drawdown"
)]
fn risk_max_drawdown(returns: &[f64]) {
    let dd = max_drawdown(keep(returns));
    keep((dd.max_drawdown, dd.recovery_periods));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns_pair,
    complexity = "n",
    alloc = 0,
    covers = "finance_query::risk::beta"
)]
fn risk_beta(series: &(Vec<f64>, Vec<f64>)) {
    keep(beta(keep(&series.0), keep(&series.1)));
}

/// Pure scalar arithmetic (CAGR / max drawdown ratio) — no allocation.
#[soothfast::measured(
    group = "risk",
    alloc = 0,
    covers = "finance_query::risk::calmar_ratio"
)]
fn risk_calmar() {
    keep(calmar_ratio(keep(0.18), keep(5.0), keep(0.30)));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    covers = "finance_query::risk::historical_cvar"
)]
fn risk_historical_cvar(returns: &[f64]) {
    keep(historical_cvar(keep(returns), 0.95));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    covers = "finance_query::risk::parametric_cvar"
)]
fn risk_parametric_cvar(returns: &[f64]) {
    keep(parametric_cvar(keep(returns), 0.95));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    covers = "finance_query::risk::omega_ratio"
)]
fn risk_omega_ratio(returns: &[f64]) {
    keep(omega_ratio(keep(returns)));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    covers = "finance_query::risk::ulcer_index"
)]
fn risk_ulcer_index(returns: &[f64]) {
    keep(ulcer_index(keep(returns)));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns,
    covers = "finance_query::risk::win_loss_stats"
)]
fn risk_win_loss_stats(returns: &[f64]) {
    keep(win_loss_stats(keep(returns)));
}

/// Derives the win/loss inputs from the series, then the Kelly fraction —
/// the same composition the iai gate measured.
#[bench(
    group = "risk",
    setup = returns_1000,
    covers = "finance_query::risk::kelly_criterion"
)]
fn risk_kelly_criterion(returns: &[f64]) {
    let wl = win_loss_stats(keep(returns));
    keep(kelly_criterion(
        wl.win_rate,
        wl.avg_win_percent,
        wl.avg_loss_percent,
    ));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns_pair,
    covers = "finance_query::risk::information_ratio"
)]
fn risk_information_ratio(series: &(Vec<f64>, Vec<f64>)) {
    keep(information_ratio(keep(&series.0), keep(&series.1), 252.0));
}

#[bench(
    group = "risk",
    setup_sized = synthetic_returns_pair,
    covers = "finance_query::risk::tracking_error"
)]
fn risk_tracking_error(series: &(Vec<f64>, Vec<f64>)) {
    keep(tracking_error(keep(&series.0), keep(&series.1), 252.0));
}

// ── Streaming (PriceUpdate serde — the per-tick hot path) ─────────────────────

#[fixture]
fn make_price_update() -> PriceUpdate {
    init!(PriceUpdate {
        symbol: "AAPL".to_string(),
        price: 175.5,
        timestamp_ms: Some(1_774_040_720_000),
        currency: Some("USD".to_string()),
        exchange: Some("NMS".to_string()),
        quote_type: finance_query::QuoteType::Equity,
        market_hours: MarketHoursType::RegularMarket,
        change_percent: 1.23,
        day_volume: 52_345_678.0,
        day_high: 176.2,
        day_low: 174.1,
        change: 2.15,
        short_name: Some("Apple Inc.".to_string()),
        expiration: None,
        open_price: 173.8,
        previous_close: 173.35,
        strike_price: None,
        underlying_symbol: None,
        open_interest: None,
        option_type: OptionType::Call,
        mini_option: false,
        last_size: 100.0,
        bid: 175.48,
        bid_size: 200.0,
        ask: 175.52,
        ask_size: 300.0,
        price_hint: 2,
        vol_24hr: 0.0,
        vol_all_currencies: 0.0,
        from_currency: None,
        last_market: None,
        circulating_supply: 0.0,
        market_cap: 2_700_000_000_000.0,
    })
}

#[fixture]
fn price_update_json() -> String {
    serde_json::to_string(&make_price_update()).unwrap()
}

#[bench(
    group = "streaming",
    setup = make_price_update,
    covers = "finance_query::streaming::PriceUpdate"
)]
fn stream_serialize(update: &PriceUpdate) {
    keep(serde_json::to_string(keep(update)).unwrap());
}

#[bench(
    group = "streaming",
    setup = price_update_json,
    covers = "finance_query::streaming::PriceUpdate"
)]
fn stream_deserialize(json: &str) {
    keep(serde_json::from_str::<PriceUpdate>(keep(json)).unwrap());
}

#[fixture]
fn alert_inputs() -> (Vec<AlertRule>, Vec<PriceUpdate>) {
    let rules = vec![
        AlertRule::new("AAPL", AlertCondition::CrossesAbove(176.0)),
        AlertRule::new("AAPL", AlertCondition::CrossesBelow(174.0)).repeating(),
        AlertRule::new("AAPL", AlertCondition::PriceAbove(180.0)),
        AlertRule::new("AAPL", AlertCondition::PercentChangeAbove(1.0)).repeating(),
        AlertRule::new("MSFT", AlertCondition::VolumeAbove(10_000_000.0)).repeating(),
    ];
    let updates = (0..32)
        .map(|i| {
            let mut update = make_price_update();
            if i % 4 == 3 {
                update.symbol = "MSFT".to_string();
            }
            update.price = 172.0 + (i % 8) as f64;
            update.change_percent = if i % 2 == 0 { 1.5 } else { 0.2 };
            update
        })
        .collect();
    (rules, updates)
}

#[bench(
    group = "streaming",
    setup = alert_inputs,
    alloc = 94,
    covers = "finance_query::streaming::AlertEvaluator::evaluate"
)]
fn alerts_evaluate(input: &(Vec<AlertRule>, Vec<PriceUpdate>)) {
    let (rules, updates) = input;
    let mut evaluator = AlertEvaluator::new(rules.iter().cloned());
    for update in updates {
        keep(evaluator.evaluate(keep(update)));
    }
}

#[fixture]
fn pricing_frame() -> String {
    __bench::pricing_frame()
}

#[bench(
    group = "streaming",
    setup = pricing_frame,
    alloc = 6,
    covers = "finance_query::streaming::PriceUpdate"
)]
fn stream_decode_pricing(frame: &str) {
    keep(__bench::decode_pricing(keep(frame)).unwrap());
}

#[fixture]
fn captured_pricing_frame() -> String {
    include_str!("../tests/fixtures/yahoo/pricing_frame_btc_usd.b64")
        .trim()
        .to_owned()
}

#[bench(
    group = "streaming",
    setup = captured_pricing_frame,
    alloc = 6,
    covers = "finance_query::streaming::PriceUpdate"
)]
fn stream_decode_pricing_captured(frame: &str) {
    keep(__bench::decode_pricing(keep(frame)).unwrap());
}

#[fixture]
fn pricing_text_frame() -> String {
    serde_json::json!({ "type": "pricing", "message": __bench::pricing_frame() }).to_string()
}

#[bench(
    group = "streaming",
    setup = pricing_text_frame,
    alloc = 18,
    covers = "finance_query::streaming::PriceUpdate"
)]
fn stream_handle_text_frame(frame: &str) {
    keep(__bench::handle_text_frame(keep(frame)).unwrap());
}

// ── House PTR PDF parser (internal entrypoint) ───────────────────────────────

static HOUSE_PTR_PDF: &[u8] = include_bytes!("../tests/fixtures/housetrades/ptr_20023717.pdf");

#[bench(
    group = "filings",
    alloc = 6000,
    covers = "finance_query::__bench::house_ptr_lines"
)]
fn parse_house_ptr() {
    keep(__bench::house_ptr_lines(keep(HOUSE_PTR_PDF)).unwrap());
}

// ── Statement metric canonicalization (FMP cash flow, mapped and passthrough keys) ──

const FMP_CASHFLOW_KEYS: [&str; 43] = [
    "netIncome",
    "depreciationAndAmortization",
    "deferredIncomeTax",
    "stockBasedCompensation",
    "changeInWorkingCapital",
    "accountsReceivables",
    "inventory",
    "accountsPayables",
    "otherWorkingCapital",
    "otherNonCashItems",
    "operatingCashFlow",
    "investmentsInPropertyPlantAndEquipment",
    "capitalExpenditure",
    "acquisitionsNet",
    "purchasesOfInvestments",
    "salesMaturitiesOfInvestments",
    "otherInvestingActivities",
    "netCashProvidedByInvestingActivities",
    "netDebtIssuance",
    "longTermNetDebtIssuance",
    "shortTermNetDebtIssuance",
    "netCommonStockIssuance",
    "commonStockIssuance",
    "commonStockRepurchased",
    "netDividendsPaid",
    "commonDividendsPaid",
    "otherFinancingActivities",
    "netCashProvidedByFinancingActivities",
    "effectOfForexChangesOnCash",
    "netChangeInCash",
    "cashAtEndOfPeriod",
    "cashAtBeginningOfPeriod",
    "freeCashFlow",
    "netCashProvidedByOperatingActivities",
    "netStockIssuance",
    "netPreferredStockIssuance",
    "preferredDividendsPaid",
    "incomeTaxesPaid",
    "interestPaid",
    "acquisitionOfIntangibles",
    "otherFundingActivities",
    "restructuringCharges",
    "SegmentRevenue",
];

#[fixture]
fn fmp_cashflow(periods: usize) -> BTreeMap<String, BTreeMap<chrono::NaiveDate, f64>> {
    FMP_CASHFLOW_KEYS
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let by_period = (0..periods)
                .filter_map(|p| {
                    let date = chrono::NaiveDate::from_ymd_opt(2024 - p as i32, 9, 30)?;
                    Some((date, (i * 1000 + p) as f64))
                })
                .collect();
            (key.to_string(), by_period)
        })
        .collect()
}

#[bench(
    group = "providers",
    setup_sized = fmp_cashflow,
    sizes(5, 50, 500),
    complexity = "n",
    alloc = 27000,
    covers = "finance_query::__bench::canonicalize_fmp_cashflow"
)]
fn canonicalize_statement(metrics: &BTreeMap<String, BTreeMap<chrono::NaiveDate, f64>>) {
    keep(__bench::canonicalize_fmp_cashflow(keep(metrics)));
}

// ── Provider capability dispatch (the per-fetch selection) ───────────────────

#[fixture]
fn provider_registry() -> Vec<Capability> {
    use Capability as C;
    vec![
        C::QUOTE | C::CHART | C::FUNDAMENTALS | C::CORPORATE | C::OPTIONS, // yahoo
        C::QUOTE | C::CHART | C::FUNDAMENTALS | C::FOREX | C::CRYPTO | C::COMMODITIES | C::INDICES, // fmp
        C::QUOTE | C::CHART | C::FUNDAMENTALS | C::OPTIONS | C::FOREX | C::CRYPTO | C::ECONOMIC, // alphavantage
        C::QUOTE
            | C::CHART
            | C::FUNDAMENTALS
            | C::CORPORATE
            | C::OPTIONS
            | C::CRYPTO
            | C::FOREX
            | C::FUTURES
            | C::INDICES
            | C::FILINGS
            | C::ECONOMIC, // polygon
        C::CRYPTO,   // coingecko
        C::ECONOMIC, // fred
        C::FILINGS,  // edgar
    ]
}

/// Pure bitflag filtering over a fixed registry — never allocates.
#[bench(
    group = "providers",
    setup = provider_registry,
    alloc = 0,
    covers = "finance_query::Capability::contains"
)]
fn dispatch_select(registry: &[Capability]) {
    let wanted = keep(Capability::QUOTE);
    keep(registry.iter().filter(|c| c.contains(wanted)).count());
}

/// `&'static str` lookup — never allocates.
#[soothfast::measured(
    group = "providers",
    alloc = 0,
    covers = "finance_query::Capability::name"
)]
fn capability_name() {
    keep(keep(Capability::FUNDAMENTALS).name());
}

// ── Ticker / Tickers cache behavior (canned provider, no network) ───────────
//
// `Ticker`/`Tickers` normally fetch over HTTP, and `StrategyContext`-style
// direct construction isn't available here (their caches are genuinely
// private state, not a public-visibility issue) — but the *provider* they
// fetch through is an injectable seam. `CannedProvider` answers every quote
// and chart request immediately from an in-memory fixture, so these gate the
// real cache/dispatch logic (first access fetches, subsequent accesses are
// free) with zero network and full determinism.

struct CannedProvider {
    id: &'static str,
    quotes: bool,
}

impl CannedProvider {
    const fn new(id: &'static str) -> Self {
        Self { id, quotes: true }
    }

    const fn charts_only(id: &'static str) -> Self {
        Self { id, quotes: false }
    }
}

impl finance_query::ProviderCore for CannedProvider {
    fn id(&self) -> Provider {
        Provider::custom(self.id)
    }
}

/// `QuoteSummaryResponse` is `#[non_exhaustive]`, so a struct literal is not
/// available outside the crate. Assigning fields on a default is.
fn canned_quote(symbol: &str) -> QuoteSummaryResponse {
    let mut quote = QuoteSummaryResponse::default();
    quote.symbol = symbol.to_string();
    quote.price = serde_json::from_value(serde_json::json!({})).ok();
    quote
}

#[async_trait::async_trait]
impl finance_query::QuoteProvider for CannedProvider {
    async fn fetch_quote(&self, symbol: &str) -> finance_query::Result<QuoteSummaryResponse> {
        if !self.quotes {
            return Err(finance_query::ProviderCore::not_supported(
                self,
                Operation::Quote,
            ));
        }
        Ok(canned_quote(symbol))
    }

    async fn fetch_quotes_batch(
        &self,
        symbols: &[&str],
    ) -> finance_query::Result<Vec<(String, QuoteSummaryResponse)>> {
        Ok(symbols
            .iter()
            .map(|s| (s.to_string(), canned_quote(s)))
            .collect())
    }
}

#[async_trait::async_trait]
impl finance_query::ChartProvider for CannedProvider {
    async fn fetch_chart(
        &self,
        _symbol: &str,
        _interval: Interval,
        _range: TimeRange,
    ) -> finance_query::Result<Chart> {
        Ok(serde_json::from_str(CHART_JSON).unwrap())
    }
}

impl ProviderAdapter for CannedProvider {
    fn as_quote(&self) -> Option<&dyn finance_query::QuoteProvider> {
        Some(self)
    }

    fn as_chart(&self) -> Option<&dyn finance_query::ChartProvider> {
        Some(self)
    }
}

fn canned_provider_set() -> Arc<ProviderSet> {
    Arc::new(ProviderSet::new(
        vec![Arc::new(CannedProvider::new("canned")) as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential)
            .route(Capability::QUOTE, [Provider::custom("canned")])
            .route(Capability::CHART, [Provider::custom("canned")]),
    ))
}

#[fixture]
fn canned_ticker() -> (tokio::runtime::Runtime, Ticker) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let ticker = rt
        .block_on(
            Ticker::builder("AAPL")
                .with_provider_set(canned_provider_set())
                .build(),
        )
        .unwrap();
    (rt, ticker)
}

/// Cache hit after warm-up: setup builds the `Ticker`, and the warm-up run
/// fills its module cache, so measured runs only exercise the hit path.
#[bench(
    group = "ticker",
    setup = canned_ticker,
    covers = "finance_query::Ticker::quote"
)]
fn ticker_quote_then_cached(input: &(tokio::runtime::Runtime, Ticker)) {
    let (rt, ticker) = input;
    let first = rt
        .block_on(ticker.quote::<finance_query::format::Raw>())
        .unwrap();
    let second = rt
        .block_on(ticker.quote::<finance_query::format::Raw>())
        .unwrap();
    keep((first, second));
}

#[bench(
    group = "ticker",
    setup = canned_ticker,
    covers = "finance_query::Ticker::chart"
)]
fn ticker_chart_then_cached(input: &(tokio::runtime::Runtime, Ticker)) {
    let (rt, ticker) = input;
    let first = rt
        .block_on(ticker.chart(Interval::OneDay, TimeRange::OneMonth))
        .unwrap();
    let second = rt
        .block_on(ticker.chart(Interval::OneDay, TimeRange::OneMonth))
        .unwrap();
    keep((first, second));
}

fn no_cache_ticker(set: Arc<ProviderSet>) -> (tokio::runtime::Runtime, Ticker) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let ticker = rt
        .block_on(
            Ticker::builder("AAPL")
                .with_provider_set(set)
                .no_cache()
                .build(),
        )
        .unwrap();
    (rt, ticker)
}

#[fixture]
fn fallthrough_ticker() -> (tokio::runtime::Runtime, Ticker) {
    no_cache_ticker(Arc::new(ProviderSet::new(
        vec![
            Arc::new(CannedProvider::charts_only("charts_only")) as Arc<dyn ProviderAdapter>,
            Arc::new(CannedProvider::new("quotes")),
        ],
        Routes::new(Fetch::Sequential).route(
            Capability::QUOTE,
            [Provider::custom("charts_only"), Provider::custom("quotes")],
        ),
    )))
}

#[fixture]
fn parallel_ticker() -> (tokio::runtime::Runtime, Ticker) {
    no_cache_ticker(Arc::new(ProviderSet::new(
        vec![
            Arc::new(CannedProvider::new("a")) as Arc<dyn ProviderAdapter>,
            Arc::new(CannedProvider::new("b")),
            Arc::new(CannedProvider::new("c")),
        ],
        Routes::new(Fetch::Parallel).route(
            Capability::QUOTE,
            [
                Provider::custom("a"),
                Provider::custom("b"),
                Provider::custom("c"),
            ],
        ),
    )))
}

#[bench(
    group = "dispatch",
    setup = fallthrough_ticker,
    alloc = 9,
    covers = "finance_query::Ticker::quote"
)]
fn dispatch_fallthrough(input: &(tokio::runtime::Runtime, Ticker)) {
    let (rt, ticker) = input;
    keep(
        rt.block_on(ticker.quote::<finance_query::format::Raw>())
            .unwrap(),
    );
}

#[fixture]
fn fallthrough_ticker_only() -> Ticker {
    fallthrough_ticker().1
}

/// Awaited on the counting executor, so the claim gates polls to completion
/// when the first provider falls through.
#[bench(
    group = "dispatch",
    setup = fallthrough_ticker_only,
    covers = "finance_query::Ticker::quote"
)]
async fn dispatch_fallthrough_polls(ticker: &Ticker) {
    keep(ticker.quote::<finance_query::format::Raw>().await.unwrap());
}

#[bench(
    group = "dispatch",
    setup = parallel_ticker,
    alloc = 11,
    covers = "finance_query::Ticker::quote"
)]
fn dispatch_parallel(input: &(tokio::runtime::Runtime, Ticker)) {
    let (rt, ticker) = input;
    keep(
        rt.block_on(ticker.quote::<finance_query::format::Raw>())
            .unwrap(),
    );
}

#[fixture]
fn unsupported_ticker() -> (tokio::runtime::Runtime, Ticker) {
    no_cache_ticker(Arc::new(ProviderSet::new(
        vec![
            Arc::new(CannedProvider::charts_only("a")) as Arc<dyn ProviderAdapter>,
            Arc::new(CannedProvider::charts_only("b")),
        ],
        Routes::new(Fetch::Sequential).route(
            Capability::QUOTE,
            [Provider::custom("a"), Provider::custom("b")],
        ),
    )))
}

#[bench(
    group = "dispatch",
    setup = unsupported_ticker,
    alloc = 9,
    covers = "finance_query::Ticker::quote"
)]
fn dispatch_all_unsupported(input: &(tokio::runtime::Runtime, Ticker)) {
    let (rt, ticker) = input;
    keep(
        rt.block_on(ticker.quote::<finance_query::format::Raw>())
            .unwrap_err(),
    );
}

/// Rate limits every other call, so each quote is retried once.
struct FlakyProvider {
    calls: AtomicUsize,
}

impl finance_query::ProviderCore for FlakyProvider {
    fn id(&self) -> Provider {
        Provider::custom("flaky")
    }
}

#[async_trait::async_trait]
impl finance_query::QuoteProvider for FlakyProvider {
    async fn fetch_quote(&self, symbol: &str) -> finance_query::Result<QuoteSummaryResponse> {
        if self.calls.fetch_add(1, Ordering::Relaxed) % 2 == 0 {
            return Err(FinanceError::rate_limited(Some(
                std::time::Duration::from_secs(0),
            )));
        }
        Ok(canned_quote(symbol))
    }
}

impl ProviderAdapter for FlakyProvider {
    fn as_quote(&self) -> Option<&dyn finance_query::QuoteProvider> {
        Some(self)
    }
}

#[fixture]
fn rate_limited_ticker() -> (tokio::runtime::Runtime, Ticker) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let set = ProviderSet::new(
        vec![Arc::new(FlakyProvider {
            calls: AtomicUsize::new(0),
        }) as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential).route(Capability::QUOTE, [Provider::custom("flaky")]),
    )
    .with_retry_policy(Some(RetryPolicy::new(2)));
    let ticker = rt
        .block_on(
            Ticker::builder("AAPL")
                .with_provider_set(Arc::new(set))
                .no_cache()
                .build(),
        )
        .unwrap();
    (rt, ticker)
}

#[bench(
    group = "dispatch",
    setup = rate_limited_ticker,
    alloc = 7,
    covers = "finance_query::Ticker::quote"
)]
fn dispatch_rate_limited_retry(input: &(tokio::runtime::Runtime, Ticker)) {
    let (rt, ticker) = input;
    keep(
        rt.block_on(ticker.quote::<finance_query::format::Raw>())
            .unwrap(),
    );
}

struct CannedMarkets;

impl finance_query::ProviderCore for CannedMarkets {
    fn id(&self) -> Provider {
        Provider::custom("canned_markets")
    }
}

#[async_trait::async_trait]
impl finance_query::CryptoProvider for CannedMarkets {
    async fn fetch_crypto_quote(
        &self,
        id: &str,
        _vs_currency: &str,
    ) -> finance_query::Result<CryptoQuote> {
        Ok(serde_json::from_value(serde_json::json!({
            "id": id,
            "symbol": "BTC",
            "name": "Bitcoin",
            "price": 59889.99,
            "market_cap": 1_204_978_320_000.0,
            "volume_24h": 29_613_387_776.0,
            "change": -1440.70,
            "change_percent": -2.35,
            "high_24h": 60164.19,
            "low_24h": 59838.65,
            "circulating_supply": 20_117_924.0,
        }))
        .unwrap())
    }
}

#[async_trait::async_trait]
impl finance_query::ForexProvider for CannedMarkets {
    async fn fetch_forex_quote(&self, from: &str, to: &str) -> finance_query::Result<ForexQuote> {
        Ok(serde_json::from_value(serde_json::json!({
            "symbol": format!("{from}{to}"),
            "base_currency": from,
            "quote_currency": to,
            "bid": 1.0842,
            "ask": 1.0844,
            "price": 1.0843,
            "change": 0.0012,
            "change_percent": 0.11,
            "timestamp": 1_700_000_000_i64,
        }))
        .unwrap())
    }
}

impl ProviderAdapter for CannedMarkets {
    fn as_crypto(&self) -> Option<&dyn finance_query::CryptoProvider> {
        Some(self)
    }

    fn as_forex(&self) -> Option<&dyn finance_query::ForexProvider> {
        Some(self)
    }
}

fn canned_markets() -> Providers {
    Providers::from_set(Arc::new(ProviderSet::new(
        vec![Arc::new(CannedMarkets) as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential)
            .route(Capability::CRYPTO, [Provider::custom("canned_markets")])
            .route(Capability::FOREX, [Provider::custom("canned_markets")]),
    )))
}

#[fixture]
fn canned_crypto_coin() -> (tokio::runtime::Runtime, CryptoCoin) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    (rt, canned_markets().crypto("bitcoin"))
}

#[fixture]
fn canned_forex_pair() -> (tokio::runtime::Runtime, ForexPair) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    (rt, canned_markets().forex("EUR", "USD"))
}

/// Cache hit after warm-up: the handle from setup is already filled.
#[bench(
    group = "crypto",
    setup = canned_crypto_coin,
    alloc = 11,
    covers = "finance_query::CryptoCoin::quote"
)]
fn crypto_coin_quote_then_cached(input: &(tokio::runtime::Runtime, CryptoCoin)) {
    let (rt, coin) = input;
    let first = rt.block_on(coin.quote("usd")).unwrap();
    let second = rt.block_on(coin.quote("usd")).unwrap();
    keep((first, second));
}

/// Cache hit after warm-up: the handle from setup is already filled.
#[bench(
    group = "forex",
    setup = canned_forex_pair,
    alloc = 7,
    covers = "finance_query::ForexPair::quote"
)]
fn forex_pair_quote_then_cached(input: &(tokio::runtime::Runtime, ForexPair)) {
    let (rt, pair) = input;
    let first = rt.block_on(pair.quote()).unwrap();
    let second = rt.block_on(pair.quote()).unwrap();
    keep((first, second));
}

#[fixture]
fn canned_tickers() -> (tokio::runtime::Runtime, Tickers) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let tickers = rt
        .block_on(
            Tickers::builder(["AAPL", "MSFT", "GOOGL"])
                .with_provider_set(canned_provider_set())
                .build(),
        )
        .unwrap();
    (rt, tickers)
}

/// Cache hit after warm-up: the batch from setup is already filled.
#[bench(
    group = "tickers",
    setup = canned_tickers,
    covers = "finance_query::Tickers::quotes"
)]
fn tickers_batch_quote_then_cached(input: &(tokio::runtime::Runtime, Tickers)) {
    let (rt, tickers) = input;
    let first = rt.block_on(tickers.quotes()).unwrap();
    let second = rt.block_on(tickers.quotes()).unwrap();
    keep((first, second));
}

fn canned_tickers_sized(n: usize) -> (tokio::runtime::Runtime, Tickers) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let tickers = rt
        .block_on(
            Tickers::builder((0..n).map(|i| format!("S{i}")))
                .with_provider_set(canned_provider_set())
                .build(),
        )
        .unwrap();
    (rt, tickers)
}

#[bench(
    group = "tickers",
    setup_sized = canned_tickers_sized,
    sizes(125, 250, 500),
    complexity = "n",
    covers = "finance_query::Tickers::quotes"
)]
fn tickers_batch_quote_large_cached(input: &(tokio::runtime::Runtime, Tickers)) {
    let (rt, tickers) = input;
    let first = rt.block_on(tickers.quotes()).unwrap();
    let second = rt.block_on(tickers.quotes()).unwrap();
    keep((first, second));
}

#[bench(
    group = "tickers",
    setup_sized = canned_tickers_sized,
    sizes(125, 250, 500),
    complexity = "n",
    alloc = 13000,
    covers = "finance_query::Tickers::charts"
)]
fn tickers_batch_charts_large_cached(input: &(tokio::runtime::Runtime, Tickers)) {
    let (rt, tickers) = input;
    let first = rt
        .block_on(tickers.charts(Interval::OneDay, TimeRange::OneMonth))
        .unwrap();
    let second = rt
        .block_on(tickers.charts(Interval::OneDay, TimeRange::OneMonth))
        .unwrap();
    keep((first, second));
}

// ── Cold handles: dispatch, then cache hit ──────────────────────────────────
//
// Setup runs once and the body is warmed before measuring, so a handle built
// in setup only serves cache hits. These take the provider set from setup and
// build a fresh handle per run, so every run dispatches once and then hits.

#[fixture]
fn cold_ticker_set() -> (tokio::runtime::Runtime, Arc<ProviderSet>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    (rt, canned_provider_set())
}

async fn fresh_ticker(set: &Arc<ProviderSet>) -> Ticker {
    Ticker::builder("AAPL")
        .with_provider_set(Arc::clone(set))
        .build()
        .await
        .unwrap()
}

#[bench(
    group = "ticker",
    setup = cold_ticker_set,
    covers = "finance_query::Ticker::quote"
)]
fn ticker_quote_then_cached_cold(input: &(tokio::runtime::Runtime, Arc<ProviderSet>)) {
    let (rt, set) = input;
    let ticker = rt.block_on(fresh_ticker(set));
    let first = rt
        .block_on(ticker.quote::<finance_query::format::Raw>())
        .unwrap();
    let second = rt
        .block_on(ticker.quote::<finance_query::format::Raw>())
        .unwrap();
    keep((first, second));
}

#[bench(
    group = "ticker",
    setup = cold_ticker_set,
    covers = "finance_query::Ticker::chart"
)]
fn ticker_chart_then_cached_cold(input: &(tokio::runtime::Runtime, Arc<ProviderSet>)) {
    let (rt, set) = input;
    let ticker = rt.block_on(fresh_ticker(set));
    let first = rt
        .block_on(ticker.chart(Interval::OneDay, TimeRange::OneMonth))
        .unwrap();
    let second = rt
        .block_on(ticker.chart(Interval::OneDay, TimeRange::OneMonth))
        .unwrap();
    keep((first, second));
}

#[fixture]
fn cold_crypto() -> (tokio::runtime::Runtime, Providers) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    (rt, canned_markets())
}

#[bench(
    group = "crypto",
    setup = cold_crypto,
    alloc = 40,
    covers = "finance_query::CryptoCoin::quote"
)]
fn crypto_coin_quote_then_cached_cold(input: &(tokio::runtime::Runtime, Providers)) {
    let (rt, providers) = input;
    let coin = providers.crypto("bitcoin");
    let first = rt.block_on(coin.quote("usd")).unwrap();
    let second = rt.block_on(coin.quote("usd")).unwrap();
    keep((first, second));
}

#[bench(
    group = "forex",
    setup = cold_crypto,
    alloc = 32,
    covers = "finance_query::ForexPair::quote"
)]
fn forex_pair_quote_then_cached_cold(input: &(tokio::runtime::Runtime, Providers)) {
    let (rt, providers) = input;
    let pair = providers.forex("EUR", "USD");
    let first = rt.block_on(pair.quote()).unwrap();
    let second = rt.block_on(pair.quote()).unwrap();
    keep((first, second));
}

fn fresh_tickers(
    rt: &tokio::runtime::Runtime,
    set: &Arc<ProviderSet>,
    symbols: impl IntoIterator<Item = String>,
) -> Tickers {
    rt.block_on(
        Tickers::builder(symbols)
            .with_provider_set(Arc::clone(set))
            .build(),
    )
    .unwrap()
}

#[bench(
    group = "tickers",
    setup = cold_ticker_set,
    covers = "finance_query::Tickers::quotes"
)]
fn tickers_batch_quote_then_cached_cold(input: &(tokio::runtime::Runtime, Arc<ProviderSet>)) {
    let (rt, set) = input;
    let tickers = fresh_tickers(rt, set, ["AAPL", "MSFT", "GOOGL"].map(String::from));
    let first = rt.block_on(tickers.quotes()).unwrap();
    let second = rt.block_on(tickers.quotes()).unwrap();
    keep((first, second));
}

fn cold_tickers_sized(n: usize) -> (tokio::runtime::Runtime, Arc<ProviderSet>, usize) {
    let (rt, set) = cold_ticker_set();
    (rt, set, n)
}

#[bench(
    group = "tickers",
    setup_sized = cold_tickers_sized,
    sizes(125, 250, 500),
    complexity = "n",
    covers = "finance_query::Tickers::quotes"
)]
fn tickers_batch_quote_large_cached_cold(
    input: &(tokio::runtime::Runtime, Arc<ProviderSet>, usize),
) {
    let (rt, set, n) = input;
    let tickers = fresh_tickers(rt, set, (0..*n).map(|i| format!("S{i}")));
    let first = rt.block_on(tickers.quotes()).unwrap();
    let second = rt.block_on(tickers.quotes()).unwrap();
    keep((first, second));
}

#[fixture]
fn cold_set() -> Arc<ProviderSet> {
    canned_provider_set()
}

/// Awaited directly so it runs on the counting executor. Gates how many times
/// the build-dispatch-cache-hit future is polled.
#[bench(
    group = "ticker",
    setup = cold_set,
    covers = "finance_query::Ticker::quote"
)]
async fn ticker_quote_polls_cold(set: &Arc<ProviderSet>) {
    let ticker = fresh_ticker(set).await;
    let first = ticker.quote::<finance_query::format::Raw>().await.unwrap();
    let second = ticker.quote::<finance_query::format::Raw>().await.unwrap();
    keep((first, second));
}

// ── Model (de)serialization (real Yahoo-shaped fixtures) ─────────────────────

static SEARCH_JSON: &str = include_str!("fixtures/search.json");
static NEWS_JSON: &str = include_str!("fixtures/news.json");
static CURRENCIES_JSON: &str = include_str!("fixtures/currencies.json");
static MARKET_SUMMARY_JSON: &str = include_str!("fixtures/market_summary.json");
static TRENDING_JSON: &str = include_str!("fixtures/trending.json");
static FEAR_AND_GREED_JSON: &str = include_str!("fixtures/fear_and_greed.json");
static FEAR_AND_GREED_CRYPTO_HISTORY_JSON: &str =
    include_str!("fixtures/fear_and_greed_crypto_history.json");
static HOURS_JSON: &str = include_str!("fixtures/hours.json");

#[soothfast::measured(group = "model_serde", covers = "finance_query::SearchResults")]
fn de_search() {
    keep(serde_json::from_str::<SearchResults>(keep(SEARCH_JSON)).unwrap());
}

#[soothfast::measured(group = "model_serde", covers = "finance_query::News")]
fn de_news() {
    keep(serde_json::from_str::<Vec<News>>(keep(NEWS_JSON)).unwrap());
}

#[soothfast::measured(group = "model_serde", covers = "finance_query::Currency")]
fn de_currencies() {
    keep(serde_json::from_str::<Vec<Currency>>(keep(CURRENCIES_JSON)).unwrap());
}

#[soothfast::measured(group = "model_serde", covers = "finance_query::MarketSummaryQuote")]
fn de_market_summary() {
    keep(serde_json::from_str::<Vec<MarketSummaryQuote>>(keep(MARKET_SUMMARY_JSON)).unwrap());
}

#[soothfast::measured(group = "model_serde", covers = "finance_query::TrendingQuote")]
fn de_trending() {
    keep(serde_json::from_str::<Vec<TrendingQuote>>(keep(TRENDING_JSON)).unwrap());
}

#[soothfast::measured(group = "model_serde", covers = "finance_query::FearAndGreed")]
fn de_fear_and_greed() {
    keep(serde_json::from_str::<FearAndGreed>(keep(FEAR_AND_GREED_JSON)).unwrap());
}

#[soothfast::measured(group = "model_serde", covers = "finance_query::FearAndGreed")]
fn de_fear_and_greed_crypto_history() {
    keep(
        serde_json::from_str::<Vec<FearAndGreed>>(keep(FEAR_AND_GREED_CRYPTO_HISTORY_JSON))
            .unwrap(),
    );
}

#[soothfast::measured(group = "model_serde", covers = "finance_query::MarketHours")]
fn de_hours() {
    keep(serde_json::from_str::<MarketHours>(keep(HOURS_JSON)).unwrap());
}

#[fixture]
fn parsed_currencies() -> Vec<Currency> {
    serde_json::from_str(CURRENCIES_JSON).unwrap()
}

#[bench(group = "model_serde", setup = parsed_currencies, covers = "finance_query::Currency")]
fn ser_currencies(currencies: &[Currency]) {
    keep(serde_json::to_string(keep(currencies)).unwrap());
}

// ── Endpoint response (de)serialization (real captured server payloads) ──────
//
// These are the heaviest per-request serde paths in production. Fixtures are
// real `GET /v2/...` responses, the shapes the server returns, not provider
// wire formats.

static QUOTE_JSON: &str = include_str!("fixtures/quote.json");
static QUOTE_ETF_JSON: &str = include_str!("fixtures/quote_etf.json");
static CHART_JSON: &str = include_str!("fixtures/chart.json");
static OPTIONS_JSON: &str = include_str!("fixtures/options.json");
static FINANCIALS_JSON: &str = include_str!("fixtures/financials.json");
static SCREENER_JSON: &str = include_str!("fixtures/screener.json");
static EDGAR_SUBMISSIONS_JSON: &str = include_str!("fixtures/edgar_submissions.json");
static EDGAR_FACTS_JSON: &str = include_str!("fixtures/edgar_facts.json");
static SECTOR_JSON: &str = include_str!("fixtures/sector.json");
static ANALYSIS_JSON: &str = include_str!("fixtures/analysis.json");
static EXCHANGES_JSON: &str = include_str!("fixtures/exchanges.json");
static HOLDERS_JSON: &str = include_str!("fixtures/holders.json");
static INDICES_JSON: &str = include_str!("fixtures/indices.json");
static INDUSTRY_JSON: &str = include_str!("fixtures/industry.json");
static LOOKUP_JSON: &str = include_str!("fixtures/lookup.json");
static RECOMMENDATIONS_JSON: &str = include_str!("fixtures/recommendations.json");

#[soothfast::measured(group = "endpoint_serde", covers = "finance_query::Quote")]
fn de_quote() {
    keep(serde_json::from_str::<Quote>(keep(QUOTE_JSON)).unwrap());
}

#[soothfast::measured(group = "endpoint_serde", alloc = 740, covers = "finance_query::Quote")]
fn de_quote_etf() {
    keep(serde_json::from_str::<Quote>(keep(QUOTE_ETF_JSON)).unwrap());
}

#[soothfast::measured(group = "endpoint_serde", covers = "finance_query::Chart")]
fn de_chart() {
    keep(serde_json::from_str::<Chart>(keep(CHART_JSON)).unwrap());
}

#[soothfast::measured(group = "endpoint_serde", covers = "finance_query::Options")]
fn de_options() {
    keep(serde_json::from_str::<Options>(keep(OPTIONS_JSON)).unwrap());
}

#[soothfast::measured(group = "endpoint_serde", covers = "finance_query::FinancialStatement")]
fn de_financials() {
    keep(serde_json::from_str::<FinancialStatement>(keep(FINANCIALS_JSON)).unwrap());
}

#[soothfast::measured(group = "endpoint_serde", covers = "finance_query::ScreenerResults")]
fn de_screener() {
    keep(serde_json::from_str::<ScreenerResults>(keep(SCREENER_JSON)).unwrap());
}

#[soothfast::measured(group = "endpoint_serde", covers = "finance_query::EdgarSubmissions")]
fn de_edgar_submissions() {
    keep(serde_json::from_str::<EdgarSubmissions>(keep(EDGAR_SUBMISSIONS_JSON)).unwrap());
}

#[soothfast::measured(group = "endpoint_serde", covers = "finance_query::CompanyFacts")]
fn de_edgar_facts() {
    keep(serde_json::from_str::<CompanyFacts>(keep(EDGAR_FACTS_JSON)).unwrap());
}

#[soothfast::measured(
    group = "endpoint_serde",
    alloc = 6,
    covers = "finance_query::quote::RecommendationTrend"
)]
fn de_recommendation_trend() {
    keep(serde_json::from_str::<RecommendationTrend>(keep(ANALYSIS_JSON)).unwrap());
}

#[soothfast::measured(
    group = "endpoint_serde",
    alloc = 550,
    covers = "finance_query::Exchange"
)]
fn de_exchanges() {
    keep(serde_json::from_str::<Vec<Exchange>>(keep(EXCHANGES_JSON)).unwrap());
}

#[soothfast::measured(
    group = "endpoint_serde",
    alloc = 240,
    covers = "finance_query::quote::InstitutionOwnership"
)]
fn de_institution_ownership() {
    keep(serde_json::from_str::<InstitutionOwnership>(keep(HOLDERS_JSON)).unwrap());
}

#[soothfast::measured(
    group = "endpoint_serde",
    alloc = 1900,
    covers = "finance_query::BatchQuotesResponse"
)]
fn de_indices() {
    keep(serde_json::from_str::<BatchQuotesResponse>(keep(INDICES_JSON)).unwrap());
}

#[soothfast::measured(
    group = "endpoint_serde",
    alloc = 230,
    covers = "finance_query::IndustryData"
)]
fn de_industry() {
    keep(serde_json::from_str::<IndustryData>(keep(INDUSTRY_JSON)).unwrap());
}

#[soothfast::measured(
    group = "endpoint_serde",
    alloc = 120,
    covers = "finance_query::LookupResults"
)]
fn de_lookup() {
    keep(serde_json::from_str::<LookupResults>(keep(LOOKUP_JSON)).unwrap());
}

#[soothfast::measured(
    group = "endpoint_serde",
    alloc = 9,
    covers = "finance_query::Recommendation"
)]
fn de_recommendations() {
    keep(serde_json::from_str::<Recommendation>(keep(RECOMMENDATIONS_JSON)).unwrap());
}

// ── Polars DataFrame conversions (feature: dataframe) ────────────────────────

#[fixture]
fn parsed_chart() -> Chart {
    serde_json::from_str(CHART_JSON).unwrap()
}

#[fixture]
fn parsed_options() -> Options {
    serde_json::from_str(OPTIONS_JSON).unwrap()
}

#[fixture]
fn parsed_quote() -> Quote {
    serde_json::from_str(QUOTE_JSON).unwrap()
}

#[fixture]
fn parsed_quote_etf() -> Quote {
    serde_json::from_str(QUOTE_ETF_JSON).unwrap()
}

#[bench(
    group = "dataframe",
    setup_sized = synthetic_candles,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 88,
    covers = "finance_query::Candle::vec_to_dataframe"
)]
fn df_candles(candles: &[Candle]) {
    keep(Candle::vec_to_dataframe(keep(candles)).unwrap());
}

#[bench(group = "dataframe", setup = parsed_chart, alloc = 130, covers = "finance_query::Chart::to_dataframe")]
fn df_chart(chart: &Chart) {
    keep(keep(chart).to_dataframe().unwrap());
}

#[bench(group = "dataframe", setup = parsed_options, alloc = 130, covers = "finance_query::Options::calls")]
fn df_option_calls(options: &Options) {
    keep(keep(options).calls().to_dataframe().unwrap());
}

#[bench(group = "dataframe", setup = parsed_quote, alloc = 1700, covers = "finance_query::Quote::to_dataframe")]
fn df_quote(quote: &Quote) {
    keep(keep(quote).to_dataframe().unwrap());
}

#[bench(
    group = "dataframe",
    setup = parsed_quote_etf,
    alloc = 1900,
    covers = "finance_query::Quote::to_dataframe"
)]
fn df_quote_etf(quote: &Quote) {
    keep(keep(quote).to_dataframe().unwrap());
}

#[fixture]
fn parsed_sector() -> SectorData {
    serde_json::from_str(SECTOR_JSON).unwrap()
}

#[bench(
    group = "dataframe",
    setup = parsed_sector,
    alloc = 1800,
    covers = "finance_query::SectorData::to_nested_dataframe"
)]
fn df_sector_nested(sector: &SectorData) {
    keep(keep(sector).to_nested_dataframe().unwrap());
    keep(keep(sector).top_companies_dataframe().unwrap());
}

#[fixture]
fn batch_quotes() -> BatchQuotesResponse {
    let quote: serde_json::Value = serde_json::from_str(QUOTE_JSON).unwrap();
    let quotes: serde_json::Map<String, serde_json::Value> = (0..10)
        .map(|i| (format!("SYM{i}"), quote.clone()))
        .collect();
    serde_json::from_value(serde_json::json!({ "quotes": quotes, "errors": {} })).unwrap()
}

#[bench(
    group = "dataframe",
    setup = batch_quotes,
    alloc = 21000,
    covers = "finance_query::BatchQuotesResponse::to_dataframe"
)]
fn df_batch_quotes(batch: &BatchQuotesResponse) {
    keep(keep(batch).to_dataframe().unwrap());
}

#[fixture]
fn batch_sparks() -> BatchSparksResponse {
    let spark = |symbol: String| {
        serde_json::json!({
            "symbol": symbol, "meta": {"symbol": "AAPL"},
            "timestamps": (0..500).collect::<Vec<i64>>(),
            "closes": (0..500).map(f64::from).collect::<Vec<f64>>(),
            "interval": "5m", "range": "1d"
        })
    };
    let sparks: serde_json::Map<String, serde_json::Value> = (0..10)
        .map(|i| (format!("SYM{i}"), spark(format!("SYM{i}"))))
        .collect();
    serde_json::from_value(serde_json::json!({ "sparks": sparks, "errors": {} })).unwrap()
}

#[bench(
    group = "dataframe",
    setup = batch_sparks,
    alloc = 47,
    covers = "finance_query::BatchSparksResponse::to_dataframe"
)]
fn df_batch_sparks(batch: &BatchSparksResponse) {
    keep(keep(batch).to_dataframe().unwrap());
}

#[fixture]
fn macd_series(n: usize) -> MacdResult {
    macd(&synthetic_closes(n), 12, 26, 9).unwrap()
}

#[bench(
    group = "dataframe",
    setup_sized = macd_series,
    sizes(1000, 10000, 100000),
    complexity = "n",
    alloc = 31,
    covers = "finance_query::indicators::MacdResult::to_dataframe"
)]
fn df_macd_series(result: &MacdResult) {
    keep(keep(result).to_dataframe().unwrap());
}

#[fixture]
fn parsed_company_facts() -> CompanyFacts {
    serde_json::from_str(EDGAR_FACTS_JSON).unwrap()
}

#[bench(
    group = "dataframe",
    setup = parsed_company_facts,
    alloc = 7200,
    covers = "finance_query::CompanyFacts::to_dataframe"
)]
fn df_company_facts(facts: &CompanyFacts) {
    keep(keep(facts).to_dataframe().unwrap());
}

// ── Provider wire parsers (raw upstream bodies, internal entrypoint) ─────────

static YAHOO_BATCH_QUOTE_JSON: &[u8] = include_bytes!("../tests/fixtures/yahoo/batch_quote.json");

#[bench(group = "wire_serde", alloc = 90, covers = "finance_query::Quote")]
fn de_yahoo_quote_batch() {
    keep(__bench::parse_quote_batch(keep(YAHOO_BATCH_QUOTE_JSON)).unwrap());
}

static YAHOO_CHART_JSON: &[u8] = include_bytes!("../tests/fixtures/yahoo/chart.json");
static YAHOO_QUOTE_SUMMARY_JSON: &[u8] =
    include_bytes!("../tests/fixtures/yahoo/quote_summary_price.json");

#[bench(group = "wire_serde", alloc = 190, covers = "finance_query::Chart")]
fn de_yahoo_chart() {
    keep(__bench::parse_chart(keep(YAHOO_CHART_JSON)).unwrap());
}

#[bench(group = "wire_serde", alloc = 66, covers = "finance_query::Quote")]
fn de_yahoo_quote_summary() {
    keep(__bench::parse_quote_summary(keep(YAHOO_QUOTE_SUMMARY_JSON)).unwrap());
}

static YAHOO_QUOTE_SUMMARY_FULL_JSON: &[u8] =
    include_bytes!("../tests/fixtures/yahoo/quote_summary_full.json");

#[bench(group = "wire_serde", alloc = 41000, covers = "finance_query::Quote")]
fn de_yahoo_quote_summary_full() {
    keep(__bench::parse_quote_summary(keep(YAHOO_QUOTE_SUMMARY_FULL_JSON)).unwrap());
}

fn yahoo_chart_body_sized(n: usize) -> Vec<u8> {
    let mut body: serde_json::Value = serde_json::from_slice(YAHOO_CHART_JSON).unwrap();
    let closes = synthetic_closes(n);
    let result = &mut body["chart"]["result"][0];
    result["timestamp"] = (0..n)
        .map(|i| 1_700_000_000_i64 + i as i64 * 86_400)
        .collect();
    result["indicators"]["quote"][0] = serde_json::json!({
        "open": closes,
        "high": closes.iter().map(|c| c + 1.0).collect::<Vec<_>>(),
        "low": closes.iter().map(|c| c - 1.0).collect::<Vec<_>>(),
        "close": closes,
        "volume": vec![1_000_000_i64; n],
    });
    result["indicators"]["adjclose"][0]["adjclose"] = closes.into();
    serde_json::to_vec(&body).unwrap()
}

#[bench(
    group = "wire_serde",
    setup_sized = yahoo_chart_body_sized,
    sizes(252, 2520, 25200),
    complexity = "n",
    alloc = 270,
    covers = "finance_query::Chart"
)]
fn de_yahoo_chart_sized(body: &[u8]) {
    keep(__bench::parse_chart(keep(body)).unwrap());
}

fn yahoo_quote_batch_body_sized(n: usize) -> Vec<u8> {
    let mut body: serde_json::Value = serde_json::from_slice(YAHOO_BATCH_QUOTE_JSON).unwrap();
    let template = body["quoteResponse"]["result"][0].clone();
    body["quoteResponse"]["result"] = (0..n)
        .map(|i| {
            let mut quote = template.clone();
            quote["symbol"] = format!("SYM{i}").into();
            quote
        })
        .collect();
    serde_json::to_vec(&body).unwrap()
}

#[bench(
    group = "wire_serde",
    setup_sized = yahoo_quote_batch_body_sized,
    sizes(50, 250, 500),
    complexity = "n",
    alloc = 15000,
    covers = "finance_query::Quote"
)]
fn de_yahoo_quote_batch_sized(body: &[u8]) {
    keep(__bench::parse_quote_batch(keep(body)).unwrap());
}

static FMP_QUOTE_JSON: &[u8] = include_bytes!("../tests/fixtures/fmp/quote.json");
static FMP_DAILY_JSON: &[u8] = include_bytes!("../tests/fixtures/fmp/historical_daily.json");
static FMP_INTRADAY_JSON: &[u8] = include_bytes!("../tests/fixtures/fmp/historical_intraday.json");
static FMP_INCOME_JSON: &[u8] = include_bytes!("../tests/fixtures/fmp/income_statement.json");

#[bench(group = "wire_serde", alloc = 10, covers = "finance_query::Quote")]
fn de_fmp_quote() {
    keep(__bench::parse_fmp_quote(keep(FMP_QUOTE_JSON)).unwrap());
}

#[bench(group = "wire_serde", alloc = 72, covers = "finance_query::Candle")]
fn de_fmp_daily_chart() {
    keep(__bench::parse_fmp_daily_chart(keep(FMP_DAILY_JSON)).unwrap());
}

#[bench(group = "wire_serde", alloc = 73, covers = "finance_query::Candle")]
fn de_fmp_intraday_chart() {
    keep(__bench::parse_fmp_intraday_chart(keep(FMP_INTRADAY_JSON)).unwrap());
}

#[bench(
    group = "wire_serde",
    alloc = 690,
    covers = "finance_query::FinancialStatement"
)]
fn de_fmp_income() {
    keep(__bench::parse_fmp_income(keep(FMP_INCOME_JSON)).unwrap());
}

static POLYGON_SNAPSHOT_JSON: &[u8] = include_bytes!("../tests/fixtures/polygon/snapshot.json");
static POLYGON_AGGREGATES_JSON: &[u8] = include_bytes!("../tests/fixtures/polygon/aggregates.json");
static POLYGON_INCOME_JSON: &[u8] =
    include_bytes!("../tests/fixtures/polygon/income_statements.json");

#[bench(group = "wire_serde", alloc = 7, covers = "finance_query::Quote")]
fn de_polygon_quote() {
    keep(__bench::parse_polygon_quote(keep(POLYGON_SNAPSHOT_JSON)).unwrap());
}

#[bench(group = "wire_serde", alloc = 9, covers = "finance_query::StockBar")]
fn de_polygon_bars() {
    keep(__bench::parse_polygon_bars(keep(POLYGON_AGGREGATES_JSON)).unwrap());
}

#[bench(
    group = "wire_serde",
    alloc = 650,
    covers = "finance_query::FinancialStatement"
)]
fn de_polygon_income() {
    keep(__bench::parse_polygon_income(keep(POLYGON_INCOME_JSON)).unwrap());
}

// ── FRED economic series + Treasury yield curve (feature: fred) ───────────────

static FRED_SERIES_JSON: &str = include_str!("fixtures/fred_series.json");
static TREASURY_YIELDS_JSON: &str = include_str!("fixtures/treasury_yields.json");

#[soothfast::measured(group = "economic_serde", covers = "finance_query::fred::MacroSeries")]
fn de_fred_series() {
    keep(serde_json::from_str::<MacroSeries>(keep(FRED_SERIES_JSON)).unwrap());
}

#[soothfast::measured(
    group = "economic_serde",
    covers = "finance_query::fred::TreasuryYield"
)]
fn de_treasury_yields() {
    keep(serde_json::from_str::<Vec<TreasuryYield>>(keep(TREASURY_YIELDS_JSON)).unwrap());
}

// ── CoinGecko crypto market data (feature: coingecko) ───────────────────────────

static CRYPTO_JSON: &str = include_str!("fixtures/crypto.json");

#[soothfast::measured(group = "crypto_serde", covers = "finance_query::coingecko::CoinQuote")]
fn de_crypto_coins() {
    keep(serde_json::from_str::<Vec<CoinQuote>>(keep(CRYPTO_JSON)).unwrap());
}

// ── RSS/Atom feed parsing ────────────────────────────────────────────────────

static FEED_RSS: &[u8] = include_bytes!("fixtures/feed_rss.xml");

#[fixture]
fn feed_bytes() -> Vec<u8> {
    FEED_RSS.to_vec()
}

#[bench(group = "feeds", setup = feed_bytes, covers = "finance_query::feeds::parse_bytes")]
fn rss_parse(bytes: &[u8]) {
    keep(finance_query::feeds::parse_bytes(keep(bytes), "bench").unwrap());
}

// ── Dictionary-tier translation (feature: translation, pure Rust) ─────────────
//
// `translate_texts` is async, but the dictionary tier is sync compute; we
// drive it on a single-threaded runtime built in setup (outside the measured
// region). With `translation` (and NOT `translation-offline`) only the
// dictionary backend runs — deterministic, no model load, no network.

#[fixture]
fn translation_inputs() -> (tokio::runtime::Runtime, Vec<String>, Lang) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let texts: Vec<String> = [
        "Strong Buy",
        "Buy",
        "Hold",
        "Sell",
        "Underperform",
        "Market Cap",
        "Earnings per share grew year over year.",
        "The company raised its full-year revenue guidance.",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let lang = Lang::parse("es").unwrap();
    (rt, texts, lang)
}

// Small enough that a codegen change alone crosses +5% with source unchanged.
#[bench(
    group = "translation",
    setup = translation_inputs,
    tolerance = "8%",
    covers = "finance_query::translation::translate_texts"
)]
fn translate_dictionary(input: &(tokio::runtime::Runtime, Vec<String>, Lang)) {
    let (rt, texts, lang) = input;
    keep(
        rt.block_on(translate_texts(keep(texts), keep(lang)))
            .unwrap(),
    );
}

/// Echoes input back unchanged — deterministic, no network, no model load.
struct EchoBackend;

#[async_trait::async_trait]
impl TranslationBackend for EchoBackend {
    fn id(&self) -> &'static str {
        "bench-echo"
    }

    async fn translate_batch(
        &self,
        texts: &[String],
        _target: &Lang,
    ) -> finance_query::Result<Vec<String>> {
        Ok(texts.to_vec())
    }
}

#[soothfast::measured(
    group = "translation",
    covers = "finance_query::translation::set_backend"
)]
fn translation_set_backend() {
    set_backend(keep(std::sync::Arc::new(EchoBackend)));
}

#[fixture]
fn translate_news_inputs() -> (tokio::runtime::Runtime, Vec<News>, Lang) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let news: Vec<News> = serde_json::from_str(NEWS_JSON).unwrap();
    let lang = Lang::parse("ja").unwrap();
    // Backend and memo are process-wide; pin them so bench order cannot change the counts.
    set_backend(std::sync::Arc::new(EchoBackend));
    rt.block_on(translate_with(&mut news.clone(), &lang))
        .unwrap();
    (rt, news, lang)
}

#[bench(
    group = "translation",
    setup = translate_news_inputs,
    covers = "finance_query::translation::translate"
)]
fn translation_translate(input: &(tokio::runtime::Runtime, Vec<News>, Lang)) {
    let (rt, news, lang) = input;
    let mut news = news.clone();
    rt.block_on(translate(keep(&mut news), &lang.code()))
        .unwrap();
    keep(news);
}

#[bench(
    group = "translation",
    setup = translate_news_inputs,
    covers = "finance_query::translation::translate_with"
)]
fn translation_translate_with(input: &(tokio::runtime::Runtime, Vec<News>, Lang)) {
    let (rt, news, lang) = input;
    let mut news = news.clone();
    rt.block_on(translate_with(keep(&mut news), lang)).unwrap();
    keep(news);
}

// ── Offline VADER sentiment scoring (feature: sentiment, pure Rust) ───────────
//
// Gates the lexicon-scoring path behind `Ticker::news()` /
// `EarningsTranscript::overall_sentiment()` over real captured payloads.

static NEWS_SYMBOL_JSON: &str = include_str!("fixtures/news_symbol.json");
static SENTIMENT_TRANSCRIPT_JSON: &str = include_str!("fixtures/transcripts.json");

#[fixture]
fn news_titles() -> Vec<String> {
    let news: Vec<News> = serde_json::from_str(NEWS_SYMBOL_JSON).unwrap();
    news.into_iter().map(|n| n.title).collect()
}

// Small enough that its instruction count tracks codegen-unit composition:
// reshuffling unrelated modules moves it ~5% without touching sentiment code.
#[bench(
    group = "sentiment",
    setup = news_titles,
    covers = "finance_query::analyze_sentiment",
    tolerance = "8%"
)]
fn score_news(titles: &[String]) {
    keep(
        titles
            .iter()
            .filter(|t| keep(analyze_sentiment(t)).score != 0.0)
            .count(),
    );
}

#[fixture]
fn sentiment_transcript() -> EarningsTranscript {
    let raw: serde_json::Value = serde_json::from_str(SENTIMENT_TRANSCRIPT_JSON).unwrap();
    let paragraphs: Vec<_> = raw["transcriptContent"]["transcript"]["paragraphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| serde_json::json!({ "text": p["text"] }))
        .collect();
    serde_json::from_value(serde_json::json!({ "text": "", "paragraphs": paragraphs })).unwrap()
}

#[bench(
    group = "sentiment",
    setup = sentiment_transcript,
    covers = "finance_query::EarningsTranscript::overall_sentiment"
)]
fn score_transcript(t: &EarningsTranscript) {
    keep(keep(t).overall_sentiment().score);
}

#[fixture]
fn canned_ticker_only() -> Ticker {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(
            Ticker::builder("AAPL")
                .with_provider_set(canned_provider_set())
                .build(),
        )
        .unwrap()
}

/// The cache-hit path of `ticker_quote_then_cached`, awaited directly so it
/// runs on the counting executor. Gates how many times the quote future is
/// polled, which instruction counts cannot see.
#[bench(
    group = "ticker",
    setup = canned_ticker_only,
    covers = "finance_query::Ticker::quote"
)]
async fn ticker_quote_polls(ticker: &Ticker) {
    let first = ticker.quote::<finance_query::format::Raw>().await.unwrap();
    let second = ticker.quote::<finance_query::format::Raw>().await.unwrap();
    keep((first, second));
}
