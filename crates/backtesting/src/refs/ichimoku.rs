use crate::strategy::StrategyContext;
use finance_query_types::indicators::Indicator;

use super::IndicatorRef;

/// Ichimoku Cloud configuration.
#[derive(Debug, Clone, Copy)]
pub struct IchimokuConfig {
    conversion: usize,
    base: usize,
    span_b: usize,
    lagging: usize,
    displacement: usize,
}

impl IchimokuConfig {
    /// Get the Tenkan-sen (Conversion Line) reference.
    pub fn conversion_line(&self) -> IchimokuConversionRef {
        IchimokuConversionRef::new(
            self.conversion,
            self.base,
            self.span_b,
            self.lagging,
            self.displacement,
        )
    }

    /// Get the Kijun-sen (Base Line) reference.
    pub fn base_line(&self) -> IchimokuBaseRef {
        IchimokuBaseRef::new(
            self.conversion,
            self.base,
            self.span_b,
            self.lagging,
            self.displacement,
        )
    }

    /// Get the Senkou Span A (Leading Span A) reference.
    pub fn leading_span_a(&self) -> IchimokuLeadingARef {
        IchimokuLeadingARef::new(
            self.conversion,
            self.base,
            self.span_b,
            self.lagging,
            self.displacement,
        )
    }

    /// Get the Senkou Span B (Leading Span B) reference.
    pub fn leading_span_b(&self) -> IchimokuLeadingBRef {
        IchimokuLeadingBRef::new(
            self.conversion,
            self.base,
            self.span_b,
            self.lagging,
            self.displacement,
        )
    }

    /// Get the Chikou Span (Lagging Span) reference.
    pub fn lagging_span(&self) -> IchimokuLaggingRef {
        IchimokuLaggingRef::new(
            self.conversion,
            self.base,
            self.span_b,
            self.lagging,
            self.displacement,
        )
    }
}

/// Create an Ichimoku Cloud configuration.
///
/// `span_b` is the Senkou Span B period and `lagging` the Chikou Span
/// back-displacement. The conventional periods are (9, 26, 52, 26, 26).
#[inline]
pub fn ichimoku(
    conversion: usize,
    base: usize,
    span_b: usize,
    lagging: usize,
    displacement: usize,
) -> IchimokuConfig {
    IchimokuConfig {
        conversion,
        base,
        span_b,
        lagging,
        displacement,
    }
}

indicator_ref! {
    /// Ichimoku Conversion Line (Tenkan-sen) reference.
    IchimokuConversionRef(conversion: usize, base: usize, span_b: usize, lagging: usize, displacement: usize) = ichimoku[0];
}

indicator_ref! {
    /// Ichimoku Base Line (Kijun-sen) reference.
    IchimokuBaseRef(conversion: usize, base: usize, span_b: usize, lagging: usize, displacement: usize) = ichimoku[1];
}

indicator_ref! {
    /// Ichimoku Leading Span A (Senkou Span A) reference.
    IchimokuLeadingARef(conversion: usize, base: usize, span_b: usize, lagging: usize, displacement: usize) = ichimoku[2];
}

indicator_ref! {
    /// Ichimoku Leading Span B (Senkou Span B) reference.
    IchimokuLeadingBRef(conversion: usize, base: usize, span_b: usize, lagging: usize, displacement: usize) = ichimoku[3];
}

/// Chikou Span reference: the close from `lagging` bars ago.
///
/// This is the price level the chikou span is compared against at decision
/// time, not the plot-aligned span itself. The charting array is shifted
/// forward (slot `j` holds `close[j + lagging]`), so backtests store this
/// decision-time value under the lagging span key instead.
///
/// Reads base-timeframe candles directly, so inside an `htf()` wrapper it
/// still lags by base bars, not HTF bars.
#[derive(Debug, Clone)]
pub struct IchimokuLaggingRef {
    lagging: usize,
    key: String,
}

impl IchimokuLaggingRef {
    fn new(
        conversion: usize,
        base: usize,
        span_b: usize,
        lagging: usize,
        displacement: usize,
    ) -> Self {
        let key = Indicator::ichimoku(conversion, base, span_b, lagging, displacement)
            .key(4)
            .unwrap_or_default();
        Self { lagging, key }
    }

    /// The back-displacement in bars the reference was built with.
    pub fn lagging(&self) -> usize {
        self.lagging
    }
}

impl IndicatorRef for IchimokuLaggingRef {
    fn key(&self) -> &str {
        &self.key
    }

    fn required_indicators(&self) -> Vec<Indicator> {
        vec![] // computed directly from candle history, not the plot-aligned array
    }

    fn warmup_bars(&self) -> usize {
        self.lagging + 1
    }

    fn value(&self, ctx: &StrategyContext) -> Option<f64> {
        let idx = ctx.index.checked_sub(self.lagging)?;
        Some(ctx.candles[idx].close)
    }

