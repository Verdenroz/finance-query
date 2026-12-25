use crate::condition::{Condition, ConditionBuilder, always_false};
use crate::config::BacktestConfig;
use crate::engine::{BacktestEngine, precompute};
use crate::indicator::CustomSeries;
use crate::optimizer::{GridSearch, ParamRange};
use crate::portfolio::{PortfolioConfig, PortfolioEngine, SymbolData};
use crate::refs::*;
use crate::resample::{base_to_htf_index, resample};
use crate::signal::Signal;
use crate::strategy::{EnsembleStrategy, Strategy, StrategyBuilder, StrategyContext};
use crate::walk_forward::WalkForwardConfig;
use finance_query_types::Candle;
use finance_query_types::constants::{Interval, Region};
use finance_query_types::indicators::{
    self, CustomIndicator, Indicator, IndicatorInput, IndicatorOutput,
};

const DAY: i64 = 86_400;

/// Daily bars starting on a Monday so weekly buckets are aligned.
fn daily_candles(n: usize) -> Vec<Candle> {
    (0..n)
        .map(|i| {
            let p = 100.0 + (i as f64 * 0.21).sin() * 9.0 + i as f64 * 0.04;
            Candle::__new(
                4 * DAY + i as i64 * DAY,
                p,
                p * 1.01,
                p * 0.99,
                p,
                1_000.0,
                Some(p),
                None,
            )
        })
        .collect()
}

#[derive(Clone)]
struct Smooth {
    period: usize,
}

impl CustomIndicator for Smooth {
    fn key(&self) -> String {
        format!("smooth_{}", self.period)
    }

    fn compute(&self, input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
        let candles = input.candles();
        let alpha = 2.0 / (self.period as f64 + 1.0);
        let mut prev: Option<f64> = None;
        Ok(candles
            .iter()
            .map(|c| {
                let next = prev.map_or(c.close, |p| p + alpha * (c.close - p));
                prev = Some(next);
                Some(next)
            })
            .collect::<Vec<_>>()
            .into())
    }

    fn warmup_bars(&self) -> usize {
        self.period
    }
}

#[derive(Clone)]
struct SmoothStrategy {
    period: usize,
}

impl Strategy for SmoothStrategy {
    fn name(&self) -> &str {
        "smooth"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        vec![CustomSeries::new(Smooth {
            period: self.period,
        })]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        let Some(smooth) = ctx.indicator(&format!("custom:smooth_{}", self.period)) else {
            return Ok(Signal::hold());
        };
        Ok(match (ctx.close() > smooth, ctx.has_position()) {
            (true, false) => ctx.signal_long(),
            (false, true) => ctx.signal_exit(),
            _ => Signal::hold(),
        })
    }

    fn warmup_period(&self) -> usize {
        self.period + 1
    }
}

fn stretched(
    candles: &[Candle],
    htf_candles: &[Candle],
    series: &[Option<f64>],
) -> Vec<Option<f64>> {
    base_to_htf_index(candles, htf_candles)
        .iter()
        .map(|i| i.and_then(|i| series[i]))
        .collect()
}

fn hold_strategy<C: Condition>(entry: C) -> impl Strategy {
    StrategyBuilder::new("htf")
        .entry(entry)
        .exit(always_false())
        .build()
}

#[test]
fn htf_custom_series_equals_manual_resample_compute_stretch() {
    let candles = daily_candles(140);
    let strategy = hold_strategy(htf(
        Interval::OneWeek,
        indicator(Smooth { period: 3 }).lag(1).above(0.0),
    ));

    let map = precompute(&candles, &strategy).unwrap();

    let weekly = resample(&candles, Interval::OneWeek, 0);
    let smooth = Smooth { period: 3 }
        .compute(&IndicatorInput::new(&weekly))
        .unwrap()
        .primary()
        .unwrap()
        .to_vec();
    let lagged: Vec<Option<f64>> = (0..smooth.len())
        .map(|i| i.checked_sub(1).and_then(|j| smooth[j]))
        .collect();
    assert_eq!(
        map["htf_1wk_custom:smooth_3"],
        stretched(&candles, &weekly, &smooth)
    );
    assert_eq!(
        map["htf_1wk_lag(custom:smooth_3,1)"],
        stretched(&candles, &weekly, &lagged)
    );
    assert!(!map.contains_key("custom:smooth_3"));
}

