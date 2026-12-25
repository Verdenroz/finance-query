//! Combinators over indicator references.
//!
//! Arithmetic ([`add`](super::IndicatorRefExt::add), [`sub`](super::IndicatorRefExt::sub),
//! [`mul`](super::IndicatorRefExt::mul), [`div`](super::IndicatorRefExt::div),
//! [`abs`](super::IndicatorRefExt::abs)) is evaluated per bar from the operands'
//! values. Windowed forms ([`lag`](super::IndicatorRefExt::lag),
//! [`highest`](super::IndicatorRefExt::highest), [`lowest`](super::IndicatorRefExt::lowest))
//! are computed once per run as a derived series. A derived series is the only
//! form that survives [`htf()`](crate::refs::htf), where inner refs read a
//! two-slot window rather than the full history.
//!
//! Under `htf`, price refs normally keep reading the base timeframe. A
//! windowed combinator over a price ref is the exception: `htf(1wk,
//! close().highest(4))` is the highest close of the last four weekly bars.

use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

use finance_query_types::Candle;
use finance_query_types::indicators::{Indicator, IndicatorOutput};

use super::IndicatorRef;
use crate::error::{BacktestError, Result};
use crate::indicator::{CustomSeries, SeriesSource};
use crate::strategy::StrategyContext;
use finance_query_types::indicators::SeriesMap;

/// A value that can stand in for an indicator reference: any reference, or an
/// `f64` constant.
pub trait IntoRef {
    /// The reference this value becomes.
    type Ref: IndicatorRef;

    /// Convert into a reference.
    fn into_ref(self) -> Self::Ref;
}

impl<R: IndicatorRef> IntoRef for R {
    type Ref = R;

    fn into_ref(self) -> R {
        self
    }
}

impl IntoRef for f64 {
    type Ref = Constant;

    fn into_ref(self) -> Constant {
        constant(self)
    }
}

/// Reference that always yields the same value.
///
/// Created by [`constant()`].
#[derive(Clone)]
pub struct Constant {
    value: f64,
    key: OnceLock<String>,
}

impl IndicatorRef for Constant {
    fn key(&self) -> &str {
        self.key.get_or_init(|| format!("const_{}", self.value))
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![]
    }

    fn value(&self, _ctx: &StrategyContext) -> Option<f64> {
        Some(self.value)
    }

    fn prev_value(&self, _ctx: &StrategyContext) -> Option<f64> {
        Some(self.value)
    }
}

/// Reference that yields `value` on every bar.
///
/// # Example
///
/// ```ignore
/// let above_floor = close().sub(constant(50.0)).above(0.0);
/// ```
pub fn constant(value: f64) -> Constant {
    Constant {
        value,
        key: OnceLock::new(),
    }
}

#[derive(Clone, Copy)]
pub(super) enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
}

impl ArithOp {
    fn symbol(self) -> char {
        match self {
            Self::Add => '+',
            Self::Sub => '-',
            Self::Mul => '*',
            Self::Div => '/',
        }
    }

    fn apply(self, a: Option<f64>, b: Option<f64>) -> Option<f64> {
        let (a, b) = (a?, b?);
        let result = match self {
            Self::Add => a + b,
            Self::Sub => a - b,
            Self::Mul => a * b,
            Self::Div => a / b,
        };
        result.is_finite().then_some(result)
    }
}

/// Arithmetic on two references, evaluated per bar.
///
/// Yields `None` when either operand is `None` or the result is not finite,
/// which includes division by zero.
#[derive(Clone)]
pub struct Arith<A, B> {
    left: A,
    right: B,
    op: ArithOp,
    key: String,
}

impl<A: IndicatorRef, B: IndicatorRef> Arith<A, B> {
    pub(super) fn new(left: A, right: B, op: ArithOp) -> Self {
        let key = format!("({}{}{})", left.key(), op.symbol(), right.key());
        Self {
            left,
            right,
            op,
            key,
        }
    }
}

