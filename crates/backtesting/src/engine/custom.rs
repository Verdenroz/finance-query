use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::error::{BacktestError, Result};
use crate::indicator::CustomSeries;
use finance_query_types::Candle;
use finance_query_types::indicators::IndicatorOutput;

type Series = Vec<Option<f64>>;

/// The validated series one indicator produced.
struct Computed {
    primary: Option<Series>,
    named: Vec<(String, Series)>,
}

impl Computed {
    fn new(output: IndicatorOutput, len: usize, key: &str) -> Result<Self> {
        let (primary, named) = output.into_parts();
        let mut computed = Self { primary, named };
        for values in computed
            .primary
            .iter_mut()
            .chain(computed.named.iter_mut().map(|(_, v)| v))
        {
            if values.len() != len {
                return Err(BacktestError::invalid_param(
                    key,
                    format!(
                        "custom indicator returned {} values for {len} candles",
                        values.len()
                    ),
                ));
            }
            for v in values {
                *v = v.filter(|x| x.is_finite());
            }
        }
        Ok(computed)
    }

    /// Moves the series out; each output is selected once, since specs
    /// sharing a map key are skipped before they get here.
    fn select(&mut self, spec: &CustomSeries) -> Result<Series> {
        let found = match spec.output_name() {
            Some(name) => self
                .named
                .iter()
                .position(|(n, _)| n == name)
                .map(|i| self.named.swap_remove(i).1),
            None => self.primary.take(),
        };
        found.ok_or_else(|| {
            BacktestError::invalid_param(
                spec.map_key(),
                match spec.output_name() {
                    Some(name) => format!("custom indicator has no output '{name}'"),
                    None => "custom indicator has named outputs only, pick one with output()"
                        .to_string(),
                },
            )
        })
    }
}