#[test]
fn htf_window_over_price_ref_materializes_on_htf_bars() {
    let candles = daily_candles(140);
    let strategy = hold_strategy(htf(Interval::OneWeek, close().highest(4).above(0.0)));

    let map = precompute(&candles, &strategy).unwrap();

    let weekly = resample(&candles, Interval::OneWeek, 0);
    let closes: Vec<f64> = weekly.iter().map(|c| c.close).collect();
    let highest: Vec<Option<f64>> = (0..closes.len())
        .map(|i| (i >= 3).then(|| closes[i - 3..=i].iter().copied().fold(f64::MIN, f64::max)))
        .collect();
    assert_eq!(
        map["htf_1wk_highest(close,4)"],
        stretched(&candles, &weekly, &highest)
    );
}

#[test]
fn htf_custom_condition_fires_once_the_weekly_series_exists() {
    let candles = daily_candles(140);
    let strategy = hold_strategy(htf(Interval::OneWeek, close().highest(4).above(0.0)));
    let first = precompute(&candles, &strategy).unwrap()["htf_1wk_highest(close,4)"]
        .iter()
        .position(Option::is_some)
        .unwrap();

    let result = BacktestEngine::new(BacktestConfig::default())
        .run("TEST", &candles, strategy)
        .unwrap();

    assert_eq!(result.trades.len(), 1);
    assert_eq!(
        result.trades[0].entry_timestamp,
        candles[first + 1].timestamp
    );
}

#[test]
fn ensemble_forwards_htf_requirements_and_custom_series() {
    let htf_leg = StrategyBuilder::new("weekly")
        .entry(htf(Interval::OneWeek, sma(3).above(0.0)))
        .exit(always_false())
        .build();
    let ensemble = EnsembleStrategy::new("mix")
        .add(htf_leg, 1.0)
        .unwrap()
        .add(SmoothStrategy { period: 4 }, 1.0)
        .unwrap();

    let htf_keys: Vec<String> = ensemble
        .htf_requirements()
        .into_iter()
        .map(|s| s.htf_key)
        .collect();
    let custom_keys: Vec<String> = ensemble
        .custom_indicators()
        .iter()
        .map(|s| s.key().to_string())
        .collect();

    assert_eq!(htf_keys, ["htf_1wk_sma_3"]);
    assert_eq!(custom_keys, ["custom:smooth_4"]);
}

#[test]
fn portfolio_computes_custom_series() {
    let data = vec![SymbolData::new("AAA", daily_candles(200))];

    let result = PortfolioEngine::new(PortfolioConfig::new(BacktestConfig::default()))
        .run(&data, |_| SmoothStrategy { period: 5 })
        .unwrap();

    assert!(!result.symbols["AAA"].trades.is_empty());
}

#[test]
fn portfolio_computes_htf_series() {
    let data = vec![SymbolData::new("AAA", daily_candles(200))];

    let result = PortfolioEngine::new(PortfolioConfig::new(BacktestConfig::default()))
        .run(&data, |_| {
            hold_strategy(htf(Interval::OneWeek, close().highest(4).above(0.0)))
        })
        .unwrap();

    let trades = &result.symbols["AAA"].trades;
    assert_eq!(trades.len(), 1);
    assert_eq!(trades[0].entry_timestamp, 2_764_800);
}

#[test]
fn grid_search_builds_a_custom_indicator_per_candidate() {
    let candles = daily_candles(300);

    let report = GridSearch::new()
        .param("p", ParamRange::int_range(3, 9, 3))
        .run("TEST", &candles, &BacktestConfig::default(), |p| {
            StrategyBuilder::new("grid")
                .entry(price().above(indicator(Smooth {
                    period: p["p"].as_int() as usize,
                })))
                .exit(price().below(indicator(Smooth {
                    period: p["p"].as_int() as usize,
                })))
                .build()
        })
        .unwrap();

    assert_eq!(report.results.len(), 3);
    assert!(report.results.iter().all(|r| !r.result.trades.is_empty()));
}

