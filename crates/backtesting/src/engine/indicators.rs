use std::collections::HashMap;

use crate::condition::HtfIndicatorSpec;
use crate::error::{BacktestError, Result};
use crate::indicator::CustomSeries;
use crate::resample::{base_to_htf_index, resample};
use crate::strategy::Strategy;
use finance_query_types::Candle;
use finance_query_types::constants::Interval;
use finance_query_types::indicators::SeriesMap;
use finance_query_types::indicators::{self, Indicator};

use super::custom::compute_custom;

/// Returns true if the indicator needs high/low price series.
#[inline]
fn needs_high_low(indicator: &Indicator) -> bool {
    matches!(
        indicator,
        Indicator::Atr { .. }
            | Indicator::Supertrend { .. }
            | Indicator::DonchianChannels { .. }
            | Indicator::Cci { .. }
            | Indicator::WilliamsR { .. }
            | Indicator::Adx { .. }
            | Indicator::Mfi { .. }
            | Indicator::Cmf { .. }
            | Indicator::Stochastic { .. }
            | Indicator::Aroon { .. }
            | Indicator::Ichimoku { .. }
            | Indicator::ParabolicSar { .. }
            | Indicator::KeltnerChannels { .. }
            | Indicator::TrueRange { .. }
            | Indicator::ChoppinessIndex { .. }
            | Indicator::Vwap { .. }
            | Indicator::ChaikinOscillator { .. }
            | Indicator::AccumulationDistribution { .. }
            | Indicator::BalanceOfPower { .. }
            | Indicator::ElderRay { .. }
            | Indicator::AwesomeOscillator { .. }
            | Indicator::PivotPoints { .. }
            | Indicator::FibonacciPivotPoints { .. }
            | Indicator::HeikinAshi { .. }
            | Indicator::ZigZag { .. }
            | Indicator::FibonacciRetracement { .. }
    )
}

/// Returns true if the indicator needs the volume series.
#[inline]
fn needs_volumes(indicator: &Indicator) -> bool {
    matches!(
        indicator,
        Indicator::Obv { .. }
            | Indicator::Mfi { .. }
            | Indicator::Cmf { .. }
            | Indicator::Vwma { .. }
            | Indicator::Vwap { .. }
            | Indicator::ChaikinOscillator { .. }
            | Indicator::AccumulationDistribution { .. }
    )
}

type Series = Vec<Option<f64>>;

