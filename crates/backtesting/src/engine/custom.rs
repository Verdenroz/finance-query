use std::collections::HashMap;

use crate::error::{BacktestError, Result};
use crate::indicator::SeriesSpec;
use finance_query_types::Candle;

/// Compute custom series in declared order and insert them into `computed`
/// under their map keys.
///
/// Specs list operands before the series derived from them, so declared order
/// is dependency order. The first spec for a key wins, unless the repeat is a
/// different kind of series.
pub(super) fn compute_custom(
    candles: &[Candle],
    computed: &mut HashMap<String, Vec<Option<f64>>>,
    specs: &[SeriesSpec],
) -> Result<()> {
    let mut seen: HashMap<&str, bool> = HashMap::with_capacity(specs.len());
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
        if computed.contains_key(key) {
            return Err(BacktestError::invalid_param(
                key,
                "custom indicator key collides with a built-in indicator",
            ));
        }
        let mut values = spec.compute(candles, computed)?;
        if values.len() != candles.len() {
            return Err(BacktestError::invalid_param(
                key,
                format!(
                    "custom indicator returned {} values for {} candles",
                    values.len(),
                    candles.len()
                ),
            ));
        }
        for v in &mut values {
            *v = v.filter(|x| x.is_finite());
        }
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
    use crate::indicator::CustomIndicator;
    use crate::signal::Signal;
    use crate::strategy::{Strategy, StrategyContext};
    use finance_query_types::indicators::Indicator;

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

        fn compute(&self, _candles: &[Candle]) -> Result<Vec<Option<f64>>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.values.clone())
        }
    }

    struct Raw {
        builtins: Vec<(String, Indicator)>,
        customs: Vec<SeriesSpec>,
    }

    impl Raw {
        fn customs(customs: Vec<SeriesSpec>) -> Self {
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

        fn required_indicators(&self) -> Vec<(String, Indicator)> {
            self.builtins.clone()
        }

        fn custom_indicators(&self) -> Vec<SeriesSpec> {
            self.customs.clone()
        }

        fn on_candle(&self, ctx: &StrategyContext) -> Signal {
            match (ctx.indicator("flag"), ctx.has_position()) {
                (Some(f), false) if f > 0.0 => ctx.signal_long(),
                (Some(f), true) if f < 0.0 => ctx.signal_exit(),
                _ => Signal::hold(),
            }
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
        let spec = SeriesSpec::new(ind);
        let strategy = Raw::customs(vec![spec.clone(), spec]);

        let candles = candles(30);
        BacktestEngine::new(BacktestConfig::default())
            .run("TEST", &candles, strategy)
            .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn custom_key_colliding_with_builtin_errors() {
        let strategy = Raw {
            builtins: vec![("sma_5".to_string(), Indicator::Sma(5))],
            customs: vec![SeriesSpec::new(Fixed::new("sma_5", some(&[1.0; 30])))],
        };

        let err = precompute(&candles(30), &strategy).unwrap_err();

        assert!(err.to_string().contains("sma_5"), "{err}");
    }

    #[test]
    fn custom_wrong_length_errors() {
        let strategy = Raw::customs(vec![SeriesSpec::new(Fixed::new("flag", some(&[1.0; 5])))]);

        let err = precompute(&candles(30), &strategy).unwrap_err();

        assert!(err.to_string().contains("5 values for 30 candles"), "{err}");
    }

    #[test]
    fn custom_same_key_first_wins() {
        let strategy = Raw::customs(vec![
            SeriesSpec::new(Fixed::new("flag", some(&[1.0; 30]))),
            SeriesSpec::new(Fixed::new("flag", some(&[2.0; 30]))),
        ]);

        let map = precompute(&candles(30), &strategy).unwrap();

        assert_eq!(map["flag"], some(&[1.0; 30]));
    }

    #[test]
    fn custom_non_finite_becomes_none() {
        let mut values = some(&[1.0; 30]);
        values[3] = Some(f64::NAN);
        values[4] = Some(f64::INFINITY);
        values[5] = Some(f64::NEG_INFINITY);
        let strategy = Raw::customs(vec![SeriesSpec::new(Fixed::new("flag", values))]);

        let map = precompute(&candles(30), &strategy).unwrap();

        assert_eq!(
            &map["flag"][2..7],
            &[Some(1.0), None, None, None, Some(1.0)]
        );
    }

    #[test]
    fn raw_strategy_reads_custom_series_from_context() {
        let mut values = some(&[0.0; 30]);
        values[5] = Some(1.0);
        values[15] = Some(-1.0);
        let strategy = Raw::customs(vec![SeriesSpec::new(Fixed::new("flag", values))]);

        let result = BacktestEngine::new(BacktestConfig::default())
            .run("TEST", &candles(30), strategy)
            .unwrap();

        assert_eq!(result.trades.len(), 1);
        assert_eq!(result.trades[0].entry_timestamp, 6);
        assert_eq!(result.trades[0].exit_timestamp, 16);
    }
}
