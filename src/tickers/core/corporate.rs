use super::{BatchCapitalGainsResponse, BatchDividendsResponse, BatchSplitsResponse, Tickers};
use crate::constants::TimeRange;
use crate::error::Result;
use crate::models::calendar::CalendarEvent;
use crate::models::chart::events::ChartEvents;
use crate::providers::Capability;
use crate::tickers::{SymbolError, SymbolMap};
use chrono::NaiveDate;
use finance_query_base::support::cache::filter_by_range;
use finance_query_base::support::common::dates::epoch_day_of;
use futures::stream::{self, StreamExt};
use std::collections::HashMap;
use std::sync::Arc;

fn events_error(failures: &HashMap<Arc<str>, SymbolError>, symbol: &Arc<str>) -> SymbolError {
    failures
        .get(symbol)
        .cloned()
        .unwrap_or_else(|| SymbolError::not_found("No events data available"))
}

/// Upcoming calendar events for multiple symbols.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct BatchCalendarResponse {
    /// Per-symbol events, keyed by symbol, each sorted by timestamp.
    pub events: SymbolMap<Vec<CalendarEvent>>,
    /// Market-wide economic releases in the window, sorted by timestamp.
    pub economic: Vec<CalendarEvent>,
    /// Symbols whose quote or options fetch failed, with the failure. Such a
    /// symbol keeps whichever events did load in `events`.
    pub errors: SymbolMap<SymbolError>,
    /// The economic release-dates failure when a retry may succeed (rate
    /// limit, timeout, server or network error). `economic` is then empty.
    /// `None` when no provider serves release dates or one refuses for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub economic_error: Option<SymbolError>,
}

impl BatchCalendarResponse {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            events: SymbolMap::with_capacity(capacity),
            economic: Vec::new(),
            errors: SymbolMap::new(),
            economic_error: None,
        }
    }

    fn in_symbol_order(mut self, symbols: &[Arc<str>]) -> Self {
        self.events.sort_by_symbols(symbols);
        self.errors.sort_by_symbols(symbols);
        self
    }

    /// Number of symbols with events fetched.
    pub fn success_count(&self) -> usize {
        self.events.len()
    }

    /// Number of failed symbols.
    pub fn error_count(&self) -> usize {
        self.errors.len()
    }

    /// Check if all symbols were successful.
    pub fn all_successful(&self) -> bool {
        self.errors.is_empty()
    }
}

