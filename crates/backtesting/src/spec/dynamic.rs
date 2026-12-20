//! Boxed references and conditions: one evaluation type for every node of a
//! spec tree, so the builder is a table of existing constructors.

use std::sync::Arc;

use finance_query_types::indicators::Indicator;

use crate::condition::{Condition, HtfIndicatorSpec};
use crate::error::Result;
use crate::indicator::CustomSeries;
use crate::refs::IndicatorRef;
use crate::strategy::StrategyContext;

pub(crate) trait ErasedRef: Send + Sync {
    fn key(&self) -> &str;
    fn required_indicators(&self) -> Vec<Indicator>;
    fn custom_indicators(&self) -> Vec<CustomSeries>;
    fn series_keys(&self, visit: &mut dyn FnMut(&str));
    fn warmup_bars(&self) -> usize;
    fn value(&self, ctx: &StrategyContext) -> Option<f64>;
    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64>;
}

impl<R: IndicatorRef> ErasedRef for R {
    fn key(&self) -> &str {
        IndicatorRef::key(self)
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        IndicatorRef::required_indicators(self)
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        IndicatorRef::custom_indicators(self)
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        IndicatorRef::series_keys(self, visit);
    }

    fn warmup_bars(&self) -> usize {
        IndicatorRef::warmup_bars(self)
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        IndicatorRef::value(self, ctx)
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        IndicatorRef::prev_value(self, ctx)
    }
}

#[derive(Clone)]
pub(crate) struct DynRef(Arc<dyn ErasedRef>);

impl DynRef {
    pub(crate) fn new(inner: impl IndicatorRef) -> Self {
        Self(Arc::new(inner))
    }
}

impl IndicatorRef for DynRef {
    fn key(&self) -> &str {
        self.0.key()
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.0.required_indicators()
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        self.0.custom_indicators()
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.0.series_keys(visit);
    }

    fn warmup_bars(&self) -> usize {
        self.0.warmup_bars()
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        self.0.value(ctx)
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        self.0.prev_value(ctx)
    }
}

pub(crate) trait ErasedCondition: Send + Sync {
    fn evaluate(&self, ctx: &StrategyContext) -> bool;
    fn required_indicators(&self) -> Vec<Indicator>;
    fn htf_requirements(&self) -> Vec<HtfIndicatorSpec>;
    fn custom_indicators(&self) -> Vec<CustomSeries>;
    fn series_keys(&self, visit: &mut dyn FnMut(&str));
    fn tracks_position_extremes(&self) -> bool;
    fn validate(&self) -> Result<()>;
    fn warmup_bars(&self) -> usize;
    fn description(&self) -> String;
}

impl<C: Condition> ErasedCondition for C {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        Condition::evaluate(self, ctx)
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        Condition::required_indicators(self)
    }

    fn htf_requirements(&self) -> Vec<HtfIndicatorSpec> {
        Condition::htf_requirements(self)
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        Condition::custom_indicators(self)
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        Condition::series_keys(self, visit);
    }

    fn tracks_position_extremes(&self) -> bool {
        Condition::tracks_position_extremes(self)
    }

    fn validate(&self) -> Result<()> {
        Condition::validate(self)
    }

    fn warmup_bars(&self) -> usize {
        Condition::warmup_bars(self)
    }

    fn description(&self) -> String {
        Condition::description(self)
    }
}

#[derive(Clone)]
pub(crate) struct DynCondition(Arc<dyn ErasedCondition>);

impl DynCondition {
    pub(crate) fn new(inner: impl Condition) -> Self {
        Self(Arc::new(inner))
    }
}

impl Condition for DynCondition {
    fn evaluate(&self, ctx: &StrategyContext) -> bool {
        self.0.evaluate(ctx)
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        self.0.required_indicators()
    }

    fn htf_requirements(&self) -> Vec<HtfIndicatorSpec> {
        self.0.htf_requirements()
    }

    fn custom_indicators(&self) -> Vec<CustomSeries> {
        self.0.custom_indicators()
    }

    fn series_keys(&self, visit: &mut dyn FnMut(&str)) {
        self.0.series_keys(visit);
    }

    fn tracks_position_extremes(&self) -> bool {
        self.0.tracks_position_extremes()
    }

    fn validate(&self) -> Result<()> {
        self.0.validate()
    }

    fn warmup_bars(&self) -> usize {
        self.0.warmup_bars()
    }