    fn prev_value(&self, ctx: &StrategyContext) -> Option<f64> {
        let idx = ctx.index.checked_sub(self.lagging + 1)?;
        Some(ctx.candles[idx].close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BacktestConfig;
    use crate::engine::BacktestEngine;
    use crate::refs::{IndicatorRefExt, price};
    use crate::strategy::StrategyBuilder;
    use finance_query_types::Candle;
    use finance_query_types::indicators::SeriesMap;

    #[test]
    fn test_ichimoku_keys() {
        let ich = ichimoku(9, 26, 52, 26, 26);
        assert_eq!(
            ich.conversion_line().key(),
            "ichimoku_conversion_line_9_26_52_26_26"
        );
        assert_eq!(ich.base_line().key(), "ichimoku_base_line_9_26_52_26_26");
        assert_eq!(
            ich.leading_span_a().key(),
            "ichimoku_leading_span_a_9_26_52_26_26"
        );
        assert_eq!(
            ich.leading_span_b().key(),
            "ichimoku_leading_span_b_9_26_52_26_26"
        );
        assert_eq!(
            ich.lagging_span().key(),
            "ichimoku_lagging_span_9_26_52_26_26"
        );
    }

    fn flat_candles(closes: &[f64]) -> Vec<Candle> {
        closes
            .iter()
            .enumerate()
            .map(|(i, &c)| Candle::__new(i as i64 * 86_400, c, c, c, c, 1_000.0, Some(c), None))
            .collect()
    }

    #[test]
    fn lagging_span_key_matches_the_lagging_ref_on_every_bar() {
        use crate::signal::Signal;
        use crate::strategy::{Strategy, StrategyContext};
        use std::sync::{Arc, Mutex};

        struct Compare(Arc<Mutex<Vec<usize>>>);
        impl Strategy for Compare {
            fn name(&self) -> &str {
                "compare"
            }
            fn required_indicators(&self) -> Vec<Indicator> {
                vec![Indicator::ichimoku(9, 26, 52, 26, 26)]
            }
            fn on_candle(&self, ctx: &StrategyContext) -> crate::error::Result<Signal> {
                let raw = ctx.indicator("ichimoku_lagging_span_9_26_52_26_26");
                let lagging = ichimoku(9, 26, 52, 26, 26).lagging_span().value(ctx);
                if raw != lagging {
                    self.0.lock().unwrap().push(ctx.index);
                }
                Ok(Signal::hold())
            }
        }

        let closes: Vec<f64> = (0..120).map(|i| 100.0 + i as f64).collect();
        let mismatched = Arc::new(Mutex::new(Vec::new()));
        BacktestEngine::new(BacktestConfig::default())
            .run(
                "T",
                &flat_candles(&closes),
                Compare(Arc::clone(&mismatched)),
            )
            .unwrap();

        assert_eq!(*mismatched.lock().unwrap(), Vec::<usize>::new());
    }

    #[test]
    fn test_lagging_ref_reads_close_from_lagging_bars_ago() {
        let closes: Vec<f64> = (0..30).map(|i| i as f64).collect();
        let candles = flat_candles(&closes);
        let indicators = SeriesMap::default();
        let lagging_ref = ichimoku(9, 26, 52, 5, 26).lagging_span();

        let ctx_at = |index: usize| StrategyContext {
            candles: &candles,
            index,
            position: None,
            equity: 0.0,
            indicators: &indicators,
            slots: Default::default(),
            extremes: None,
            indicator_index: None,
        };

        assert_eq!(lagging_ref.value(&ctx_at(4)), None);
        assert_eq!(lagging_ref.value(&ctx_at(5)), Some(closes[0]));
        assert_eq!(lagging_ref.value(&ctx_at(10)), Some(closes[5]));
        assert_eq!(lagging_ref.prev_value(&ctx_at(5)), None);
        assert_eq!(lagging_ref.prev_value(&ctx_at(10)), Some(closes[4]));
    }

    #[test]
    fn builder_warmup_covers_the_lagging_span() {
        use crate::strategy::Strategy;
        let ich = ichimoku(9, 26, 52, 26, 26);
        let strategy = StrategyBuilder::new("Chikou")
            .entry(price().above(ich.lagging_span()))
            .exit(price().below(ich.lagging_span()))
            .build();
        assert!(
            strategy.warmup_period() >= 28,
            "{}",
            strategy.warmup_period()
        );
    }

    #[test]
    fn test_lagging_span_condition_signals_in_final_lagging_bars() {
        // Crossing lands in the last `lagging` bars, which the old
        // plot-aligned array always forced to None.
        let lagging = 5;
        let n = 40;
        let mut closes = vec![100.0; n];
        for (offset, close) in closes.iter_mut().enumerate().skip(36) {
            *close = 100.0 + (offset - 35) as f64 * 5.0;
        }
        let candles = flat_candles(&closes);

        let ich = ichimoku(9, 26, 52, lagging, 26);
        let strategy = StrategyBuilder::new("Chikou Cross")
            .entry(price().above(ich.lagging_span()))
            .exit(price().below(ich.lagging_span()))
            .warmup(lagging + 1)
            .build();

        let result = BacktestEngine::new(BacktestConfig::zero_cost())
            .run("TEST", &candles, strategy)
            .unwrap();

        let last_lagging_bars_start = (n - lagging) as i64 * 86_400;
        assert!(
            result
                .trades
                .iter()
                .any(|t| t.entry_timestamp >= last_lagging_bars_start)
        );
    }
}