impl Tickers {
    /// Batch fetch dividends for all symbols
    ///
    /// Returns dividend history for all symbols, filtered by the specified time range.
    /// Dividends are cached per symbol after the first chart fetch.
    ///
    /// # Arguments
    ///
    /// * `range` - Time range to filter dividends
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Tickers, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["AAPL", "MSFT"]).await?;
    /// let dividends = tickers.dividends(TimeRange::OneYear).await?;
    ///
    /// for (symbol, divs) in &dividends.dividends {
    ///     println!("{}: {} dividends", symbol, divs.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn dividends(&self, range: TimeRange) -> Result<BatchDividendsResponse> {
        let mut response = BatchDividendsResponse::with_capacity(self.symbols.len());

        let (events, failures) = self.load_events().await;

        for symbol in &self.symbols {
            if let Some(symbol_events) = events.get(symbol) {
                let all_dividends = symbol_events.to_dividends();
                let filtered = filter_by_range(all_dividends, range);
                response.dividends.push(symbol.to_string(), filtered);
            } else {
                response
                    .errors
                    .push(symbol.to_string(), events_error(&failures, symbol));
            }
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// Batch fetch stock splits for all symbols
    ///
    /// Returns stock split history for all symbols, filtered by the specified time range.
    /// Splits are cached per symbol after the first chart fetch.
    ///
    /// # Arguments
    ///
    /// * `range` - Time range to filter splits
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Tickers, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["NVDA", "TSLA"]).await?;
    /// let splits = tickers.splits(TimeRange::FiveYears).await?;
    ///
    /// for (symbol, sp) in &splits.splits {
    ///     for split in sp {
    ///         println!("{}: {}", symbol, split.ratio);
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn splits(&self, range: TimeRange) -> Result<BatchSplitsResponse> {
        let mut response = BatchSplitsResponse::with_capacity(self.symbols.len());

        let (events, failures) = self.load_events().await;

        for symbol in &self.symbols {
            if let Some(symbol_events) = events.get(symbol) {
                let all_splits = symbol_events.to_splits();
                let filtered = filter_by_range(all_splits, range);
                response.splits.push(symbol.to_string(), filtered);
            } else {
                response
                    .errors
                    .push(symbol.to_string(), events_error(&failures, symbol));
            }
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// Batch fetch capital gains for all symbols
    ///
    /// Returns capital gain distribution history for all symbols, filtered by the
    /// specified time range. This is primarily relevant for mutual funds and ETFs.
    /// Capital gains are cached per symbol after the first chart fetch.
    ///
    /// # Arguments
    ///
    /// * `range` - Time range to filter capital gains
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Tickers, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["VFIAX", "VTI"]).await?;
    /// let gains = tickers.capital_gains(TimeRange::TwoYears).await?;
    ///
    /// for (symbol, cg) in &gains.capital_gains {
    ///     println!("{}: {} distributions", symbol, cg.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn capital_gains(&self, range: TimeRange) -> Result<BatchCapitalGainsResponse> {
        let mut response = BatchCapitalGainsResponse::with_capacity(self.symbols.len());

        let (events, failures) = self.load_events().await;

        for symbol in &self.symbols {
            if let Some(symbol_events) = events.get(symbol) {
                let all_gains = symbol_events.to_capital_gains();
                let filtered = filter_by_range(all_gains, range);
                response.capital_gains.push(symbol.to_string(), filtered);
            } else {
                response
                    .errors
                    .push(symbol.to_string(), events_error(&failures, symbol));
            }
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// Collect upcoming financial events for every symbol.
    ///
    /// Each symbol gets its earnings, dividend, and standard-monthly
    /// options-expiration events in the window `Ticker::calendar` uses (a UTC
    /// event `date` from today's New York date through `until`), sorted
    /// ascending by timestamp. When an `ECONOMIC` provider serves
    /// release dates, major economic releases (CPI, NFP, GDP, …) in the same
    /// window go in [`BatchCalendarResponse::economic`].
    ///
    /// A symbol whose quote or options fetch fails is reported in
    /// [`errors`](BatchCalendarResponse::errors) and keeps the events that did
    /// load, as is one whose chain for a further monthly expiration fails with
    /// a retriable or authentication error. A symbol with no listed options contributes no
    /// expiration events.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`](crate::FinanceError::InvalidParameter)
    /// when `until` is more than one day before today's New York date. The day
    /// before is read as today, so a caller whose local date trails New York is
    /// not rejected.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::Tickers;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["AAPL", "MSFT", "TSLA"]).await?;
    /// let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);
    /// let calendar = tickers.calendar(until).await?;
    /// for (symbol, events) in &calendar.events {
    ///     for e in events {
    ///         println!("{symbol} {} {:?}", e.date, e.event);
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn calendar(&self, until: NaiveDate) -> Result<BatchCalendarResponse> {
        let window = crate::ticker::calendar_window(until)?;
        if self.symbols.is_empty() {
            return Ok(BatchCalendarResponse::with_capacity(0));
        }

        let symbol_strings: Vec<String> = self.symbols.iter().map(|s| s.to_string()).collect();
        let providers = Arc::clone(&self.providers);

        let per_symbol = symbol_strings.into_iter().map(|sym| {
            let providers = Arc::clone(&providers);
            async move {
                let quote = {
                    let sym = sym.clone();
                    providers
                        .fetch(Capability::QUOTE, move |p| {
                            let sym = sym.clone();
                            let p = p.clone();
                            async move {
                                p.as_quote()
                                    .ok_or_else(|| {
                                        p.not_supported(crate::providers::Operation::Quote)
                                    })?
                                    .fetch_quote(&sym)
                                    .await
                            }
                        })
                        .await
                };
                (sym, quote)
            }
        });

        let per_symbol_fut = stream::iter(per_symbol)
            .buffer_unordered(self.max_concurrency)
            .collect::<Vec<_>>();

        // Options go through `self.options`, so a chain already in the options
        // cache is reused instead of refetched. The economic-release fetch
        // is independent of both, so run all of them concurrently.
        let (per_symbol_quotes, options_resp, releases) = tokio::join!(
            per_symbol_fut,
            self.options(None),
            self.providers.economic_release_dates()
        );

        let (options_map, options_errors) = match options_resp {
            Ok(resp) => (resp.options, resp.errors),
            Err(_) => Default::default(),
        };

        let mut extra_dates: Vec<NaiveDate> = options_map
            .values()
            .flat_map(|o| crate::models::calendar::uncounted_monthly_expirations(o, window))
            .filter_map(epoch_day_of)
            .collect();
        extra_dates.sort_unstable();
        extra_dates.dedup();
        let mut extra_chains: HashMap<String, Vec<crate::models::options::Options>> =
            HashMap::new();
        let mut extra_errors: HashMap<String, SymbolError> = HashMap::new();
        for day in extra_dates {
            match self.options(Some(day)).await {
                Ok(resp) => {
                    for (sym, error) in resp.errors {
                        tracing::warn!(target: module_path!(), "{sym} options chain for {day} failed: {error}");
                        if error.is_retriable() {
                            extra_errors.entry(sym).or_insert(error);
                        }
                    }
                    for (sym, opts) in resp.options {
                        extra_chains.entry(sym).or_default().push(opts);
                    }
                }
                Err(e) => {
                    tracing::warn!(target: module_path!(), "options chains for {day} failed: {e}")
                }
            }
        }

        let mut response = BatchCalendarResponse::with_capacity(self.symbols.len());
        for (sym, quote) in per_symbol_quotes {
            let quote = match quote {
                Ok(quote) => Some(quote),
                Err(error) => {
                    response.errors.push(sym.clone(), SymbolError::from(&error));
                    None
                }
            };
            if let Some(error) = options_errors
                .get(&sym)
                .filter(|e| !crate::ticker::lists_no_options(e.category))
                && !response.errors.contains_key(&sym)
            {
                response.errors.push(sym.clone(), error.clone());
            }
            if let Some(error) = extra_errors.remove(&sym)
                && !response.errors.contains_key(&sym)
            {
                response.errors.push(sym.clone(), error);
            }
            let mut events = crate::models::calendar::build_symbol_events(
                &sym,
                quote.as_ref().and_then(|q| q.calendar_events.as_deref()),
                options_map.get(&sym),
                extra_chains.get(&sym).map_or(&[], Vec::as_slice),
                quote
                    .as_ref()
                    .and_then(|q| q.default_key_statistics.as_deref())
                    .and_then(crate::models::calendar::last_dividend_value),
                window,
            );
            crate::models::calendar::sort_events(&mut events);
            response.events.push(sym, events);
        }

        match releases {
            Ok(releases) => {
                response.economic =
                    finance_query_base::support::calendar::build_economic_events(releases, window);
                crate::models::calendar::sort_events(&mut response.economic);
            }
            Err(e) if !e.is_not_served() => {
                tracing::warn!(target: module_path!(), "economic release dates failed: {e}");
                if e.is_retriable() {
                    response.economic_error = Some(SymbolError::from(&e));
                }
            }
            Err(_) => {}
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// [`Self::load_events_raw`], with each failure as a [`SymbolError`].
    async fn load_events(
        &self,
    ) -> (
        HashMap<Arc<str>, ChartEvents>,
        HashMap<Arc<str>, SymbolError>,
    ) {
        let (events, failures) = self.load_events_raw().await;
        let failures = failures
            .iter()
            .map(|(symbol, error)| (Arc::clone(symbol), error.into()))
            .collect();
        (events, failures)
    }

    /// Dividends in `range` for every symbol whose events loaded, and the
    /// symbols whose events failed to load. A symbol no provider serves
    /// events for gets no dividends and no failure.
    #[cfg(feature = "backtesting")]
    pub(super) async fn dividends_with_failures(
        &self,
        range: TimeRange,
    ) -> (
        HashMap<Arc<str>, Vec<crate::models::chart::Dividend>>,
        Vec<(Arc<str>, crate::error::FinanceError)>,
    ) {
        let (events, failures) = self.load_events_raw().await;
        let dividends = events
            .into_iter()
            .map(|(symbol, events)| (symbol, filter_by_range(events.to_dividends(), range)))
            .collect();
        let failures = failures
            .into_iter()
            .filter(|(_, error)| !error.is_not_served())
            .collect();
        (dividends, failures)
    }

    /// Events for every symbol, from the cache when fresh and fetched otherwise.
    ///
    /// Uses `TimeRange::Max` to get full event history (Yahoo returns all
    /// dividends/splits/capital gains regardless of chart range). Returns why
    /// each failed symbol failed alongside the events.
    async fn load_events_raw(
        &self,
    ) -> (
        HashMap<Arc<str>, ChartEvents>,
        HashMap<Arc<str>, crate::error::FinanceError>,
    ) {
        let (events, missing) = self.fresh_events().await;
        if missing.is_empty() {
            return (events, HashMap::new());
        }

        let _fetch_guard = self.events_fetch.lock().await;

        // Double-check: another task may have fetched while we waited
        let (mut events, missing) = self.fresh_events().await;
        if missing.is_empty() {
            return (events, HashMap::new());
        }

        let futures: Vec<_> = missing
            .iter()
            .map(|symbol| {
                let providers = Arc::clone(&self.providers);
                let symbol = Arc::clone(symbol);
                async move {
                    let sym = symbol.to_string();
                    let result = providers
                        .fetch(Capability::CORPORATE, |p| {
                            let sym = sym.clone();
                            let p = p.clone();
                            async move {
                                p.as_corporate()
                                    .ok_or_else(|| {
                                        p.not_supported(crate::providers::Operation::Events)
                                    })?
                                    .fetch_events(&sym)
                                    .await
                            }
                        })
                        .await;
                    (symbol, result)
                }
            })
            .collect();

        let results: Vec<_> = stream::iter(futures)
            .buffer_unordered(self.max_concurrency)
            .collect()
            .await;

        let mut failures = HashMap::new();
        let mut cache = self.events_cache.write().await;
        for (symbol, result) in results {
            match result {
                Ok(fetched) => {
                    self.cache_insert(&mut cache, Arc::clone(&symbol), fetched.clone());
                    events.insert(symbol, fetched);
                }
                Err(e) => {
                    failures.insert(symbol, e);
                }
            }
        }

        (events, failures)
    }

    /// Splits the symbols into those with fresh cached events and those to fetch.
    async fn fresh_events(&self) -> (HashMap<Arc<str>, ChartEvents>, Vec<Arc<str>>) {
        let cache = self.events_cache.read().await;
        let mut fresh = HashMap::new();
        let mut missing = Vec::new();
        for symbol in &self.symbols {
            match cache.get(symbol) {
                Some(entry) if entry.is_fresh(self.cache_mode) => {
                    fresh.insert(Arc::clone(symbol), entry.value.clone());
                }
                _ => missing.push(Arc::clone(symbol)),
            }
        }
        (fresh, missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCategory;

    #[tokio::test]
    async fn a_failed_events_fetch_reports_its_own_error() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::failing_events("AAPL");
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(provider))
            .build()
            .await
            .unwrap();

        let result = tickers.dividends(TimeRange::Max).await.unwrap();

        assert!(result.dividends.contains_key("MSFT"));
        let error = &result.errors["AAPL"];
        assert!(error.message.contains("events upstream failed"), "{error}");
    }

    #[tokio::test]
    async fn no_cache_refetches_events() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .no_cache()
            .build()
            .await
            .unwrap();

        let first = tickers.dividends(TimeRange::Max).await.unwrap();
        let _ = tickers.splits(TimeRange::Max).await.unwrap();

        assert_eq!(first.success_count(), 2);
        assert_eq!(provider.events(), 4);
    }

    #[tokio::test]
    async fn an_expired_ttl_refetches_events() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .cache(std::time::Duration::from_millis(1))
            .build()
            .await
            .unwrap();

        let _ = tickers.dividends(TimeRange::Max).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let _ = tickers.dividends(TimeRange::Max).await.unwrap();

        assert_eq!(provider.events(), 2);
    }

    #[tokio::test]
    async fn calendar_reports_a_failed_quote_per_symbol() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(CountingProvider::failing_quote("AAPL")))
            .build()
            .await
            .unwrap();
        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);

        let calendar = tickers.calendar(until).await.unwrap();

        assert!(calendar.events.contains_key("MSFT"));
        let error = &calendar.errors["AAPL"];
        assert!(error.message.contains("quote upstream failed"), "{error}");
    }

    #[tokio::test]
    async fn calendar_reports_a_failed_options_fetch_per_symbol() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(CountingProvider::failing_options("AAPL")))
            .build()
            .await
            .unwrap();
        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);

        let calendar = tickers.calendar(until).await.unwrap();

        assert!(calendar.events.contains_key("AAPL"));
        assert!(!calendar.errors.contains_key("MSFT"));
        let error = &calendar.errors["AAPL"];
        assert!(error.message.contains("options upstream failed"), "{error}");
    }

    #[tokio::test]
    async fn a_failed_quote_keeps_the_symbols_options_expirations() {
        use chrono::Datelike;
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let today = chrono::Utc::now().date_naive();
        let third_friday = today
            .iter_days()
            .find(|d| d.weekday() == chrono::Weekday::Fri && (15..=21).contains(&d.day()))
            .unwrap();
        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(
                CountingProvider::failing_quote_with_expiration("AAPL", third_friday),
            ))
            .build()
            .await
            .unwrap();

        let calendar = tickers.calendar(third_friday).await.unwrap();

        assert!(calendar.errors.contains_key("AAPL"));
        assert!(calendar.events["AAPL"].iter().any(|e| matches!(
            e.event,
            crate::models::calendar::EventKind::OptionsExpiration { .. }
        )));
    }

    #[tokio::test]
    async fn a_failed_extra_options_chain_is_reported_per_symbol() {
        use chrono::Datelike;
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let today = chrono::Utc::now().date_naive();
        let third_friday = today
            .iter_days()
            .find(|d| d.weekday() == chrono::Weekday::Fri && (15..=21).contains(&d.day()))
            .unwrap();
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(CountingProvider::failing_dated_options(
                "AAPL",
                third_friday,
            )))
            .build()
            .await
            .unwrap();

        let calendar = tickers.calendar(third_friday).await.unwrap();

        let error = &calendar.errors["AAPL"];
        assert!(
            error.message.contains("dated options upstream failed"),
            "{error}"
        );
        assert!(!calendar.errors.contains_key("MSFT"));
    }

    #[tokio::test]
    async fn a_retriable_auth_failure_on_an_extra_chain_is_reported() {
        use chrono::Datelike;
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let today = chrono::Utc::now().date_naive();
        let third_friday = today
            .iter_days()
            .find(|d| d.weekday() == chrono::Weekday::Fri && (15..=21).contains(&d.day()))
            .unwrap();
        let provider = CountingProvider::failing_dated_options_with("AAPL", third_friday, || {
            crate::FinanceError::authentication_failed("crumb expired")
                .with_provider(crate::Provider::Yahoo)
        });
        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(provider))
            .build()
            .await
            .unwrap();

        let calendar = tickers.calendar(third_friday).await.unwrap();

        assert_eq!(calendar.errors["AAPL"].category, ErrorCategory::Auth);
    }

    async fn calendar_with_release_dates_failing(
        error: fn() -> crate::FinanceError,
    ) -> BatchCalendarResponse {
        use finance_query_base::support::mock::{
            CountingProvider, FailingReleaseDates, provider_set_with_economic,
        };

        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set_with_economic(
                CountingProvider::new(),
                Arc::new(FailingReleaseDates(error)),
            ))
            .build()
            .await
            .unwrap();
        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);
        tickers.calendar(until).await.unwrap()
    }

    #[tokio::test]
    async fn a_transient_economic_failure_is_reported() {
        let calendar = calendar_with_release_dates_failing(|| {
            crate::FinanceError::timeout(std::time::Duration::from_secs(1))
        })
        .await;

        let error = calendar.economic_error.expect("economic error");
        assert_eq!(error.category, ErrorCategory::Timeout);
        assert!(calendar.economic.is_empty());
        assert!(calendar.events.contains_key("AAPL"));
    }

    #[tokio::test]
    async fn a_permanent_economic_failure_is_not_reported() {
        let calendar = calendar_with_release_dates_failing(|| {
            crate::FinanceError::authentication_failed("bad key")
        })
        .await;

        assert!(calendar.economic_error.is_none());
    }

    #[tokio::test]
    async fn an_unserved_economic_calendar_reports_no_error() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();
        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);

        let calendar = tickers.calendar(until).await.unwrap();

        assert!(calendar.economic_error.is_none());
    }

    #[tokio::test]
    async fn a_refused_key_on_an_extra_chain_is_not_reported() {
        use chrono::Datelike;
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let today = chrono::Utc::now().date_naive();
        let third_friday = today
            .iter_days()
            .find(|d| d.weekday() == chrono::Weekday::Fri && (15..=21).contains(&d.day()))
            .unwrap();
        let provider = CountingProvider::failing_dated_options_with("AAPL", third_friday, || {
            crate::FinanceError::authentication_failed("invalid key")
                .with_provider(crate::Provider::custom("keyed"))
        });
        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(provider))
            .build()
            .await
            .unwrap();

        let calendar = tickers.calendar(third_friday).await.unwrap();

        assert!(
            !calendar.errors.contains_key("AAPL"),
            "{:?}",
            calendar.errors
        );
    }

    #[tokio::test]
    async fn calendar_rejects_a_past_date() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();
        let three_days_ago = chrono::Utc::now().date_naive() - chrono::Days::new(3);

        let err = tickers.calendar(three_days_ago).await.unwrap_err();

        assert!(
            matches!(err, crate::FinanceError::InvalidParameter { .. }),
            "{err}"
        );
    }

    #[tokio::test]
    #[cfg(feature = "fred")]
    async fn calendar_includes_fred_releases_from_a_default_set() {
        use crate::providers::{Fetch, ProviderAdapter, ProviderSet, Routes};
        use finance_query_base::support::mock::{CountingProvider, ScheduledFred};

        let adapters: Vec<Arc<dyn ProviderAdapter>> =
            vec![CountingProvider::new(), Arc::new(ScheduledFred)];
        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(Arc::new(ProviderSet::new(
                adapters,
                Routes::new(Fetch::Sequential),
            )))
            .build()
            .await
            .unwrap();

        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);
        let calendar = tickers.calendar(until).await.unwrap();

        assert!(calendar.economic.iter().any(|e| matches!(
            &e.event,
            crate::models::calendar::EventKind::EconomicRelease { release_id: 10, .. }
        )));
    }

    #[tokio::test]
    #[cfg(feature = "fred")]
    async fn default_built_tickers_register_fred_for_releases() {
        let tickers = Tickers::builder(["AAPL"]).build().await.unwrap();

        assert!(
            tickers
                .providers
                .adapter(crate::providers::Provider::Fred)
                .is_some()
        );
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_tickers_dividends() {
        let tickers = Tickers::new(["AAPL", "MSFT"]).await.unwrap();
        let result = tickers.dividends(TimeRange::OneYear).await.unwrap();

        assert!(result.success_count() > 0);

        // Verify dividend data structure
        if let Some(dividends) = result.dividends.get("AAPL")
            && !dividends.is_empty()
        {
            let div = &dividends[0];
            assert!(div.timestamp > 0);
            assert!(div.amount > 0.0);
        }
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_tickers_splits() {
        let tickers = Tickers::new(["NVDA", "TSLA"]).await.unwrap();
        let result = tickers.splits(TimeRange::FiveYears).await.unwrap();

        // Note: Not all symbols have splits, so we just check for successful response
        assert!(result.success_count() > 0);

        // If there are splits, verify structure
        for splits in result.splits.values() {
            for split in splits {
                assert!(split.timestamp > 0);
                assert!(split.numerator > 0.0);
                assert!(split.denominator > 0.0);
                assert!(!split.ratio.is_empty());
            }
        }
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_tickers_capital_gains() {
        let tickers = Tickers::new(["VFIAX", "VTI"]).await.unwrap();
        let result = tickers.capital_gains(TimeRange::TwoYears).await.unwrap();

        // Note: Not all symbols have capital gains distributions
        assert!(result.success_count() > 0);

        // If there are capital gains, verify structure
        for gains in result.capital_gains.values() {
            for gain in gains {
                assert!(gain.timestamp > 0);
                assert!(gain.amount >= 0.0);
            }
        }
    }
}