impl<A: IndicatorRef, B: IndicatorRef> IndicatorRef for Arith<A, B> {
    fn key(&self) -> &str {
        &self.key
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.left.series_keys(visit);
        self.right.series_keys(visit);
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        let mut indicators = self.left.required_indicators();
        indicators.extend(self.right.required_indicators());
        indicators
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        let mut specs = self.left.custom_indicators();
        specs.extend(self.right.custom_indicators());
        specs
    }

    fn warmup_bars(&self) -> usize {
        self.left.warmup_bars().max(self.right.warmup_bars())
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        self.op.apply(self.left.value(ctx), self.right.value(ctx))
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        self.op
            .apply(self.left.prev_value(ctx), self.right.prev_value(ctx))
    }
}

/// Absolute value of a reference.
#[derive(Clone)]
pub struct Abs<R> {
    inner: R,
    key: String,
}

impl<R: IndicatorRef> Abs<R> {
    pub(super) fn new(inner: R) -> Self {
        let key = format!("abs({})", inner.key());
        Self { inner, key }
    }
}

impl<R: IndicatorRef> IndicatorRef for Abs<R> {
    fn key(&self) -> &str {
        &self.key
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.inner.series_keys(visit);
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.inner.required_indicators()
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        self.inner.custom_indicators()
    }

    fn warmup_bars(&self) -> usize {
        self.inner.warmup_bars()
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        self.inner.value(ctx).map(f64::abs)
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        self.inner.prev_value(ctx).map(f64::abs)
    }
}

#[derive(Clone, Copy)]
pub(super) enum WindowKind {
    Lag,
    Highest,
    Lowest,
}

impl WindowKind {
    fn name(self) -> &'static str {
        match self {
            Self::Lag => "lag",
            Self::Highest => "highest",
            Self::Lowest => "lowest",
        }
    }

    fn apply(self, values: &[Option<f64>], n: usize) -> Vec<Option<f64>> {
        match self {
            Self::Lag => lagged(values, n),
            Self::Highest => rolling_extreme(values, n, |new, old| new >= old),
            Self::Lowest => rolling_extreme(values, n, |new, old| new <= old),
        }
    }

    fn warmup(self, n: usize) -> usize {
        match self {
            Self::Lag => n,
            Self::Highest | Self::Lowest => n.saturating_sub(1),
        }
    }
}

fn lagged(values: &[Option<f64>], n: usize) -> Vec<Option<f64>> {
    (0..values.len())
        .map(|i| i.checked_sub(n).and_then(|j| values[j]))
        .collect()
}

/// Extreme over the trailing `n` values, `None` until `n` consecutive values
/// are present. `evicts(new, old)` says whether `new` makes `old` irrelevant.
fn rolling_extreme(
    values: &[Option<f64>],
    n: usize,
    evicts: fn(f64, f64) -> bool,
) -> Vec<Option<f64>> {
    let mut window: VecDeque<(usize, f64)> = VecDeque::new();
    let mut run = 0;
    values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let Some(value) = *value else {
                window.clear();
                run = 0;
                return None;
            };
            run += 1;
            while window.back().is_some_and(|&(_, old)| evicts(value, old)) {
                window.pop_back();
            }
            window.push_back((i, value));
            while window
                .front()
                .is_some_and(|&(j, _)| j.saturating_add(n) <= i)
            {
                window.pop_front();
            }
            window.front().filter(|_| run >= n).map(|&(_, v)| v)
        })
        .collect()
}

struct WindowSource<R> {
    operand: R,
    kind: WindowKind,
    n: usize,
    warmup: usize,
}

impl<R: IndicatorRef> SeriesSource for WindowSource<R> {
    fn compute(&self, candles: &[Candle], computed: &SeriesMap) -> Result<IndicatorOutput> {
        if self.n == 0 && !matches!(self.kind, WindowKind::Lag) {
            return Err(BacktestError::invalid_param(
                self.kind.name(),
                "window must be at least 1 bar",
            ));
        }
        let values: Vec<Option<f64>> = (0..candles.len())
            .map(|index| {
                let ctx = StrategyContext {
                    candles,
                    index,
                    position: None,
                    equity: 0.0,
                    indicators: computed,
                    slots: Default::default(),
                    extremes: None,
                    indicator_index: None,
                };
                self.operand.value(&ctx).filter(|v| v.is_finite())
            })
            .collect();
        Ok(self.kind.apply(&values, self.n).into())
    }

