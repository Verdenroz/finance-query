use super::Tickers;
use super::spellings::{SameTicker, answer_other_spellings, distinct, spellings};
use crate::error::{ErrorCategory, FinanceError, Result};
use crate::format::{Both, Raw};
use crate::models::format::Format;
use crate::models::quote::{Quote, QuoteSummaryResponse};
use crate::providers::{Capability, ProviderSet};
use crate::tickers::SymbolError;
use finance_query_types::ticker_key;
use finance_query_yahoo::adapters::yahoo::session::{client_of, session_of};
use futures::stream::{self, StreamExt};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Quotes for multiple symbols in format `F`, from
/// [`Tickers::quotes_as`].
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", bound = "")]
#[non_exhaustive]
pub struct BatchQuotesAs<F: Format = Raw> {
    /// Successfully fetched quotes, keyed by symbol, in input order
    pub quotes: crate::tickers::SymbolMap<Quote<F>>,
    /// Symbols that failed to fetch, with the failure, in input order
    pub errors: crate::tickers::SymbolMap<crate::tickers::SymbolError>,
}

/// Quotes for multiple symbols in the default [`Both`] format, from
/// [`Tickers::quotes`].
pub type BatchQuotesResponse = BatchQuotesAs<Both>;

impl<F: Format> Default for BatchQuotesAs<F> {
    fn default() -> Self {
        Self {
            quotes: Default::default(),
            errors: Default::default(),
        }
    }
}

impl<F: Format> BatchQuotesAs<F> {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            quotes: crate::tickers::SymbolMap::with_capacity(capacity),
            errors: crate::tickers::SymbolMap::new(),
        }
    }

    pub(crate) fn in_symbol_order(mut self, symbols: &[Arc<str>]) -> Self {
        self.quotes.sort_by_symbols(symbols);
        self.errors.sort_by_symbols(symbols);
        self
    }

    fn into_format<G: Format>(self) -> BatchQuotesAs<G>
    where
        Quote<F>: Into<Quote<G>>,
    {
        BatchQuotesAs {
            quotes: self
                .quotes
                .into_iter()
                .map(|(symbol, quote)| (symbol, quote.into()))
                .collect(),
            errors: self.errors,
        }
    }

    /// Number of successfully fetched quotes
    pub fn success_count(&self) -> usize {
        self.quotes.len()
    }

    /// Number of failed symbols
    pub fn error_count(&self) -> usize {
        self.errors.len()
    }

    /// Check if all symbols were successful
    pub fn all_successful(&self) -> bool {
        self.errors.is_empty()
    }
}

#[cfg(feature = "translation")]
impl<F: Format> crate::translation::Translatable for BatchQuotesAs<F> {
    fn visit_translatable(&mut self, visit: &mut dyn FnMut(&mut String)) {
        for quote in self.quotes.values_mut() {
            crate::translation::Translatable::visit_translatable(quote, visit);
        }
    }

    fn after_translate(&mut self) {
        for quote in self.quotes.values_mut() {
            crate::translation::Translatable::after_translate(quote);
        }
    }
}

impl Tickers {
    /// Batch fetch quotes in format `F`, e.g. `quotes_as::<Raw>()`.
    ///
    /// Same fetch and caching as [`quotes`](Self::quotes); the fetched quotes
    /// are converted by move, so a `Raw` caller skips the extra clone that
    /// `as_raw()` on each [`Quote<Both>`](Quote) makes.
    pub async fn quotes_as<F>(&self) -> Result<BatchQuotesAs<F>>
    where
        F: Format,
        Quote<Both>: Into<Quote<F>>,
    {
        Ok(self.quotes().await?.into_format())
    }