/// Compute custom series in declared order and insert them into `computed`
/// under their map keys.
///
/// Specs list operands before the series derived from them, so declared order
/// is dependency order. The first spec for a key wins, unless the repeat is a
/// different kind of series. Outputs of one indicator share a single
/// computation.
pub(super) fn compute_custom(
    candles: &[Candle],
    computed: &mut HashMap<String, Series>,
    specs: &[CustomSeries],
) -> Result<()> {
    let mut seen: HashMap<&str, bool> = HashMap::with_capacity(specs.len());
    let mut outputs: HashMap<&str, Computed> = HashMap::new();
    for spec in specs {
        let key = spec.map_key();
        if let Some(&derived) = seen.get(key) {
            if derived != spec.is_derived() {
                return Err(BacktestError::invalid_param(
                    key,
                    "two different custom series share this key",
                ));
            }
            continue;
        }
        seen.insert(key, spec.is_derived());
        let output = match outputs.entry(spec.id()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let output = spec.compute(candles, computed)?;
                entry.insert(Computed::new(output, candles.len(), key)?)
            }
        };
        let values = output.select(spec)?;
        computed.insert(key.to_string(), values);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::config::BacktestConfig;
    use crate::engine::{BacktestEngine, fixtures::make_candles, precompute};
    use crate::signal::Signal;
    use crate::strategy::{Strategy, StrategyContext};
    use finance_query_types::indicators::{self, CustomIndicator, Indicator, IndicatorInput};

    struct Fixed {
        key: &'static str,
        values: Vec<Option<f64>>,
        calls: Arc<AtomicUsize>,
    }

    impl Fixed {
        fn new(key: &'static str, values: Vec<Option<f64>>) -> Self {
            Self {
                key,
                values,
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl CustomIndicator for Fixed {
        fn key(&self) -> String {
            self.key.to_string()
        }

        fn compute(&self, _input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.values.clone().into())
        }
    }

    struct Raw {
        builtins: Vec<Indicator>,
        customs: Vec<CustomSeries>,
    }

    impl Raw {
        fn customs(customs: Vec<CustomSeries>) -> Self {
            Self {
                builtins: vec![],
                customs,
            }
        }
    }

    impl Strategy for Raw {
        fn name(&self) -> &str {
            "raw"
        }

        fn required_indicators(&self) -> Vec<Indicator> {
            self.builtins.clone()
        }

        fn custom_indicators(&self) -> Vec<CustomSeries> {
            self.customs.clone()
        }

        fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
            Ok(match (ctx.indicator("custom:flag"), ctx.has_position()) {
                (Some(f), false) if f > 0.0 => ctx.signal_long(),
                (Some(f), true) if f < 0.0 => ctx.signal_exit(),
                _ => Signal::hold(),
            })
        }
    }

    fn candles(n: usize) -> Vec<Candle> {
        make_candles(&(0..n).map(|i| 100.0 + i as f64).collect::<Vec<_>>())
    }

    fn some(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn custom_series_computed_once() {
        let calls = Arc::new(AtomicUsize::new(0));
        let ind = Fixed {
            calls: Arc::clone(&calls),
            ..Fixed::new("flag", some(&[1.0; 30]))
        };
        let spec = CustomSeries::new(ind);
        let strategy = Raw::customs(vec![spec.clone(), spec]);

        let candles = candles(30);
        BacktestEngine::new(BacktestConfig::default())
            .run("TEST", &candles, strategy)
            .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn custom_key_matching_builtin_key_keeps_both() {
        let strategy = Raw {
            builtins: vec![Indicator::sma(5)],
            customs: vec![CustomSeries::new(Fixed::new("sma_5", some(&[1.0; 30])))],
        };

        let map = precompute(&candles(30), &strategy).unwrap();

        assert_eq!(map["custom:sma_5"], some(&[1.0; 30]));
        assert_eq!(map["sma_5"][4], Some(102.0));
    }

    #[test]
    fn custom_wrong_length_errors() {
        let strategy = Raw::customs(vec![CustomSeries::new(Fixed::new("flag", some(&[1.0; 5])))]);

        let err = precompute(&candles(30), &strategy).unwrap_err();

        assert!(err.to_string().contains("5 values for 30 candles"), "{err}");
    }

    #[test]
    fn custom_same_key_first_wins() {
        let strategy = Raw::customs(vec![
            CustomSeries::new(Fixed::new("flag", some(&[1.0; 30]))),
            CustomSeries::new(Fixed::new("flag", some(&[2.0; 30]))),
        ]);

        let map = precompute(&candles(30), &strategy).unwrap();

        assert_eq!(map["custom:flag"], some(&[1.0; 30]));
    }

    #[test]
    fn custom_non_finite_becomes_none() {
        let mut values = some(&[1.0; 30]);
        values[3] = Some(f64::NAN);
        values[4] = Some(f64::INFINITY);
        values[5] = Some(f64::NEG_INFINITY);
        let strategy = Raw::customs(vec![CustomSeries::new(Fixed::new("flag", values))]);

        let map = precompute(&candles(30), &strategy).unwrap();

        assert_eq!(
            &map["custom:flag"][2..7],
            &[Some(1.0), None, None, None, Some(1.0)]
        );
    }

    #[test]
    fn raw_strategy_reads_custom_series_from_context() {
        let mut values = some(&[0.0; 30]);
        values[5] = Some(1.0);
        values[15] = Some(-1.0);
        let strategy = Raw::customs(vec![CustomSeries::new(Fixed::new("flag", values))]);

        let result = BacktestEngine::new(BacktestConfig::default())
            .run("TEST", &candles(30), strategy)
            .unwrap();

        assert_eq!(result.trades.len(), 1);
        assert_eq!(result.trades[0].entry_timestamp, 6);
        assert_eq!(result.trades[0].exit_timestamp, 16);
    }

    struct Bands;

    impl CustomIndicator for Bands {
        fn key(&self) -> String {
            "bands".to_string()
        }

        fn compute(&self, input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
            let n = input.candles().len();
            Ok(IndicatorOutput::multi([
                ("upper", vec![Some(2.0); n]),
                ("lower", vec![Some(1.0); n]),
            ]))
        }
    }

    #[test]
    fn named_outputs_are_stored_under_their_own_keys() {
        let strategy = Raw::customs(vec![
            CustomSeries::new(Bands).output("upper"),
            CustomSeries::new(Bands).output("lower"),
        ]);

        let map = precompute(&candles(30), &strategy).unwrap();

        assert_eq!(map["custom:bands:upper"], some(&[2.0; 30]));
        assert_eq!(map["custom:bands:lower"], some(&[1.0; 30]));
    }

    #[test]
    fn unknown_output_errors() {
        let strategy = Raw::customs(vec![CustomSeries::new(Bands).output("middle")]);

        let err = precompute(&candles(30), &strategy).unwrap_err();

        assert!(err.to_string().contains("no output 'middle'"), "{err}");
    }

    #[test]
    fn multi_output_without_a_pick_errors() {
        let strategy = Raw::customs(vec![CustomSeries::new(Bands)]);

        let err = precompute(&candles(30), &strategy).unwrap_err();

        assert!(err.to_string().contains("named outputs only"), "{err}");
    }

    #[test]
    fn indicator_reads_series_computed_before_it() {
        struct Doubled;
        impl CustomIndicator for Doubled {
            fn key(&self) -> String {
                "doubled".to_string()
            }

            fn compute(&self, input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
                let base = input.series("custom:flag").unwrap_or(&[]);
                Ok(base
                    .iter()
                    .map(|v| v.map(|x| x * 2.0))
                    .collect::<Vec<_>>()
                    .into())
            }
        }
        let strategy = Raw::customs(vec![
            CustomSeries::new(Fixed::new("flag", some(&[1.5; 30]))),
            CustomSeries::new(Doubled),
        ]);

        let map = precompute(&candles(30), &strategy).unwrap();

        assert_eq!(map["custom:doubled"], some(&[3.0; 30]));
    }
}
