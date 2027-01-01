#[cfg(feature = "indicators")]
use super::BatchIndicatorsResponse;
use super::Tickers;
#[cfg(feature = "backtesting")]
use crate::backtesting;
use crate::constants::{Interval, TimeRange};
#[cfg(feature = "indicators")]
use crate::error::Result;
#[cfg(any(feature = "backtesting", feature = "indicators"))]
use crate::indicators;
#[cfg(feature = "indicators")]
use std::sync::Arc;

/// A portfolio backtest over multiple symbols, from [`Tickers::backtest`].
#[cfg(feature = "backtesting")]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct BatchBacktestResponse {
    /// The portfolio run over every symbol whose chart was fetched
    pub result: backtesting::portfolio::PortfolioResult,
    /// Symbols left out of the run because their chart failed to fetch, in input order
    pub errors: crate::tickers::SymbolMap<crate::tickers::SymbolError>,
}

impl Tickers {
    /// Batch calculate all technical indicators for all symbols
    ///
    /// Calculates complete indicator summaries for all symbols from their chart data.
    /// Indicators are cached per (symbol, interval, range) tuple.
    ///
    /// # Arguments
    ///
    /// * `interval` - The time interval for each candle
    /// * `range` - The time range to fetch data for
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Tickers, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["AAPL", "MSFT"]).await?;
    /// let indicators = tickers.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;
    ///
    /// for (symbol, ind) in &indicators.indicators {
    ///     println!("{}: RSI(14) = {:?}, SMA(20) = {:?}", symbol, ind.rsi_14, ind.sma_20);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "indicators")]
    pub async fn indicators(
        &self,
        interval: Interval,
        range: TimeRange,
    ) -> Result<BatchIndicatorsResponse> {
        let cache_key_for = |symbol: &Arc<str>| (symbol.clone(), interval, range);

        // Fast path: check if all symbols are cached
        {
            let cache = self.indicators_cache.read().await;
            if self.all_cached(&cache, self.symbols.iter().map(&cache_key_for)) {
                let mut response = BatchIndicatorsResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(&cache_key_for(symbol)) {
                        response
                            .indicators
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        // Slow path: acquire fetch guard to prevent duplicate concurrent calculations
        let fetch_guard = Self::get_fetch_guard(&self.indicators_fetch, (interval, range)).await;
        let _guard = fetch_guard.lock().await;

        // Double-check: another task may have computed while we waited
        {
            let cache = self.indicators_cache.read().await;
            if self.all_cached(&cache, self.symbols.iter().map(&cache_key_for)) {
                let mut response = BatchIndicatorsResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(&cache_key_for(symbol)) {
                        response
                            .indicators
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        // Fetch charts first (which may already be cached, has its own deduplication)
        let charts_response = self.charts(interval, range).await?;

        let mut response = BatchIndicatorsResponse::with_capacity(self.symbols.len());

        // Calculate all indicators first (no lock held)
        let mut calculated_indicators: Vec<(String, indicators::IndicatorsSummary)> = Vec::new();

        for (symbol, chart) in &charts_response.charts {
            let indicators = indicators::summary::calculate_indicators(&chart.candles);
            calculated_indicators.push((symbol.to_string(), indicators));
        }

        // Now acquire write lock briefly for batch cache insertion
        if self.cache_mode.enabled() {
            let mut cache = self.indicators_cache.write().await;
            for (symbol, indicators) in &calculated_indicators {
                let key: Arc<str> = symbol.as_str().into();
                self.cache_insert(&mut cache, cache_key_for(&key), indicators.clone());
            }
        }

        // Populate response (no lock needed)
        for (symbol, indicators) in calculated_indicators {
            response.indicators.push(symbol, indicators);
        }

        // Add errors from chart fetch
        for (symbol, error) in &charts_response.errors {
            response.errors.push(symbol.to_string(), error.clone());
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    // ========================================================================
    // Portfolio Backtesting
    // ========================================================================

    /// Run a multi-symbol portfolio backtest across all tracked symbols.
    ///
    /// Fetches charts and dividends for each symbol concurrently, then runs
    /// the portfolio engine with the given strategy factory. Capital is shared
    /// across all symbols according to the [`PortfolioConfig`] allocation rules.
    /// A symbol whose chart fails to fetch is left out of the run and reported
    /// in [`BatchBacktestResponse::errors`].
    ///
    /// With `config` as `None`, each symbol's metrics and short borrow fee
    /// annualise `interval` on the calendar of the instrument type its chart's
    /// provider reports: 365 days of 24 hours for crypto, 260 for currency
    /// pairs, 252 days of 23 hours for futures and commodities, else 252 days
    /// of 6.5 hours, also when it reports none (FMP and Alpha Vantage). Portfolio
    /// metrics and margin interest step through the union of every symbol's
    /// bars: on one shared calendar they use it, and across calendars they use
    /// the rate of that union over its calendar span (about 626 a year for
    /// daily stocks with daily crypto), or the densest calendar over a span
    /// under four weeks. An explicit config's
    /// `bars_per_year` is used as given for every symbol.
    ///
    /// `factory` is called once per symbol to produce an independent strategy
    /// instance:
    ///
    /// ```no_run
    /// use finance_query::{Tickers, Interval, TimeRange};
    /// use finance_query::backtesting::{SmaCrossover, BacktestConfig};
    /// use finance_query::backtesting::portfolio::{PortfolioConfig, AllocationMode};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["AAPL", "MSFT", "NVDA"]).await?;
    ///
    /// let config = PortfolioConfig::new(BacktestConfig::default())
    ///     .max_total_positions(2)
    ///     .allocation(AllocationMode::EqualWeight);
    ///
    /// let response = tickers.backtest(
    ///     Interval::OneDay,
    ///     TimeRange::TwoYears,
    ///     Some(config),
    ///     |_sym| SmaCrossover::new(10, 50),
    /// ).await?;
    ///
    /// let metrics = &response.result.portfolio_metrics;
    /// println!("Portfolio return: {:.2}%", metrics.total_return * 100.0);
    /// for (symbol, error) in &response.errors {
    ///     println!("{symbol} skipped: {error}");
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// [`PortfolioConfig`]: backtesting::portfolio::PortfolioConfig
    #[cfg(feature = "backtesting")]
    pub async fn backtest<S, F>(
        &self,
        interval: Interval,
        range: TimeRange,
        config: Option<backtesting::portfolio::PortfolioConfig>,
        factory: F,
    ) -> backtesting::Result<BatchBacktestResponse>
    where
        S: backtesting::Strategy,
        F: Fn(&str) -> S,
    {
        use crate::backtesting::portfolio::{PortfolioEngine, SymbolData};

        if let Some(config) = &config {
            config.validate(self.symbols.len())?;
        }

        // Charts and dividends hit disjoint caches and disjoint capabilities
        // (CHART vs CORPORATE), so neither warms the other.
        let (charts, (dividends_map, dividend_failures)) = tokio::join!(
            self.charts(interval, range),
            self.dividends_with_failures(range)
        );
        let charts = charts.map_err(backtesting::BacktestError::chart)?;
        let own_calendars = config.is_none();
        let config = match config {
            Some(config) => config,
            None => backtesting::portfolio::PortfolioConfig::new(
                backtesting::BacktestConfig::builder()
                    .bars_per_year(portfolio_bars_per_year(
                        &charts.charts.values().collect::<Vec<_>>(),
                        interval,
                    ))
                    .build()?,
            ),
        };
        // Assemble SymbolData slices: skip symbols with no chart data
        let symbol_data: Vec<SymbolData> = self
            .symbols
            .iter()
            .filter_map(|sym| {
                charts.charts.get(sym.as_ref()).map(|chart| {
                    let divs = dividends_map.get(sym.as_ref()).cloned().unwrap_or_default();
                    let data =
                        SymbolData::new(sym.as_ref(), chart.candles.clone()).with_dividends(divs);
                    if own_calendars {
                        data.with_bars_per_year(chart.meta.bars_per_year(interval))
                    } else {
                        data
                    }
                })
            })
            .collect();

        let engine = PortfolioEngine::new(config);
        let mut result = engine.run(&symbol_data, factory)?;
        for (symbol, error) in dividend_failures {
            if let Some(symbol) = result.symbols.get_mut(symbol.as_ref()) {
                symbol.diagnostics.push(format!(
                    "dividend fetch failed, dividend income omitted: {error}"
                ));
            }
        }
        Ok(BatchBacktestResponse {
            result,
            errors: charts.errors,
        })
    }
}

/// Bars a year on the portfolio's timeline, the union of every symbol's bars.
///
/// Symbols whose bars all fall on one symbol's keep the densest calendar.
/// Otherwise their bars interleave (sessions opening at 14:30 UTC between
/// crypto days at midnight), so the rate is measured from the timeline, falling
/// back to the densest calendar over too short a span. Symbols on one calendar
/// count as interleaved (New York and Tokyo sessions) only when the timeline is
/// over a quarter longer than the longest chart, so a last bar stamped at its
/// own trade time or a day one symbol missed keeps the calendar rate.
#[cfg(feature = "backtesting")]
fn portfolio_bars_per_year(charts: &[&crate::Chart], interval: Interval) -> f64 {
    const MIN_SPAN_SECS: i64 = 28 * 86_400;
    const SECS_PER_YEAR: f64 = 365.25 * 86_400.0;

    let calendars: Vec<f64> = charts
        .iter()
        .map(|chart| chart.meta.bars_per_year(interval))
        .collect();
    let Some(calendar) = calendars.iter().copied().reduce(f64::max) else {
        return interval.bars_per_year();
    };
    let longest = charts
        .iter()
        .map(|chart| chart.candles.len())
        .max()
        .unwrap_or(0);
    let interleaved = if calendars.iter().all(|&bars| bars == calendar) {
        longest + longest / 4
    } else {
        longest
    };
    let timeline: std::collections::BTreeSet<i64> = charts
        .iter()
        .flat_map(|chart| chart.candles.iter().map(|candle| candle.timestamp))
        .collect();
    match (timeline.first(), timeline.last()) {
        (Some(&first), Some(&last))
            if timeline.len() > interleaved && last - first >= MIN_SPAN_SECS =>
        {
            (timeline.len() - 1) as f64 / ((last - first) as f64 / SECS_PER_YEAR)
        }
        _ => calendar,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "backtesting")]
    fn daily_chart(symbol: &str, first: i64, days: i64) -> crate::Chart {
        crate::init!(crate::Chart {
            symbol: symbol.to_string(),
            candles: (0..days)
                .map(|day| crate::init!(crate::Candle {
                    timestamp: first + day * 86_400,
                    ..Default::default()
                }))
                .collect(),
            ..Default::default()
        })
    }

    #[test]
    #[cfg(feature = "backtesting")]
    fn sessions_interleaving_on_one_calendar_count_both() {
        let new_york = daily_chart("NY", 1_767_277_800, 60);
        let tokyo = daily_chart("TK", 1_767_225_600, 60);
        let same_bars = daily_chart("NY2", 1_767_277_800, 60);
        let calendar = new_york.meta.bars_per_year(Interval::OneDay);

        let interleaved = portfolio_bars_per_year(&[&new_york, &tokyo], Interval::OneDay);
        let shared = portfolio_bars_per_year(&[&new_york, &same_bars], Interval::OneDay);

        assert!(interleaved > 1.5 * calendar, "{interleaved} vs {calendar}");
        assert_eq!(shared, calendar);
    }

    #[test]
    #[cfg(feature = "backtesting")]
    fn a_live_last_bar_keeps_the_calendar_rate() {
        let weekdays: Vec<i64> = (0..60)
            .map(|day| 1_767_277_800 + day * 86_400)
            .filter(|ts| (ts / 86_400 + 3) % 7 < 5)
            .collect();
        let chart = |symbol: &str, last_shift: i64| {
            let mut stamps = weekdays.clone();
            *stamps.last_mut().unwrap() += last_shift;
            crate::init!(crate::Chart {
                symbol: symbol.to_string(),
                candles: stamps
                    .into_iter()
                    .map(|timestamp| crate::init!(crate::Candle {
                        timestamp,
                        ..Default::default()
                    }))
                    .collect(),
                ..Default::default()
            })
        };
        let first = chart("A", 0);
        let second = chart("B", 7);
        let calendar = first.meta.bars_per_year(Interval::OneDay);

        assert_eq!(
            portfolio_bars_per_year(&[&first, &second], Interval::OneDay),
            calendar
        );
    }

    #[tokio::test]
    #[cfg(feature = "backtesting")]
    async fn backtest_reports_symbols_whose_chart_failed() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL", "BAD"])
            .with_provider_set(provider_set(CountingProvider::failing_chart("BAD")))
            .build()
            .await
            .unwrap();

        let response = tickers
            .backtest(Interval::OneDay, TimeRange::OneYear, None, |_| {
                backtesting::SmaCrossover::new(2, 3)
            })
            .await
            .unwrap();

        assert!(response.result.symbols.contains_key("AAPL"));
        assert!(!response.result.symbols.contains_key("BAD"));
        let error = &response.errors["BAD"];
        assert!(error.message.contains("chart upstream failed"), "{error}");
    }

    #[tokio::test]
    #[cfg(feature = "backtesting")]
    async fn backtest_flags_only_the_symbol_whose_dividends_failed() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL", "BAD"])
            .with_provider_set(provider_set(CountingProvider::failing_events("BAD")))
            .build()
            .await
            .unwrap();

        let response = tickers
            .backtest(Interval::OneDay, TimeRange::OneYear, None, |_| {
                backtesting::SmaCrossover::new(2, 3)
            })
            .await
            .unwrap();

        let flagged = |symbol: &str| {
            response.result.symbols[symbol]
                .diagnostics
                .iter()
                .any(|d| d.contains("dividend fetch failed"))
        };
        assert!(flagged("BAD"));
        assert!(!flagged("AAPL"));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    #[cfg(feature = "indicators")]
    async fn test_tickers_indicators() {
        let tickers = Tickers::new(["AAPL", "MSFT"]).await.unwrap();
        let result = tickers
            .indicators(Interval::OneDay, TimeRange::ThreeMonths)
            .await
            .unwrap();

        assert!(result.success_count() > 0);

        // Verify indicators structure
        for ind in result.indicators.values() {
            // Check that at least some indicators are present
            assert!(ind.rsi_14.is_some() || ind.sma_20.is_some());
        }
    }
}