/// Compute one indicator and return its series in [`Indicator::keys`] order.
fn compute_one(
    closes: &[f64],
    highs: &[f64],
    lows: &[f64],
    volumes: &[f64],
    opens: &[f64],
    indicator: &Indicator,
) -> Result<Vec<Series>> {
    let out = match *indicator {
        Indicator::Sma { period, .. } => vec![indicators::sma(closes, period)?],
        Indicator::Ema { period, .. } => vec![indicators::ema(closes, period)?],
        Indicator::Rsi { period, .. } => vec![indicators::rsi(closes, period)?],
        Indicator::Macd {
            fast, slow, signal, ..
        } => {
            let m = indicators::macd(closes, fast, slow, signal)?;
            vec![m.line, m.signal, m.histogram]
        }
        Indicator::BollingerBands {
            period, std_dev, ..
        } => {
            let bb = indicators::bollinger_bands(closes, period, std_dev)?;
            vec![bb.upper, bb.middle, bb.lower]
        }
        Indicator::Atr { period, .. } => vec![indicators::atr(highs, lows, closes, period)?],
        Indicator::Supertrend {
            period, multiplier, ..
        } => {
            let st = indicators::supertrend(highs, lows, closes, period, multiplier)?;
            let uptrend = st
                .is_uptrend
                .into_iter()
                .map(|v| v.map(|b| if b { 1.0 } else { 0.0 }))
                .collect();
            vec![st.value, uptrend]
        }
        Indicator::DonchianChannels { period, .. } => {
            let dc = indicators::donchian_channels(highs, lows, period)?;
            vec![dc.upper, dc.middle, dc.lower]
        }
        Indicator::Wma { period, .. } => vec![indicators::wma(closes, period)?],
        Indicator::Dema { period, .. } => vec![indicators::dema(closes, period)?],
        Indicator::Tema { period, .. } => vec![indicators::tema(closes, period)?],
        Indicator::Hma { period, .. } => vec![indicators::hma(closes, period)?],
        Indicator::Obv { .. } => vec![indicators::obv(closes, volumes)?],
        Indicator::Momentum { period, .. } => vec![indicators::momentum(closes, period)?],
        Indicator::Roc { period, .. } => vec![indicators::roc(closes, period)?],
        Indicator::Cci { period, .. } => vec![indicators::cci(highs, lows, closes, period)?],
        Indicator::WilliamsR { period, .. } => {
            vec![indicators::williams_r(highs, lows, closes, period)?]
        }
        Indicator::Adx { period, .. } => vec![indicators::adx(highs, lows, closes, period)?],
        Indicator::Mfi { period, .. } => {
            vec![indicators::mfi(highs, lows, closes, volumes, period)?]
        }
        Indicator::Cmf { period, .. } => {
            vec![indicators::cmf(highs, lows, closes, volumes, period)?]
        }
        Indicator::Cmo { period, .. } => vec![indicators::cmo(closes, period)?],
        Indicator::Vwma { period, .. } => vec![indicators::vwma(closes, volumes, period)?],
        Indicator::Alma {
            period,
            offset,
            sigma,
            ..
        } => vec![indicators::alma(closes, period, offset, sigma)?],
        Indicator::McginleyDynamic { period, .. } => {
            vec![indicators::mcginley_dynamic(closes, period)?]
        }
        Indicator::Stochastic {
            k_period,
            k_slow,
            d_period,
            ..
        } => {
            let s = indicators::stochastic(highs, lows, closes, k_period, k_slow, d_period)?;
            vec![s.k, s.d]
        }
        Indicator::StochasticRsi {
            rsi_period,
            stoch_period,
            k_period,
            d_period,
            ..
        } => {
            let s =
                indicators::stochastic_rsi(closes, rsi_period, stoch_period, k_period, d_period)?;
            vec![s.k, s.d]
        }
        Indicator::AwesomeOscillator { fast, slow, .. } => {
            vec![indicators::awesome_oscillator(highs, lows, fast, slow)?]
        }
        Indicator::CoppockCurve {
            long_roc,
            short_roc,
            wma_period,
            ..
        } => vec![indicators::coppock_curve(
            closes, long_roc, short_roc, wma_period,
        )?],
        Indicator::Aroon { period, .. } => {
            let a = indicators::aroon(highs, lows, period)?;
            vec![a.up, a.down]
        }
        Indicator::Ichimoku {
            conversion,
            base,
            span_b,
            lagging,
            displacement,
            ..
        } => {
            let ich = indicators::ichimoku(
                highs,
                lows,
                closes,
                conversion,
                base,
                span_b,
                lagging,
                displacement,
            )?;
            vec![
                ich.conversion_line,
                ich.base_line,
                ich.leading_span_a,
                ich.leading_span_b,
                // Slot `i` holds `close[i - lagging]`, so no slot reads a later close.
                (0..closes.len())
                    .map(|i| i.checked_sub(lagging).map(|k| closes[k]))
                    .collect(),
            ]
        }
        Indicator::ParabolicSar { step, max, .. } => {
            vec![indicators::parabolic_sar(highs, lows, closes, step, max)?]
        }
        Indicator::KeltnerChannels {
            period,
            atr_period,
            multiplier,
            ..
        } => {
            let kc =
                indicators::keltner_channels(highs, lows, closes, period, atr_period, multiplier)?;
            vec![kc.upper, kc.middle, kc.lower]
        }
        Indicator::TrueRange { .. } => vec![indicators::true_range(highs, lows, closes)?],
        Indicator::ChoppinessIndex { period, .. } => {
            vec![indicators::choppiness_index(highs, lows, closes, period)?]
        }
        Indicator::Vwap { .. } => vec![indicators::vwap(highs, lows, closes, volumes)?],
        Indicator::ChaikinOscillator { .. } => {
            vec![indicators::chaikin_oscillator(
                highs, lows, closes, volumes,
            )?]
        }
        Indicator::AccumulationDistribution { .. } => vec![indicators::accumulation_distribution(
            highs, lows, closes, volumes,
        )?],
        Indicator::BalanceOfPower { period, .. } => vec![indicators::balance_of_power(
            opens, highs, lows, closes, period,
        )?],
        Indicator::ElderRay { period, .. } => {
            let er = indicators::elder_ray(highs, lows, closes, period)?;
            vec![er.bull_power, er.bear_power]
        }
        Indicator::PivotPoints { .. } => {
            pivot_series(&indicators::pivot_points(highs, lows, closes)?)
        }
        Indicator::FibonacciPivotPoints { .. } => {
            pivot_series(&indicators::fibonacci_pivot_points(highs, lows, closes)?)
        }
        Indicator::HeikinAshi { .. } => {
            let ha = indicators::heikin_ashi_raw(opens, highs, lows, closes)?;
            [ha.open, ha.high, ha.low, ha.close]
                .into_iter()
                .map(|v| v.into_iter().map(Some).collect())
                .collect()
        }
        Indicator::ZigZag { deviation_rate, .. } => {
            // A pivot is only known at the bar whose reversal confirms it, so
            // it lands there; writing it at the pivot bar would let a
            // strategy trade on a swing before price had turned.
            let pivots = indicators::zigzag_confirmations(highs, lows, deviation_rate)?;
            let mut series = vec![None; closes.len()];
            for (pivot, confirmed_at) in &pivots {
                if let Some(slot) = series.get_mut(*confirmed_at) {
                    *slot = Some(pivot.price);
                }
            }
            vec![series]
        }
        Indicator::FibonacciRetracement { period, .. } => {
            let levels = indicators::fibonacci_retracement(highs, lows, period)?;
            let column = |pick: fn(&indicators::FibonacciLevels) -> f64| -> Series {
                levels.iter().map(|o| o.as_ref().map(pick)).collect()
            };
            vec![
                column(|l| l.swing_high),
                column(|l| l.swing_low),
                column(|l| l.level_23_6),
                column(|l| l.level_38_2),
                column(|l| l.level_50),
                column(|l| l.level_61_8),
                column(|l| l.level_78_6),
            ]
        }
        _ => {
            return Err(indicators::IndicatorError::InvalidParameter {
                param: "indicator".to_string(),
                reason: format!("unsupported {indicator:?}"),
            }
            .into());
        }
    };
    Ok(out)
}

