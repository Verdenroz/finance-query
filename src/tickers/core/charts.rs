use super::spellings::{SameTicker, answer_other_spellings, distinct, own_spelling, spellings};
use super::{BatchChartsResponse, BatchSparksResponse, Tickers};
use crate::constants::{Interval, TimeRange};
use crate::error::{ErrorCategory, FinanceError, Result};
use crate::models::chart::Chart;
use crate::models::chart::spark::Spark;
use crate::providers::{Capability, ProviderSet};
use crate::tickers::SymbolError;
use finance_query_yahoo::adapters::yahoo::common::validate_symbol;
use finance_query_yahoo::adapters::yahoo::quote::spark::MAX_SYMBOLS as SPARK_CHUNK_SYMBOLS;
use futures::stream::{self, StreamExt};
use std::sync::Arc;

impl Tickers {
    /// Batch fetch charts for all symbols concurrently
    ///
    /// Chart data cannot be batched in a single request, so this fetches
    /// all charts concurrently using tokio for maximum performance.
    pub async fn charts(
        &self,
        interval: Interval,
        range: TimeRange,
    ) -> Result<BatchChartsResponse> {
        // Fast path: check if all symbols are cached
        {
            let cache = self.chart_cache.read().await;
            if self.all_cached(
                &cache,
                self.symbols.iter().map(|s| (s.clone(), interval, range)),
            ) {
                let mut response = BatchChartsResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(&(symbol.clone(), interval, range)) {
                        response
                            .charts
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        // Slow path: acquire fetch guard to prevent duplicate concurrent requests
        let fetch_guard = Self::get_fetch_guard(&self.charts_fetch, (interval, range)).await;
        let _guard = fetch_guard.lock().await;

        // Double-check: another task may have fetched while we waited
        {
            let cache = self.chart_cache.read().await;
            if self.all_cached(
                &cache,
                self.symbols.iter().map(|s| (s.clone(), interval, range)),
            ) {
                let mut response = BatchChartsResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(&(symbol.clone(), interval, range)) {
                        response
                            .charts
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        // Fetch all charts concurrently via provider dispatch (no lock held during I/O)
        let futures: Vec<_> = self
            .symbols
            .iter()
            .map(|symbol| {
                let providers = Arc::clone(&self.providers);
                let symbol = Arc::clone(symbol);
                async move {
                    let result = fetch_single_chart(&providers, &symbol, interval, range).await;
                    (symbol, result)
                }
            })
            .collect();

        let results: Vec<_> = stream::iter(futures)
            .buffer_unordered(self.max_concurrency)
            .collect()
            .await;

        let mut response = BatchChartsResponse::with_capacity(self.symbols.len());
        let mut parsed_charts: Vec<(Arc<str>, Chart)> = Vec::new();

        for (symbol, result) in results {
            match result {
                Ok(mut chart) => {
                    chart.interval = Some(interval);
                    parsed_charts.push((symbol, chart));
                }
                Err(e) => {
                    response.errors.insert(symbol.to_string(), (&e).into());
                }
            }
        }

        // Move into cache, then clone for response, which avoids double-clone
        if self.cache_mode.enabled() {
            let mut cache = self.chart_cache.write().await;
            let cache_keys: Vec<_> = parsed_charts
                .into_iter()
                .map(|(symbol, chart)| {
                    self.cache_insert(&mut cache, (symbol.clone(), interval, range), chart);
                    symbol
                })
                .collect();
            for symbol in cache_keys {
                if let Some(cached) = cache.get(&(symbol.clone(), interval, range)) {
                    response
                        .charts
                        .insert(symbol.to_string(), cached.value.clone());
                }
            }
        } else {
            for (symbol, chart) in parsed_charts {
                response.charts.push(symbol.to_string(), chart);
            }
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// Get a specific chart by symbol; `symbol` matches the handle's symbols
    /// case-insensitively.
    ///
    /// A symbol that fails the batch for a reason other than not found is
    /// fetched again on its own, and that request's error is returned.
    pub async fn chart(&self, symbol: &str, interval: Interval, range: TimeRange) -> Result<Chart> {
        let symbol = self.resolve_symbol(symbol);
        {
            let cache = self.chart_cache.read().await;
            let key: Arc<str> = symbol.into();
            if let Some(entry) = cache.get(&(key, interval, range))
                && self.is_cache_fresh(Some(entry))
            {
                return Ok(entry.value.clone());
            }
        }

        let response = self.charts(interval, range).await?;

        if let Some(chart) = response.charts.get(symbol) {
            return Ok(chart.clone());
        }
        match response.errors.get(symbol) {
            Some(e) if e.category != ErrorCategory::NotFound => {
                self.refetch_chart(symbol, interval, range).await
            }
            error => Err(FinanceError::symbol_not_found(
                symbol,
                error.map_or_else(|| "Symbol not found".to_string(), |e| e.message.clone()),
            )),
        }
    }

    /// Fetch one symbol on its own and cache it as [`charts`](Self::charts) does.
    async fn refetch_chart(
        &self,
        symbol: &str,
        interval: Interval,
        range: TimeRange,
    ) -> Result<Chart> {
        let mut chart = fetch_single_chart(&self.providers, symbol, interval, range).await?;
        chart.interval = Some(interval);
        if self.cache_mode.enabled() {
            let mut cache = self.chart_cache.write().await;
            self.cache_insert(&mut cache, (symbol.into(), interval, range), chart.clone());
        }
        Ok(chart)
    }

    /// Batch fetch chart data for a custom date range for all symbols concurrently.
    ///
    /// Unlike [`charts()`](Self::charts) which uses predefined time ranges,
    /// this method accepts absolute start/end timestamps. Results are not cached
    /// since custom ranges have unbounded key space.
    ///
    /// When Yahoo serves the charts, an intraday `interval` whose `start` is
    /// older than Yahoo keeps those bars (see
    /// [`Ticker::chart_range`](crate::Ticker::chart_range)) records an
    /// `InvalidParameter` error under each symbol without sending a request.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] naming `end` when `end` is
    /// not after `start`, before any request is sent.
    ///
    /// # Arguments
    ///
    /// * `interval` - Time interval between data points
    /// * `start` - Start date as Unix timestamp (seconds since epoch)
    /// * `end` - End date as Unix timestamp (seconds since epoch)
    pub async fn charts_range(
        &self,
        interval: Interval,
        start: i64,
        end: i64,
    ) -> Result<BatchChartsResponse> {
        if start >= end {
            return Err(FinanceError::invalid_parameter(
                "end",
                format!("end ({end}) must be > start ({start})"),
            ));
        }
        let futures: Vec<_> = self
            .symbols
            .iter()
            .map(|symbol| {
                let providers = Arc::clone(&self.providers);
                let symbol = Arc::clone(symbol);
                async move {
                    let sym = symbol.to_string();
                    let result = providers
                        .fetch(Capability::CHART, |p| {
                            let sym = sym.clone();
                            let p = p.clone();
                            async move {
                                p.as_chart()
                                    .ok_or_else(|| {
                                        p.not_supported(crate::providers::Operation::ChartRange)
                                    })?
                                    .fetch_chart_range(&sym, interval, start, end)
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

        let mut response = BatchChartsResponse::with_capacity(self.symbols.len());

        for (symbol, result) in results {
            match result {
                Ok(mut chart) => {
                    chart.interval = Some(interval);
                    response.charts.push(symbol.to_string(), chart);
                }
                Err(e) => {
                    response.errors.insert(symbol.to_string(), (&e).into());
                }
            }
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// Batch fetch spark data for all symbols, one request per 20 symbols.
    ///
    /// The groups of 20 follow Yahoo's per-request spark limit and hold for
    /// whichever chart provider is routed, including one that accepts more.
    ///
    /// Spark data is optimized for sparkline rendering, returning only close prices.
    /// Unlike `charts()`, this batches symbols instead of sending one request
    /// each, so it suits price trends on dashboards or watchlists. A symbol
    /// holding a comma is not requested and gets a validation error in `errors`.
    ///
    /// # Arguments
    ///
    /// * `interval` - Time interval between data points (e.g., `Interval::FiveMinutes`)
    /// * `range` - Time range to fetch (e.g., `TimeRange::OneDay`)
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Tickers, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["AAPL", "MSFT", "GOOGL"]).await?;
    /// let sparks = tickers.sparks(Interval::FiveMinutes, TimeRange::OneDay).await?;
    ///
    /// for (symbol, spark) in &sparks.sparks {
    ///     if let Some(change) = spark.percent_change() {
    ///         println!("{}: {:.2}%", symbol, change);
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sparks(
        &self,
        interval: Interval,
        range: TimeRange,
    ) -> Result<BatchSparksResponse> {
        // Fast path: check if all symbols are cached
        {
            let cache = self.spark_cache.read().await;
            if self.all_cached(
                &cache,
                self.symbols.iter().map(|s| (s.clone(), interval, range)),
            ) {
                let mut response = BatchSparksResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(&(symbol.clone(), interval, range)) {
                        response
                            .sparks
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        // Slow path: acquire fetch guard
        let fetch_guard = Self::get_fetch_guard(&self.spark_fetch, (interval, range)).await;
        let _guard = fetch_guard.lock().await;

        // Double-check after guard
        {
            let cache = self.spark_cache.read().await;
            if self.all_cached(
                &cache,
                self.symbols.iter().map(|s| (s.clone(), interval, range)),
            ) {
                let mut response = BatchSparksResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(&(symbol.clone(), interval, range)) {
                        response
                            .sparks
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        let (batchable, rejected) = super::batchable(&self.symbols);
        let requested = spellings(&self.symbols);
        let mut response = BatchSparksResponse::with_capacity(self.symbols.len());
        for (symbol, error) in rejected {
            response.errors.insert(symbol, error);
        }
        let mut valid = Vec::with_capacity(batchable.len());
        for symbol in distinct(&batchable, &requested).iter() {
            match validate_symbol(symbol) {
                Ok(_) => valid.push(symbol.clone()),
                Err(e) => {
                    response
                        .errors
                        .insert(symbol.to_string(), SymbolError::from(&e));
                }
            }
        }

        // Collected first: a lazy `map` closure here is not `Send` for the server's resolvers.
        let mut chunks = Vec::new();
        for chunk in valid.chunks(SPARK_CHUNK_SYMBOLS) {
            chunks.push(self.fetch_spark_chunk(chunk, interval, range));
        }
        let mut chunks = chunks.into_iter();
        let mut fetched = Vec::new();
        let mut unsent = None;
        if let Some(first) = chunks.next() {
            let first = first.await;
            match first.1.as_ref().err().filter(|e| super::halts_batch(e)) {
                Some(e) => unsent = Some((&valid[first.0.len()..], SymbolError::from(e))),
                None => fetched.extend(
                    stream::iter(chunks)
                        .buffer_unordered(self.max_concurrency)
                        .collect::<Vec<_>>()
                        .await,
                ),
            }
            fetched.push(first);
        }

        for (chunk, result) in fetched {
            match result {
                Ok(parsed_sparks) => {
                    let parsed_sparks: Vec<(String, Spark)> = parsed_sparks
                        .into_iter()
                        .map(|(symbol, spark)| {
                            let key = own_spelling(chunk, &symbol)
                                .map_or(symbol, |requested| requested.to_string());
                            (key, spark)
                        })
                        .collect();
                    for (symbol, spark) in parsed_sparks {
                        response.sparks.insert(symbol, spark);
                    }
                    for symbol in chunk {
                        if !response.sparks.contains_key(symbol) {
                            response.errors.insert(
                                symbol.to_string(),
                                SymbolError::not_found("Symbol not found in response"),
                            );
                        }
                    }
                }
                Err(e) => {
                    let error = SymbolError::from(&e);
                    for symbol in chunk {
                        response.errors.insert(symbol.to_string(), error.clone());
                    }
                }
            }
        }
        if let Some((symbols, error)) = unsent {
            for symbol in symbols {
                response.errors.insert(symbol.to_string(), error.clone());
            }
        }
        answer_other_spellings(
            &self.symbols,
            &requested,
            &mut response.sparks,
            &mut response.errors,
        );
        for symbol in self.symbols.iter() {
            if let Some(spark) = response.sparks.get_mut(symbol)
                && requested[&SameTicker(symbol)] != &**symbol
            {
                spark.symbol = symbol.to_string();
            }
        }

        if self.cache_mode.enabled() {
            let mut cache = self.spark_cache.write().await;
            for (symbol, spark) in &response.sparks {
                let key: Arc<str> = symbol.as_str().into();
                self.cache_insert(&mut cache, (key, interval, range), spark.clone());
            }
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// One spark dispatch for `chunk`, routed under `CHART` like every other chart path.
    async fn fetch_spark_chunk<'a>(
        &self,
        chunk: &'a [Arc<str>],
        interval: Interval,
        range: TimeRange,
    ) -> (&'a [Arc<str>], Result<Vec<(String, Spark)>>) {
        let syms: Vec<String> = chunk.iter().map(|s| s.to_string()).collect();
        let result = self
            .providers
            .fetch(Capability::CHART, |p| {
                let syms = syms.clone();
                let p = p.clone();
                async move {
                    let syms_ref: Vec<&str> = syms.iter().map(String::as_str).collect();
                    p.as_chart()
                        .ok_or_else(|| p.not_supported(crate::providers::Operation::Spark))?
                        .fetch_spark(&syms_ref, interval, range)
                        .await
                }
            })
            .await;
        (chunk, result)
    }
}

async fn fetch_single_chart(
    providers: &ProviderSet,
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<Chart> {
    providers
        .fetch(Capability::CHART, |p| {
            let symbol = symbol.to_string();
            let p = p.clone();
            async move {
                p.as_chart()
                    .ok_or_else(|| p.not_supported(crate::providers::Operation::Chart))?
                    .fetch_chart(&symbol, interval, range)
                    .await
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_spark_symbol_with_a_comma_is_a_per_symbol_error() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL,MSFT", "GOOG"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();

        let response = tickers
            .sparks(Interval::OneDay, TimeRange::FiveDays)
            .await
            .unwrap();

        let error = &response.errors["AAPL,MSFT"];
        assert_eq!(
            error.category,
            ErrorCategory::Validation,
            "{}",
            error.message
        );
        assert!(error.message.contains("comma"), "{}", error.message);
    }

    #[tokio::test]
    async fn charts_range_rejects_an_end_not_after_start() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        for end in [1_700_000_000, 1_699_000_000] {
            let result = tickers
                .charts_range(Interval::OneDay, 1_700_000_000, end)
                .await;
            assert!(
                matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "end"),
                "{result:?}"
            );
        }
        assert_eq!(provider.charts(), 0);
    }

    #[tokio::test]
    async fn case_variants_share_one_spark_request() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["aapl", "MSFT", "AAPL"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        for _ in 0..2 {
            let response = tickers
                .sparks(Interval::FiveMinutes, TimeRange::OneDay)
                .await
                .unwrap();
            let keys: Vec<_> = response.sparks.keys().collect();
            assert_eq!(keys, ["aapl", "MSFT", "AAPL"], "{:?}", response.errors);
            assert!(response.errors.is_empty());
        }
        assert_eq!(provider.spark_symbols(), 2);
    }

    #[tokio::test]
    async fn each_spark_casing_carries_its_own_symbol() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["aapl", "AAPL"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();

        let response = tickers
            .sparks(Interval::FiveMinutes, TimeRange::OneDay)
            .await
            .unwrap();

        assert_eq!(response.sparks["aapl"].symbol, "aapl");
        assert_eq!(response.sparks["AAPL"].symbol, "AAPL");
    }

    #[tokio::test]
    async fn a_preferred_share_spark_stays_apart_from_its_uppercase_ticker() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["TpC", "TPC", "tpc"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let response = tickers
            .sparks(Interval::FiveMinutes, TimeRange::OneDay)
            .await
            .unwrap();

        assert_eq!(provider.spark_symbols(), 2);
        assert_eq!(
            response.sparks["TpC"].symbol, "TpC",
            "{:?}",
            response.errors
        );
        assert_eq!(response.sparks["TPC"].symbol, "TPC");
        assert!(response.sparks.contains_key("tpc"));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_tickers_charts() {
        let tickers = Tickers::new(["AAPL", "MSFT"]).await.unwrap();
        let result = tickers
            .charts(Interval::OneDay, TimeRange::FiveDays)
            .await
            .unwrap();

        assert!(result.success_count() > 0);
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_tickers_spark() {
        let tickers = Tickers::new(["AAPL", "MSFT", "GOOGL"]).await.unwrap();
        let result = tickers
            .sparks(Interval::FiveMinutes, TimeRange::OneDay)
            .await
            .unwrap();

        assert!(result.success_count() > 0);

        // Verify spark data structure
        if let Some(spark) = result.sparks.get("AAPL") {
            assert!(!spark.closes.is_empty());
            assert_eq!(spark.symbol, "AAPL");
            // Verify helper methods work
            assert!(spark.percent_change().is_some());
        }
    }
}