    fn warmup_bars(&self) -> usize {
        self.warmup
    }

    fn is_derived(&self) -> bool {
        true
    }
}

/// A windowed series derived from another reference ([`lag`], [`highest`],
/// [`lowest`]), computed once per run.
///
/// [`lag`]: super::IndicatorRefExt::lag
/// [`highest`]: super::IndicatorRefExt::highest
/// [`lowest`]: super::IndicatorRefExt::lowest
#[derive(Clone)]
pub struct Derived<R> {
    operand: R,
    spec: CustomSeries,
}

impl<R: IndicatorRef> Derived<R> {
    pub(super) fn new(operand: R, kind: WindowKind, n: usize) -> Self {
        // An operand with no warmup still has its first value on bar 0, one bar in.
        let warmup = operand.warmup_bars().max(1) + kind.warmup(n);
        let key = format!("{}({},{})", kind.name(), operand.key(), n);
        let source = WindowSource {
            operand: operand.clone(),
            kind,
            n,
            warmup,
        };
        Self {
            operand,
            spec: CustomSeries::from_source(key, Arc::new(source)),
        }
    }
}

impl<R: IndicatorRef> IndicatorRef for Derived<R> {
    fn key(&self) -> &str {
        self.spec.key()
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.operand.required_indicators()
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        let mut specs = self.operand.custom_indicators();
        specs.push(self.spec.clone());
        specs
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        ctx.indicator(self.key())
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        ctx.indicator_prev(self.key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::condition::Condition;
    use crate::config::BacktestConfig;
    use crate::engine::{BacktestEngine, precompute};
    use crate::refs::*;
    use crate::strategy::StrategyBuilder;
    use finance_query_types::indicators::{CustomIndicator, IndicatorInput, IndicatorOutput};

    fn wavy_candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let p = 100.0 + (i as f64 * 0.3).sin() * 8.0 + (i as f64 * 0.07).cos() * 3.0;
                Candle::__new(i as i64, p, p * 1.01, p * 0.99, p, 1000.0, Some(p), None)
            })
            .collect()
    }

    fn series_of<R: IndicatorRef>(candles: &[Candle], r: R) -> Vec<Option<f64>> {
        let key = r.key().to_string();
        let strategy = StrategyBuilder::new("probe")
            .entry(r.clone().above(0.0))
            .exit(r.below(0.0))
            .build();
        precompute(candles, &strategy)
            .unwrap()
            .remove(&key)
            .unwrap()
    }

    fn gappy(values: &[Option<f64>]) -> impl IndicatorRef {
        let values = values.to_vec();
        custom("gappy", move |_| values.clone())
    }

    fn eval<R: IndicatorRef>(r: &R, map: &SeriesMap) -> Option<f64> {
        let candles = wavy_candles(1);
        let ctx = StrategyContext {
            candles: &candles,
            index: 0,
            position: None,
            equity: 0.0,
            indicators: map,
            slots: Default::default(),
            extremes: None,
            indicator_index: None,
        };
        r.value(&ctx)
    }

    #[test]
    fn arith_and_abs_keep_their_operands_warmup() {
        let rvol = relative_volume(20);
        assert_eq!(rvol.warmup_bars(), 21);

        assert_eq!(rvol.clone().sub(1.0).warmup_bars(), 21);
        assert_eq!(constant(1.0).add(rvol.clone()).warmup_bars(), 21);
        assert_eq!(rvol.clone().sub(1.0).abs().warmup_bars(), 21);
        assert_eq!(sma(50).sub(rvol).warmup_bars(), 50);
    }

    #[test]
    fn spread_crossover_trades_match_cross_ref() {
        let candles = wavy_candles(300);
        let engine = BacktestEngine::new(BacktestConfig::default());

        let by_ref = StrategyBuilder::new("ref")
            .entry(sma(10).crosses_above(sma(50)))
            .exit(sma(10).crosses_below(sma(50)))
            .build();
        let by_spread = StrategyBuilder::new("spread")
            .entry(sma(10).sub(sma(50)).crosses_above(0.0))
            .exit(sma(10).sub(sma(50)).crosses_below(0.0))
            .build();

        let expected = engine.run("TEST", &candles, by_ref).unwrap();
        let actual = engine.run("TEST", &candles, by_spread).unwrap();

        assert!(!expected.trades.is_empty());
        assert_eq!(expected.trades.len(), actual.trades.len());
        for (e, a) in expected.trades.iter().zip(&actual.trades) {
            assert_eq!(e.entry_timestamp, a.entry_timestamp);
            assert_eq!(e.exit_timestamp, a.exit_timestamp);
        }
    }

    #[test]
    fn lag_equals_shifted_series() {
        let candles = wavy_candles(60);
        let base = series_of(&candles, sma(5));
        let lagged = series_of(&candles, sma(5).lag(3));

        assert_eq!(&lagged[..3], &[None, None, None]);
        assert_eq!(&lagged[3..], &base[..57]);
    }

    #[test]
    fn highest_and_lowest_equal_naive_scan() {
        let candles = wavy_candles(80);
        let closes: Vec<f64> = candles.iter().map(|c| c.close).collect();
        let n = 7;

        let highest = series_of(&candles, close().highest(n));
        let lowest = series_of(&candles, close().lowest(n));

        for i in 0..closes.len() {
            let window = (i + 1 >= n).then(|| &closes[i + 1 - n..=i]);
            let max = window.map(|w| w.iter().copied().fold(f64::MIN, f64::max));
            let min = window.map(|w| w.iter().copied().fold(f64::MAX, f64::min));
            assert_eq!(highest[i], max, "highest at {i}");
            assert_eq!(lowest[i], min, "lowest at {i}");
        }
    }

    #[test]
    fn windows_restart_after_a_gap() {
        let values = [
            Some(1.0),
            Some(5.0),
            None,
            Some(2.0),
            Some(3.0),
            Some(1.0),
            Some(4.0),
        ];
        let candles = wavy_candles(values.len());

        let highest = series_of(&candles, gappy(&values).highest(2));

        assert_eq!(
            highest,
            [None, Some(5.0), None, None, Some(3.0), Some(3.0), Some(4.0)]
        );
    }

    #[test]
    fn division_by_zero_is_none() {
        let map = SeriesMap::from_iter([
            ("custom:num".to_string(), vec![Some(4.0)]),
            ("custom:zero".to_string(), vec![Some(0.0)]),
        ]);
        let num = custom("num", |_| vec![]);
        let zero = custom("zero", |_| vec![]);

        assert_eq!(eval(&num.clone().div(zero.clone()), &map), None);
        assert_eq!(eval(&zero.clone().div(zero.clone()), &map), None);
        assert_eq!(eval(&num.clone().div(2.0), &map), Some(2.0));
        assert_eq!(eval(&num.clone().sub(zero).abs(), &map), Some(4.0));
        assert_eq!(eval(&num.mul(constant(-1.5)).abs(), &map), Some(6.0));
    }

    #[test]
    fn derived_series_list_operands_first() {
        let r = sma(10).sub(sma(50)).div(close()).highest(20);

        let keys: Vec<String> = r
            .custom_indicators()
            .iter()
            .map(|s| s.key().to_string())
            .collect();

        assert_eq!(keys, ["highest(((sma_10-sma_50)/close),20)"]);
        assert_eq!(r.custom_indicators()[0].warmup_bars(), 69);
    }

    #[test]
    fn nested_windows_chain_in_dependency_order() {
        let candles = wavy_candles(40);
        let r = close().lag(1).highest(5);

        let keys: Vec<String> = r
            .custom_indicators()
            .iter()
            .map(|s| s.key().to_string())
            .collect();
        let series = series_of(&candles, r.clone());

        assert_eq!(keys, ["lag(close,1)", "highest(lag(close,1),5)"]);
        assert_eq!(r.custom_indicators()[1].warmup_bars(), 6);
        assert_eq!(series[4], None);
        assert_eq!(
            series[5],
            Some(
                candles[..5]
                    .iter()
                    .map(|c| c.close)
                    .fold(f64::MIN, f64::max)
            )
        );
    }

    #[test]
    fn lag_warmup_covers_builtin_operand() {
        let strategy = StrategyBuilder::new("warm")
            .entry(price().above(sma(200)))
            .exit(sma(200).above(sma(200).lag(50)).not())
            .build();
        let candles = wavy_candles(500);

        let result = BacktestEngine::new(BacktestConfig::default())
            .run("TEST", &candles, strategy)
            .unwrap();

        assert!(!result.trades.is_empty());
        assert!(result.trades.iter().all(|t| t.entry_timestamp >= 250));
    }

    #[test]
    fn window_warmup_over_a_price_counts_its_first_value() {
        let candles = wavy_candles(30);
        for r in [close().lag(3), close().highest(4)] {
            let first = series_of(&candles, r.clone())
                .iter()
                .position(Option::is_some);
            assert_eq!(first.map(|i| i + 1), Some(r.warmup_bars()), "{}", r.key());
        }
    }

    #[test]
    fn window_warmup_covers_candle_lookback_operand() {
        let r = relative_volume(20).lag(5);

        assert_eq!(r.warmup_bars(), 26);
    }

    #[test]
    fn zero_width_window_is_an_error() {
        let strategy = StrategyBuilder::new("zero")
            .entry(close().highest(0).above(0.0))
            .exit(close().lowest(0).below(0.0))
            .build();

        let err = precompute(&wavy_candles(30), &strategy).unwrap_err();

        assert!(
            err.to_string().contains("window must be at least 1"),
            "{err}"
        );
    }

    #[test]
    fn huge_window_does_not_overflow() {
        let series = series_of(&wavy_candles(10), close().highest(usize::MAX));

        assert!(series.iter().all(Option::is_none));
    }

    #[test]
    fn user_key_matching_a_derived_key_is_namespaced() {
        struct Named;
        impl CustomIndicator for Named {
            fn key(&self) -> String {
                "lag(close,1)".to_string()
            }
            fn compute(
                &self,
                input: &IndicatorInput<'_>,
            ) -> finance_query_types::indicators::Result<IndicatorOutput> {
                Ok(vec![Some(1.0); input.candles().len()].into())
            }
        }
        let strategy = StrategyBuilder::new("clash")
            .entry(close().lag(1).above(0.0).and(indicator(Named).above(0.0)))
            .exit(close().below(0.0))
            .build();

        let candles = wavy_candles(30);
        let map = precompute(&candles, &strategy).unwrap();

        assert_eq!(map["custom:lag(close,1)"][5], Some(1.0));
        assert_eq!(map["lag(close,1)"][5], Some(candles[4].close));
    }

    #[test]
    fn closure_names_cannot_collide_with_price_or_derived_keys() {
        let candles = wavy_candles(30);
        let strategy = StrategyBuilder::new("names")
            .entry(
                custom("close", |c| vec![Some(1.0); c.len()])
                    .lag(1)
                    .above(0.0)
                    .and(close().lag(1).above(0.0))
                    .and(custom("lag(close,1)", |c| vec![Some(2.0); c.len()]).above(0.0)),
            )
            .exit(close().below(0.0))
            .build();

        let map = precompute(&candles, &strategy).unwrap();

        assert_eq!(map["custom:lag(close,1)"][5], Some(2.0));
        assert_eq!(map["lag(custom:close,1)"][5], Some(1.0));
        assert_eq!(map["lag(close,1)"][5], Some(candles[4].close));
    }
}