#[test]
fn walk_forward_runs_with_a_custom_indicator() {
    let candles = daily_candles(300);
    let grid = GridSearch::new().param("p", ParamRange::int_range(3, 9, 3));

    let report = WalkForwardConfig::new(grid, BacktestConfig::default())
        .in_sample_bars(200)
        .out_of_sample_bars(100)
        .run("TEST", &candles, |p| SmoothStrategy {
            period: p["p"].as_int() as usize,
        })
        .unwrap();

    assert_eq!(report.windows.len(), 1);
}

#[derive(Clone)]
struct UnforwardedHtf<C: Condition>(C);

impl<C: Condition> Strategy for UnforwardedHtf<C> {
    fn name(&self) -> &str {
        "unforwarded"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(if !ctx.has_position() && self.0.evaluate(ctx) {
            ctx.signal_long()
        } else {
            Signal::hold()
        })
    }
}

#[test]
fn htf_dynamic_fallback_resolves_custom_series() {
    let candles = daily_candles(60);
    let cond = htf(Interval::OneWeek, close().highest(2).above(0.0));

    let result = BacktestEngine::new(BacktestConfig::default())
        .run("TEST", &candles, UnforwardedHtf(cond))
        .unwrap();

    assert_eq!(result.trades.len(), 1);
}

fn evening_candles(n: usize) -> Vec<Candle> {
    daily_candles(n)
        .into_iter()
        .map(|c| {
            Candle::__new(
                c.timestamp + 20 * 3_600,
                c.open,
                c.high,
                c.low,
                c.close,
                c.volume,
                c.adj_close,
                None,
            )
        })
        .collect()
}

#[test]
fn one_series_under_two_calendars_stays_distinct_and_stable() {
    let candles = evening_candles(140);
    let weekly = htf(
        Interval::OneWeek,
        indicator(Smooth { period: 3 }).above(0.0),
    );
    let tokyo = htf_region(
        Interval::OneWeek,
        Region::Japan,
        indicator(Smooth { period: 3 }).above(0.0),
    );
    let tokyo_key = format!(
        "htf_1wk_utc{}_custom:smooth_3",
        Region::Japan.utc_offset_secs()
    );
    let build = || hold_strategy(weekly.clone().and(tokyo.clone()));

    let first = precompute(&candles, &build()).unwrap();

    assert_ne!(first["htf_1wk_custom:smooth_3"], first[&tokyo_key]);
    for _ in 0..10 {
        assert_eq!(precompute(&candles, &build()).unwrap(), first);
    }
}

#[test]
fn all_forwards_htf_requirements_and_trades_like_and() {
    let cond = || htf(Interval::OneWeek, sma(3).lag(1).above(100.0));
    let all = ConditionBuilder::new()
        .with_condition(cond())
        .with_condition(cond())
        .all();
    let candles = daily_candles(140);
    let engine = BacktestEngine::new(BacktestConfig::default());

    assert_eq!(all.htf_requirements().len(), 1);
    assert_eq!(all.custom_indicators()[0].key(), "htf_1wk_lag(sma_3,1)");
    let by_all = engine.run("TEST", &candles, hold_strategy(all)).unwrap();
    let by_and = engine
        .run("TEST", &candles, hold_strategy(cond().and(cond())))
        .unwrap();

    assert_eq!(by_all.trades.len(), 1);
    assert_eq!(by_all.trades.len(), by_and.trades.len());
    assert_eq!(
        by_all.trades[0].entry_timestamp,
        by_and.trades[0].entry_timestamp
    );
}

#[test]
fn nested_htf_resolves_inner_series_without_falling_back() {
    let candles = daily_candles(140);
    let inner = || htf(Interval::OneWeek, close().highest(2).above(0.0));
    let engine = BacktestEngine::new(BacktestConfig::default());

    let map = precompute(&candles, &hold_strategy(htf(Interval::OneMonth, inner()))).unwrap();
    let nested = engine
        .run(
            "TEST",
            &candles,
            hold_strategy(htf(Interval::OneMonth, inner())),
        )
        .unwrap();
    let alone = engine
        .run("TEST", &candles, hold_strategy(inner()))
        .unwrap();

    assert!(map.contains_key("htf_1wk_highest(close,2)"));
    assert_eq!(nested.trades.len(), 1);
    assert_eq!(
        nested.trades[0].entry_timestamp,
        alone.trades[0].entry_timestamp
    );
}