/// Flatten a [`indicators::PivotPoints`] series into the series
/// `pivot, r1, r2, r3, s1, s2, s3` for the backtesting DSL, which only
/// operates on flat `Vec<Option<f64>>` time series.
fn pivot_series(pv: &[Option<indicators::PivotPoints>]) -> Vec<Series> {
    let column = |pick: fn(&indicators::PivotPoints) -> f64| -> Series {
        pv.iter().map(|o| o.as_ref().map(pick)).collect()
    };
    vec![
        column(|p| p.pivot),
        column(|p| p.r1),
        column(|p| p.r2),
        column(|p| p.r3),
        column(|p| p.s1),
        column(|p| p.s2),
        column(|p| p.s3),
    ]
}

/// Pre-compute a set of indicators on the given candles.
///
/// Accepts the indicators returned by [`Condition::required_indicators`] and
/// returns a map from each series key ([`Indicator::keys`]) to the computed
/// `Vec<Option<f64>>`. An indicator requested twice is computed once.
///
/// When 4 or more indicators are requested, computation runs in parallel
/// using rayon's thread pool.
pub(crate) fn compute_for_candles(
    candles: &[Candle],
    required: Vec<Indicator>,
) -> Result<SeriesMap> {
    if required.is_empty() {
        return Ok(SeriesMap::default());
    }

    let mut unique: Vec<Indicator> = Vec::with_capacity(required.len());
    for indicator in required {
        if !unique.contains(&indicator) {
            unique.push(indicator);
        }
    }
    let required = unique;

    let use_hl = required.iter().any(needs_high_low);
    let use_vol = required.iter().any(needs_volumes);
    let use_open = required.iter().any(|i| {
        matches!(
            i,
            Indicator::BalanceOfPower { .. } | Indicator::HeikinAshi { .. }
        )
    });

    // Extract price series upfront (single pass each, cache-friendly).
    let closes: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let (highs, lows): (Vec<f64>, Vec<f64>) = if use_hl {
        candles.iter().map(|c| (c.high, c.low)).unzip()
    } else {
        (vec![], vec![])
    };
    let volumes: Vec<f64> = if use_vol {
        candles.iter().map(|c| c.volume).collect()
    } else {
        vec![]
    };
    let opens: Vec<f64> = if use_open {
        candles.iter().map(|c| c.open).collect()
    } else {
        vec![]
    };

    let compute = |ind: &Indicator| -> Result<Vec<(String, Series)>> {
        let series = compute_one(&closes, &highs, &lows, &volumes, &opens, ind)?;
        Ok(series
            .into_iter()
            .enumerate()
            .map(|(output, values)| (ind.key(output).unwrap_or_default(), values))
            .collect())
    };

    // Parallelise only when both the indicator count and candle count are large
    // enough that rayon task-dispatch overhead is outweighed by the savings.
    // Empirically: >=4 indicators AND >=1 000 candles.
    let groups: Result<Vec<Vec<(String, Series)>>> =
        if required.len() >= 4 && candles.len() >= 1_000 {
            use rayon::prelude::*;
            required.par_iter().map(compute).collect()
        } else {
            required.iter().map(compute).collect()
        };

    Ok(groups?.into_iter().flatten().collect())
}