    fn description(&self) -> String {
        self.0.description()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::condition::{ConditionBuilder, trailing_stop};
    use crate::config::BacktestConfig;
    use crate::engine::BacktestEngine;
    use crate::refs::*;
    use crate::spec::fixtures::{assert_same_trades, daily_candles};
    use crate::strategy::StrategyBuilder;
    use finance_query_types::constants::Interval;
    use finance_query_types::indicators::Indicator;
    use finance_query_types::indicators::{CustomIndicator, IndicatorInput, IndicatorOutput};

    #[derive(Clone)]
    struct Probe;

    impl IndicatorRef for Probe {
        fn key(&self) -> &str {
            "probe"
        }
        fn required_indicators(&self) -> Vec<Indicator> {
            vec![Indicator::sma(3)]
        }
        fn custom_indicators(&self) -> Vec<CustomSeries> {
            vec![CustomSeries::new(ProbeSeries)]
        }
        fn warmup_bars(&self) -> usize {
            777
        }
        fn value(&self, _: &StrategyContext) -> Option<f64> {
            Some(1.0)
        }
        fn prev_value(&self, _: &StrategyContext) -> Option<f64> {
            Some(0.0)
        }
    }

    struct ProbeSeries;

    impl CustomIndicator for ProbeSeries {
        fn key(&self) -> String {
            "probe_series".into()
        }
        fn compute(
            &self,
            input: &IndicatorInput<'_>,
        ) -> finance_query_types::indicators::Result<IndicatorOutput> {
            Ok(vec![None; input.candles().len()].into())
        }
    }

    #[test]
    fn dyn_ref_forwards_every_trait_method() {
        let dynamic = DynRef::new(Probe);
        assert_eq!(IndicatorRef::key(&dynamic), "probe");
        assert_eq!(IndicatorRef::required_indicators(&dynamic).len(), 1);
        assert_eq!(
            IndicatorRef::custom_indicators(&dynamic)[0].key(),
            "custom:probe_series"
        );
        assert_eq!(IndicatorRef::warmup_bars(&dynamic), 777);
    }

    #[test]
    fn dyn_condition_forwards_every_trait_method() {
        let dynamic = DynCondition::new(trailing_stop(0.1));
        assert!(Condition::tracks_position_extremes(&dynamic));
        assert_eq!(
            Condition::description(&dynamic),
            Condition::description(&trailing_stop(0.1))
        );
        let weekly = DynCondition::new(htf(Interval::OneWeek, DynRef::new(sma(5)).above(0.0)));
        assert_eq!(Condition::htf_requirements(&weekly).len(), 1);
        let custom = DynCondition::new(DynRef::new(Probe).above(0.0));
        assert_eq!(Condition::custom_indicators(&custom).len(), 1);
        assert_eq!(Condition::required_indicators(&custom).len(), 1);
    }

    fn all(conditions: Vec<DynCondition>) -> DynCondition {
        let builder = conditions
            .into_iter()
            .fold(ConditionBuilder::new(), ConditionBuilder::with_condition);
        DynCondition::new(builder.all())
    }

    #[test]
    fn dynamic_nodes_match_static_twin_with_lag_and_highest() {
        let candles = daily_candles(400);
        let engine = BacktestEngine::new(BacktestConfig::default());

        let twin = StrategyBuilder::new("twin")
            .entry(close().above(close().lag(1).highest(10)))
            .exit(close().below(sma(20).sub(atr(14).mul(1.5))))
            .build();

        let breakout = DynRef::new(DynRef::new(close()).lag(1)).highest(10);
        let floor = DynRef::new(sma(20)).sub(DynRef::new(atr(14)).mul(1.5));
        let dynamic = StrategyBuilder::new("dyn")
            .entry(DynCondition::new(
                DynRef::new(close()).above(DynRef::new(breakout)),
            ))
            .exit(DynCondition::new(
                DynRef::new(close()).below(DynRef::new(floor)),
            ))
            .build();

        assert_same_trades(
            &engine.run("T", &candles, twin).unwrap(),
            &engine.run("T", &candles, dynamic).unwrap(),
        );
    }

    #[test]
    fn dynamic_nodes_match_static_twin_with_htf() {
        let candles = daily_candles(400);
        let engine = BacktestEngine::new(BacktestConfig::default());

        let twin = StrategyBuilder::new("twin")
            .entry(
                close()
                    .above(sma(10))
                    .and(htf(Interval::OneWeek, ema(3).above(ema(8)))),
            )
            .exit(trailing_stop(0.05))
            .build();

        let weekly = DynCondition::new(htf(
            Interval::OneWeek,
            DynRef::new(ema(3)).above(DynRef::new(ema(8))),
        ));
        let trend = DynCondition::new(DynRef::new(close()).above(DynRef::new(sma(10))));
        let dynamic = StrategyBuilder::new("dyn")
            .entry(all(vec![trend, weekly]))
            .exit(DynCondition::new(trailing_stop(0.05)))
            .build();

        assert_same_trades(
            &engine.run("T", &candles, twin).unwrap(),
            &engine.run("T", &candles, dynamic).unwrap(),
        );
    }
}