    /// Batch fetch quotes for all symbols.
    ///
    /// Dispatches through the configured provider set. When logos are enabled,
    /// fetches logo URLs in parallel via the Yahoo client. When the batch call
    /// fails, each symbol is fetched on its own, except after a rate-limit or
    /// authentication error, which is returned as is. A symbol holding a comma
    /// is not requested and gets a validation error in `errors`.
    ///
    /// Use [`TickersBuilder::logo()`](super::TickersBuilder::logo) to enable logo fetching
    /// for this tickers instance.
    pub async fn quotes(&self) -> Result<BatchQuotesResponse> {
        if self.symbols.is_empty() {
            return Ok(BatchQuotesResponse::default());
        }
        // Fast path: check if all symbols are cached
        {
            let cache = self.quote_cache.read().await;
            if self.all_cached(&cache, self.symbols.iter().cloned()) {
                let mut response = BatchQuotesResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(symbol) {
                        response
                            .quotes
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        let _fetch_guard = self.quotes_fetch.lock().await;

        // Double-check: another task may have fetched while we waited
        {
            let cache = self.quote_cache.read().await;
            if self.all_cached(&cache, self.symbols.iter().cloned()) {
                let mut response = BatchQuotesResponse::with_capacity(self.symbols.len());
                for symbol in &self.symbols {
                    if let Some(entry) = cache.get(symbol) {
                        response
                            .quotes
                            .push(symbol.to_string(), entry.value.clone());
                    }
                }
                return Ok(response);
            }
        }

        let (batchable, rejected) = super::batchable(&self.symbols);
        let requested = spellings(&self.symbols);
        let mut response = BatchQuotesResponse::with_capacity(self.symbols.len());
        for (symbol, error) in rejected {
            response.errors.push(symbol, error);
        }
        if batchable.is_empty() {
            return Ok(response.in_symbol_order(&self.symbols));
        }
        let symbol_strings: Vec<String> = distinct(&batchable, &requested)
            .iter()
            .map(|s| s.to_string())
            .collect();

        // Fire logo fetch in parallel with quote fetch
        let (quote_data, logos) = tokio::join!(
            self.fetch_quotes_batch(&symbol_strings, &mut response),
            self.fetch_logos(&symbol_strings)
        );
        let quote_data = quote_data?;
        let cacheable = logos.is_some();
        let logo_map = logos.unwrap_or_default();

        for (symbol, summary) in quote_data {
            let (logo_url, company_logo_url) = logo_map
                .get(&*ticker_key(&symbol))
                .cloned()
                .unwrap_or_default();
            let quote = Quote::from_response(&summary, logo_url, company_logo_url);
            let key = match requested.get(&SameTicker(&symbol)) {
                Some(&requested) if requested != symbol => requested.to_string(),
                _ => symbol,
            };
            response.quotes.push(key, quote);
        }

        // Translate before caching so cached quotes are already localized
        // and repeat reads don't re-run the translation backend.
        #[cfg(feature = "translation")]
        self.translate_response(&mut response).await?;

        answer_other_spellings(
            &self.symbols,
            &requested,
            &mut response.quotes,
            &mut response.errors,
        );

        if self.cache_mode.enabled() && cacheable {
            let mut cache = self.quote_cache.write().await;
            for (symbol, quote) in &response.quotes {
                self.cache_insert(&mut cache, symbol.as_str().into(), quote.clone());
            }
        }

        let present: std::collections::HashSet<&str> = response
            .quotes
            .keys()
            .chain(response.errors.keys())
            .map(String::as_str)
            .collect();
        let missing: Vec<String> = self
            .symbols
            .iter()
            .filter(|symbol| !present.contains(&***symbol))
            .map(|symbol| symbol.to_string())
            .collect();
        for symbol in missing {
            response.errors.push(
                symbol,
                SymbolError::not_found("Symbol not found in response"),
            );
        }

        Ok(response.in_symbol_order(&self.symbols))
    }

    /// Logo and company logo URLs by ticker key, empty unless logos are enabled
    /// and a Yahoo session is configured. `None` when the logo fetch failed.
    async fn fetch_logos(
        &self,
        symbols: &[String],
    ) -> Option<HashMap<String, (Option<String>, Option<String>)>> {
        if !self.include_logo {
            return Some(HashMap::new());
        }
        // Logos are Yahoo-only
        if session_of(&self.providers).is_err() {
            return Some(HashMap::new());
        }
        let client = client_of(&self.providers).await.ok()?;
        let syms_ref: Vec<&str> = symbols.iter().map(String::as_str).collect();
        finance_query_yahoo::adapters::yahoo::quote::quotes::fetch_with_fields(
            &client,
            &syms_ref,
            Some(&["logoUrl", "companyLogoUrl"]),
            true,
            true,
        )
        .await
        .ok()
        .and_then(|l| l.get("quoteResponse")?.get("result")?.as_array().cloned())
        .map(|results| {
            results
                .iter()
                .filter_map(|r| {
                    let symbol = ticker_key(r.get("symbol")?.as_str()?).into_owned();
                    let logo_url = r.get("logoUrl").and_then(|v| v.as_str()).map(String::from);
                    let company_logo_url = r
                        .get("companyLogoUrl")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    Some((symbol, (logo_url, company_logo_url)))
                })
                .collect()
        })
    }

    /// One routed batch quote call, falling back to per-symbol fetches unless every
    /// provider tried was rate-limited or refused the credentials.
    async fn fetch_quotes_batch(
        &self,
        symbols: &[String],
        response: &mut BatchQuotesResponse,
    ) -> Result<Vec<(String, QuoteSummaryResponse)>> {
        let recoverable = AtomicBool::new(false);
        let batch = self
            .providers
            .fetch(Capability::QUOTE, |p| {
                let p = p.clone();
                let recoverable = &recoverable;
                async move {
                    let syms_ref: Vec<&str> = symbols.iter().map(String::as_str).collect();
                    let result = p
                        .as_quote()
                        .ok_or_else(|| p.not_supported(crate::providers::Operation::QuotesBatch))?
                        .fetch_quotes_batch(&syms_ref)
                        .await;
                    if result.as_ref().is_err_and(|e| !super::halts_batch(e)) {
                        recoverable.store(true, Ordering::Relaxed);
                    }
                    result
                }
            })
            .await;
        match batch {
            Ok(data) => Ok(data),
            Err(e) if super::halts_batch(&e) && !recoverable.load(Ordering::Relaxed) => Err(e),
            Err(_) => Ok(self.fetch_quotes_per_symbol(symbols, response).await),
        }
    }

    /// Fallback for when no provider supports `fetch_quotes_batch`.
    /// Fetches each symbol individually; failures go into `response.errors`.
    async fn fetch_quotes_per_symbol(
        &self,
        symbols: &[String],
        response: &mut BatchQuotesResponse,
    ) -> Vec<(String, QuoteSummaryResponse)> {
        let futures: Vec<_> = symbols
            .iter()
            .map(|sym| {
                let providers = Arc::clone(&self.providers);
                let sym = sym.clone();
                async move {
                    let result = fetch_single_quote(&providers, &sym).await;
                    (sym, result)
                }
            })
            .collect();

        let results: Vec<_> = stream::iter(futures)
            .buffer_unordered(self.max_concurrency)
            .collect()
            .await;

        let mut successes = Vec::new();
        for (sym, result) in results {
            match result {
                Ok(resp) => successes.push((sym, resp)),
                Err(e) => {
                    response.errors.insert(sym, (&e).into());
                }
            }
        }
        successes
    }

    /// Get a specific quote by symbol (from cache or fetch all); `symbol` matches
    /// the handle's symbols case-insensitively.
    ///
    /// A symbol that fails the batch for a reason other than not found is
    /// fetched again on its own, and that request's error is returned.
    pub async fn quote<F>(&self, symbol: &str) -> Result<Quote<F>>
    where
        F: Format,
        Quote<Both>: Into<Quote<F>>,
    {
        let symbol = self.resolve_symbol(symbol);
        {
            let cache = self.quote_cache.read().await;
            if let Some(entry) = cache.get(symbol)
                && self.is_cache_fresh(Some(entry))
            {
                return Ok(entry.value.clone().into());
            }
        }

        let response = self.quotes().await?;

        if let Some(quote) = response.quotes.get(symbol) {
            return Ok(quote.clone().into());
        }
        match response.errors.get(symbol) {
            Some(e) if e.category != ErrorCategory::NotFound => {
                self.refetch_quote(symbol).await.map(Into::into)
            }
            error => Err(FinanceError::symbol_not_found(
                symbol,
                error.map_or_else(|| "Symbol not found".to_string(), |e| e.message.clone()),
            )),
        }
    }

    /// Fetch one symbol on its own and cache it as [`quotes`](Self::quotes) does.
    async fn refetch_quote(&self, symbol: &str) -> Result<Quote> {
        let symbols = [symbol.to_string()];
        let (summary, logos) = tokio::join!(
            fetch_single_quote(&self.providers, symbol),
            self.fetch_logos(&symbols)
        );
        let cacheable = logos.is_some();
        let (logo_url, company_logo_url) = logos
            .and_then(|mut logos| logos.remove(&*ticker_key(symbol)))
            .unwrap_or_default();
        let quote = Quote::from_response(&summary?, logo_url, company_logo_url);
        #[cfg(feature = "translation")]
        let quote = {
            let mut quote = quote;
            self.translate_response(&mut quote).await?;
            quote
        };
        if self.cache_mode.enabled() && cacheable {
            let mut cache = self.quote_cache.write().await;
            self.cache_insert(&mut cache, symbol.into(), quote.clone());
        }
        Ok(quote)
    }
}

async fn fetch_single_quote(providers: &ProviderSet, symbol: &str) -> Result<QuoteSummaryResponse> {
    providers
        .fetch(Capability::QUOTE, |p| {
            let symbol = symbol.to_string();
            let p = p.clone();
            async move {
                p.as_quote()
                    .ok_or_else(|| p.not_supported(crate::providers::Operation::Quote))?
                    .fetch_quote(&symbol)
                    .await
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_quotes_as_converts_by_move_and_keeps_errors() {
        let mut response = BatchQuotesResponse::with_capacity(2);
        let summary = crate::init!(QuoteSummaryResponse {
            symbol: "AAPL".into(),
            ..Default::default()
        });
        response
            .quotes
            .insert("AAPL".into(), Quote::from_response(&summary, None, None));
        response
            .errors
            .insert("BAD".into(), SymbolError::not_found("not found"));

        let raw: BatchQuotesAs<Raw> = response.into_format();
        assert_eq!(raw.success_count(), 1);
        assert_eq!(raw.error_count(), 1);
        assert!(!raw.all_successful());
        assert_eq!(raw.quotes["AAPL"].symbol, "AAPL");
    }

    #[tokio::test]
    async fn case_variants_share_one_quote_request() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::batch_not_entitled();
        let tickers = Tickers::builder(["aapl", "MSFT", "AAPL"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        for _ in 0..2 {
            let response = tickers.quotes().await.unwrap();
            let keys: Vec<_> = response.quotes.keys().collect();
            assert_eq!(keys, ["aapl", "MSFT", "AAPL"], "{:?}", response.errors);
            assert!(response.errors.is_empty());
        }
        assert_eq!(provider.quotes(), 2);
    }

    #[tokio::test]
    async fn a_preferred_share_and_its_uppercase_ticker_are_asked_apart() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::failing_quote("TPC");
        let tickers = Tickers::builder(["TpC", "TPC"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let response = tickers.quotes().await.unwrap();

        assert_eq!(provider.quotes(), 2);
        assert!(response.quotes.contains_key("TpC"), "{:?}", response.errors);
        assert!(!response.quotes.contains_key("TPC"));
        assert!(response.errors.contains_key("TPC"));
        assert!(!response.errors.contains_key("TpC"));
    }

    #[tokio::test]
    async fn case_variants_share_a_quote_failure() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::failing_quote("AAPL");
        let tickers = Tickers::builder(["aapl", "AAPL"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let response = tickers.quotes().await.unwrap();

        let keys: Vec<_> = response.errors.keys().collect();
        assert_eq!(keys, ["aapl", "AAPL"]);
        assert_eq!(response.errors["aapl"], response.errors["AAPL"]);
        assert_eq!(provider.quotes(), 1);
    }

    #[tokio::test]
    async fn a_plan_gated_batch_falls_back_to_single_quotes() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::batch_not_entitled();
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let response = tickers.quotes().await.unwrap();

        assert_eq!(response.success_count(), 2);
        assert_eq!(provider.quotes(), 2);
    }

    #[cfg(feature = "alphavantage")]
    #[tokio::test]
    async fn a_rate_limit_from_a_later_provider_still_falls_back() {
        use finance_query_base::support::mock::{CountingProvider, RateLimitedQuotes, quote_route};

        let yahoo = CountingProvider::failing_batch(|| FinanceError::server(500, "batch failed"));
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(quote_route(vec![
                Arc::clone(&yahoo) as _,
                Arc::new(RateLimitedQuotes),
            ]))
            .build()
            .await
            .unwrap();

        let response = tickers.quotes().await.unwrap();

        assert_eq!(response.success_count(), 2);
        assert_eq!(yahoo.quotes(), 2);
    }

    #[tokio::test]
    async fn a_symbol_with_a_comma_is_a_per_symbol_error() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL,MSFT", "GOOG"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let response = tickers.quotes().await.unwrap();

        assert_eq!(response.quotes.keys().collect::<Vec<_>>(), ["GOOG"]);
        assert_eq!(
            response.errors["AAPL,MSFT"].category,
            ErrorCategory::Validation
        );
        assert_eq!(provider.quotes(), 1);
    }

    #[tokio::test]
    async fn quotes_whose_logo_fetch_failed_are_not_cached() {
        use crate::providers::{Extensions, Fetch, ProviderAdapter, Routes};
        use finance_query_base::config::ClientConfig;
        use finance_query_base::support::mock::CountingProvider;
        use finance_query_yahoo::adapters::yahoo::session::LazySession;

        let provider = CountingProvider::new();
        let unreachable = ClientConfig {
            origin: Some("http://127.0.0.1:9".into()),
            ..ClientConfig::default()
        };
        let mut extensions = Extensions::new();
        extensions.insert(Arc::new(LazySession::new(unreachable)));
        let adapters: Vec<Arc<dyn ProviderAdapter>> = vec![Arc::clone(&provider) as _];
        let set =
            ProviderSet::new(adapters, Routes::new(Fetch::Sequential)).with_extensions(extensions);
        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(Arc::new(set))
            .logo()
            .build()
            .await
            .unwrap();

        tickers.quotes().await.unwrap();
        tickers.quotes().await.unwrap();

        assert_eq!(provider.quotes(), 2, "a quote without its logo was cached");
    }

    #[test]
    fn default_batch_quotes_are_empty_in_any_format() {
        assert!(BatchQuotesResponse::default().all_successful());
        assert_eq!(BatchQuotesAs::<Raw>::default().success_count(), 0);
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_tickers_quotes() {
        let tickers = Tickers::new(["AAPL", "MSFT", "GOOGL"]).await.unwrap();
        let result = tickers.quotes().await.unwrap();

        assert!(result.success_count() > 0);
    }
}