/// Warmup that covers the strategy's higher-timeframe series, counted like
/// [`Strategy::warmup_period`]: one past the last of their first defined bars,
/// so the first bar the strategy sees has every one of them. A strategy's own
/// warmup can't know it, since an HTF series spans a number of base bars that
/// depends on the candles. A series never defined is left out.
pub(crate) fn htf_warmup<S: Strategy>(strategy: &S, indicators: &SeriesMap) -> usize {
    let custom = strategy
        .custom_indicators()
        .into_iter()
        .filter(|series| series.scope().is_some())
        .map(|series| series.key().to_string());
    strategy
        .htf_requirements()
        .into_iter()
        .map(|spec| spec.htf_key)
        .chain(custom)
        .filter_map(|key| indicators.get(&key))
        .filter_map(|series| series.iter().position(Option::is_some))
        .map(|first| first + 1)
        .max()
        .unwrap_or(0)
}

/// Pre-compute every series the strategy reads: built-in indicators, stretched
/// HTF arrays, then custom series.
///
/// Built-ins run first on their own path, so a strategy with no custom series
/// returns before touching anything custom.
pub(crate) fn precompute<S: Strategy>(candles: &[Candle], strategy: &S) -> Result<SeriesMap> {
    let (scoped, base): (Vec<_>, Vec<_>) = strategy
        .custom_indicators()
        .into_iter()
        .partition(|spec| spec.scope().is_some());
    let mut required = strategy.required_indicators();
    required.extend(base.iter().flat_map(CustomSeries::required_indicators));
    let mut computed = compute_for_candles(candles, required)?;
    computed.extend(compute_htf_indicators(
        candles,
        strategy.htf_requirements(),
        &scoped,
    )?);
    if !base.is_empty() {
        compute_custom(candles, &mut computed, &base)?;
    }
    let mut missing = None;
    strategy.series_keys(&mut |key| {
        if missing.is_none() && !computed.contains_key(key) {
            missing = Some(key.to_string());
        }
    });
    if let Some(key) = missing {
        let mut available: Vec<&str> = computed.keys().map(String::as_str).collect();
        available.sort_unstable();
        return Err(BacktestError::invalid_param(
            "series key",
            format!(
                "'{key}' is not produced by any required indicator or custom series; available: {}",
                available.join(", ")
            ),
        ));
    }
    Ok(computed)
}

/// Compute the indicators and custom series of one HTF candle series, keyed
/// by the names the inner conditions read.
pub(crate) fn compute_htf_map(
    htf_candles: &[Candle],
    specs: &[HtfIndicatorSpec],
    customs: &[CustomSeries],
) -> Result<SeriesMap> {
    let required: Vec<Indicator> = specs.iter().map(|spec| spec.indicator.clone()).collect();

    let mut computed = compute_for_candles(htf_candles, required)?;
    compute_custom(htf_candles, &mut computed, customs)?;
    Ok(computed)
}