fn enters_unless_weekly_smooth_is_negative() -> impl Strategy {
    hold_strategy(
        htf(
            Interval::OneWeek,
            indicator(Smooth { period: 3 }).below(0.0),
        )
        .not(),
    )
}

fn first_defined_weekly_smooth(candles: &[Candle]) -> i64 {
    let map = precompute(candles, &enters_unless_weekly_smooth_is_negative()).unwrap();
    let first = map["htf_1wk_custom:smooth_3"]
        .iter()
        .position(Option::is_some)
        .unwrap();
    candles[first].timestamp
}

#[test]
fn a_negated_scoped_custom_condition_waits_for_its_series() {
    let candles = daily_candles(140);

    let result = BacktestEngine::new(BacktestConfig::default())
        .run("TEST", &candles, enters_unless_weekly_smooth_is_negative())
        .unwrap();

    assert_eq!(
        result.signals[0].timestamp,
        first_defined_weekly_smooth(&candles)
    );
}

#[test]
fn a_portfolio_negated_scoped_custom_condition_waits_for_its_series() {
    let candles = daily_candles(140);

    let result = PortfolioEngine::new(PortfolioConfig::new(BacktestConfig::default()))
        .run(&[SymbolData::new("TEST", candles.clone())], |_| {
            enters_unless_weekly_smooth_is_negative()
        })
        .unwrap();

    assert_eq!(
        result.symbols["TEST"].signals[0].timestamp,
        first_defined_weekly_smooth(&candles)
    );
}

#[derive(Clone)]
struct Failing;

impl CustomIndicator for Failing {
    fn key(&self) -> String {
        "failing".to_string()
    }

    fn compute(&self, _: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
        Err(indicators::IndicatorError::custom("feed closed"))
    }
}

#[test]
fn a_custom_indicator_error_reaches_the_caller() {
    let candles = daily_candles(30);
    let err = BacktestEngine::new(BacktestConfig::default())
        .run(
            "TEST",
            &candles,
            hold_strategy(indicator(Failing).above(0.0)),
        )
        .err()
        .unwrap();

    match err {
        crate::BacktestError::Indicator(indicators::IndicatorError::Custom(source)) => {
            assert_eq!(source.to_string(), "feed closed");
        }
        other => panic!("expected a custom indicator error, got {other:?}"),
    }
}

#[derive(Clone)]
struct SmaGap;

impl CustomIndicator for SmaGap {
    fn key(&self) -> String {
        "sma_gap".to_string()
    }

    fn compute(&self, input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
        let sma = input
            .series("sma_5")
            .ok_or_else(|| indicators::IndicatorError::custom("sma_5 missing"))?;
        Ok(input
            .candles()
            .iter()
            .zip(sma)
            .map(|(c, s)| s.map(|s| c.close - s))
            .collect::<Vec<_>>()
            .into())
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![Indicator::sma(5)]
    }
}

struct GapStrategy;

impl Strategy for GapStrategy {
    fn name(&self) -> &str {
        "gap"
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        vec![CustomSeries::new(SmaGap)]
    }

    fn on_candle(&self, _: &StrategyContext) -> crate::error::Result<Signal> {
        Ok(Signal::hold())
    }
}

#[test]
fn a_declared_dependency_is_computed_for_a_strategy_series() {
    let candles = daily_candles(40);

    let map = precompute(&candles, &GapStrategy).unwrap();

    let sma = &map["sma_5"];
    assert_eq!(map["custom:sma_gap"][3], None);
    assert_eq!(
        map["custom:sma_gap"][10],
        sma[10].map(|s| candles[10].close - s)
    );
}

#[test]
fn a_declared_dependency_is_computed_for_an_indicator_ref() {
    let candles = daily_candles(40);
    let strategy = hold_strategy(indicator(SmaGap).above(-1_000.0));

    let map = precompute(&candles, &strategy).unwrap();

    assert!(map.contains_key("sma_5"));
    assert!(map["custom:sma_gap"][10].is_some());
}

#[test]
fn a_declared_dependency_is_computed_on_htf_candles() {
    let candles = daily_candles(140);
    let strategy = hold_strategy(htf(Interval::OneWeek, indicator(SmaGap).above(-1_000.0)));

    let map = precompute(&candles, &strategy).unwrap();

    assert!(map["htf_1wk_custom:sma_gap"].iter().any(Option::is_some));
}