/// Pre-compute stretched HTF indicator arrays for all `HtfCondition`s in the strategy.
///
/// For each unique `(interval, utc_offset_secs)` pair:
/// - Resample the full candle history to the HTF interval
/// - Compute required indicators and custom series on the resampled candles
/// - Build a mapping from base timeframe to HTF indices
/// - Stretch each HTF value to base timeframe length
/// - Store the stretched array in the result map under the `htf_key`
fn compute_htf_indicators(
    candles: &[Candle],
    specs: Vec<HtfIndicatorSpec>,
    customs: &[CustomSeries],
) -> Result<SeriesMap> {
    if specs.is_empty() && customs.is_empty() {
        return Ok(SeriesMap::default());
    }

    // Group by (interval, utc_offset_secs): one resample per unique pair.
    type Group = (Vec<HtfIndicatorSpec>, Vec<CustomSeries>);
    let mut by_interval: HashMap<(Interval, i64), Group> = HashMap::new();
    for spec in specs {
        by_interval
            .entry((spec.interval, spec.utc_offset_secs))
            .or_default()
            .0
            .push(spec);
    }
    for spec in customs {
        if let Some(scope) = spec.scope() {
            by_interval
                .entry((scope.interval, scope.utc_offset_secs))
                .or_default()
                .1
                .push(spec.clone());
        }
    }

    let mut result = SeriesMap::default();
    for ((interval, utc_offset_secs), (specs, customs)) in by_interval {
        let htf_candles = resample(candles, interval, utc_offset_secs);
        if htf_candles.is_empty() {
            continue;
        }

        let htf_values = compute_htf_map(&htf_candles, &specs, &customs)?;
        let mapping = base_to_htf_index(candles, &htf_candles);
        let stretch = |htf_vec: &[Option<f64>]| -> Vec<Option<f64>> {
            mapping
                .iter()
                .map(|htf_idx| htf_idx.and_then(|i| htf_vec.get(i).copied().flatten()))
                .collect()
        };

        for spec in &specs {
            if let Some(htf_vec) = htf_values.get(&spec.base_key) {
                result.insert(spec.htf_key.clone(), stretch(htf_vec));
            }
        }
        for spec in &customs {
            if let Some(htf_vec) = htf_values.get(spec.map_key()) {
                result.insert(spec.key().to_string(), stretch(htf_vec));
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::fixtures::make_candles;
    use crate::refs::{IndicatorRef, IndicatorRefExt, aliased};
    use crate::strategy::{StrategyBuilder, StrategyContext};

    #[test]
    fn a_zigzag_pivot_appears_only_at_the_bar_that_confirms_it() {
        // Bar 2's high (110 * 1.01) is confirmed when bar 4's low falls 5%
        // below it.
        let candles = make_candles(&[100.0, 104.0, 110.0, 108.0, 103.0, 101.0]);
        let map = compute_for_candles(&candles, vec![Indicator::zigzag(0.05)]).unwrap();
        let series = &map["zigzag_0.05"];
        assert_eq!(series[2], None, "the pivot is not known at its own bar");
        assert!((series[4].unwrap() - 111.1).abs() < 1e-9, "{series:?}");
        assert_eq!(series.iter().flatten().count(), 1);
    }

    #[test]
    fn differently_parameterized_fibonacci_retracements_coexist() {
        let candles = make_candles(
            &(0..300)
                .map(|i| 100.0 + (i % 17) as f64)
                .collect::<Vec<f64>>(),
        );

        let map = compute_for_candles(
            &candles,
            vec![
                Indicator::fibonacci_retracement(20),
                Indicator::fibonacci_retracement(50),
            ],
        )
        .unwrap();

        assert_eq!(map.len(), 14);
        assert_ne!(
            map["fibonacci_retracement_swing_high_20"],
            map["fibonacci_retracement_swing_high_50"]
        );
        assert_ne!(
            map["fibonacci_retracement_level_50_20"],
            map["fibonacci_retracement_level_50_50"]
        );
    }

    #[test]
    fn duplicate_indicator_requests_produce_identical_map() {
        let prices: Vec<f64> = (0..500)
            .map(|i| 100.0 + (i as f64 * 0.1).sin() * 5.0)
            .collect();
        let candles = make_candles(&prices);

        let bands = Indicator::bollinger_bands(20, 2.0);
        let one = compute_for_candles(&candles, vec![bands.clone()]).unwrap();
        let two = compute_for_candles(&candles, vec![bands.clone(), bands]).unwrap();

        for (k, v) in &one {
            assert_eq!(two.get(k), Some(v), "key {k} changed when requested twice");
        }
    }

    #[test]
    fn warmup_bars_is_one_past_the_first_defined_output() {
        let n = 400;
        let closes: Vec<f64> = (0..n)
            .map(|i| 100.0 + (i as f64 * 0.21).sin() * 8.0 + (i as f64 * 0.05).cos() * 3.0)
            .collect();
        let opens: Vec<f64> = std::iter::once(closes[0])
            .chain(closes[..n - 1].iter().copied())
            .collect();
        let highs: Vec<f64> = (0..n)
            .map(|i| opens[i].max(closes[i]) + 0.5 + (i % 3) as f64 * 0.2)
            .collect();
        let lows: Vec<f64> = (0..n)
            .map(|i| opens[i].min(closes[i]) - 0.5 - (i % 4) as f64 * 0.15)
            .collect();
        let volumes: Vec<f64> = (0..n).map(|i| 1_000.0 + (i % 7) as f64 * 150.0).collect();

        let table = [
            Indicator::sma(20),
            Indicator::ema(20),
            Indicator::rsi(14),
            Indicator::macd(12, 26, 9),
            Indicator::bollinger_bands(20, 2.0),
            Indicator::atr(14),
            Indicator::obv(),
            Indicator::vwap(),
            Indicator::wma(20),
            Indicator::dema(20),
            Indicator::tema(20),
            Indicator::hma(20),
            Indicator::vwma(20),
            Indicator::alma(9, 0.85, 6.0),
            Indicator::mcginley_dynamic(20),
            Indicator::stochastic(14, 3, 3),
            Indicator::stochastic(5, 1, 1),
            Indicator::stochastic_rsi(14, 14, 3, 3),
            Indicator::stochastic_rsi(14, 14, 1, 1),
            Indicator::cci(20),
            Indicator::williams_r(14),
            Indicator::roc(12),
            Indicator::momentum(10),
            Indicator::cmo(14),
            Indicator::awesome_oscillator(5, 34),
            Indicator::coppock_curve(14, 11, 10),
            Indicator::adx(14),
            Indicator::aroon(25),
            Indicator::supertrend(10, 3.0),
            Indicator::ichimoku(9, 26, 52, 26, 26),
            Indicator::parabolic_sar(0.02, 0.2),
            Indicator::elder_ray(13),
            Indicator::keltner_channels(20, 10, 2.0),
            Indicator::donchian_channels(20),
            Indicator::true_range(),
            Indicator::choppiness_index(14),
            Indicator::mfi(14),
            Indicator::cmf(20),
            Indicator::chaikin_oscillator(),
            Indicator::accumulation_distribution(),
            Indicator::balance_of_power(None),
            Indicator::balance_of_power(Some(14)),
            Indicator::pivot_points(),
            Indicator::fibonacci_pivot_points(),
            Indicator::heikin_ashi(),
            Indicator::fibonacci_retracement(50),
        ];

        let wrong: Vec<_> = table
            .into_iter()
            .filter_map(|indicator| {
                let outputs =
                    compute_one(&closes, &highs, &lows, &volumes, &opens, &indicator).unwrap();
                let first_defined = outputs
                    .iter()
                    .map(|series| series.iter().position(Option::is_some).unwrap())
                    .max()
                    .unwrap();
                (indicator.warmup_bars() != first_defined + 1).then(|| {
                    format!(
                        "{indicator:?}: warmup_bars {} but first output at bar {}",
                        indicator.warmup_bars(),
                        first_defined + 1
                    )
                })
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[derive(Clone)]
    struct MyMa;

    impl IndicatorRef for MyMa {
        fn key(&self) -> &str {
            "my_ma"
        }
        fn required_indicators(&self) -> Vec<Indicator> {
            vec![Indicator::sma(20)]
        }
        fn value(&self, ctx: &StrategyContext) -> Option<f64> {
            ctx.indicator("my_ma")
        }
        fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
            ctx.indicator_prev("my_ma")
        }
    }

    fn rising() -> Vec<Candle> {
        make_candles(&(0..60).map(|i| 100.0 + i as f64).collect::<Vec<f64>>())
    }

    #[test]
    fn a_ref_key_no_indicator_produces_fails_the_run() {
        let strategy = StrategyBuilder::new("misnamed")
            .entry(MyMa.above(0.0))
            .exit(MyMa.below(0.0))
            .build();

        let err = precompute(&rising(), &strategy).unwrap_err().to_string();

        assert!(err.contains("'my_ma'"), "{err}");
        assert!(err.contains("sma_20"), "{err}");
    }

    #[test]
    fn an_aliased_ref_resolves_under_its_own_key() {
        let strategy = StrategyBuilder::new("aliased")
            .entry(aliased("my_ma", Indicator::sma(20)).above(0.0))
            .exit(aliased("my_ma", Indicator::sma(20)).below(0.0))
            .build();

        let map = precompute(&rising(), &strategy).unwrap();

        assert_eq!(map["custom:my_ma"], map["sma_20"]);
    }
}
