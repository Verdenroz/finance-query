use super::Tickers;
use crate::error::{FinanceError, Result};
use crate::format::{Both, Raw};
use crate::models::format::Format;
use crate::models::quote::{Quote, QuoteSummaryResponse};
use crate::providers::Capability;
use crate::tickers::SymbolError;
use finance_query_yahoo::adapters::yahoo::session::client_of;
use futures::stream::{self, StreamExt};
use std::collections::HashMap;
use std::sync::Arc;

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

/// Per-symbol requests repeat a throttled or unauthorized batch's failure once per symbol.
/// A plan that lacks only the batch endpoint ([`FinanceError::NotEntitled`]) still falls back.
fn falls_back_per_symbol(error: &FinanceError) -> bool {
    !matches!(
        error,
        FinanceError::RateLimited { .. } | FinanceError::AuthenticationFailed { .. }
    )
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
    /// authentication error, which is returned as is.
    ///
    /// Use [`TickersBuilder::logo()`](super::TickersBuilder::logo) to enable logo fetching
    /// for this tickers instance.
    pub async fn quotes(&self) -> Result<BatchQuotesResponse> {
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

        let symbol_strings: Vec<String> = self.symbols.iter().map(|s| s.to_string()).collect();
        let mut response = BatchQuotesResponse::with_capacity(self.symbols.len());

        let (quote_data, logos) = if self.include_logo {
            // Fire logo fetch in parallel with quote fetch; logos are Yahoo-only
            let providers_logo = Arc::clone(&self.providers);
            let syms_logo = symbol_strings.clone();
            let logo_future = async move {
                if let Ok(client) = client_of(&providers_logo).await {
                    let syms_ref: Vec<&str> = syms_logo.iter().map(String::as_str).collect();
                    finance_query_yahoo::adapters::yahoo::quote::quotes::fetch_with_fields(
                        &client,
                        &syms_ref,
                        Some(&["logoUrl", "companyLogoUrl"]),
                        true,
                        true,
                    )
                    .await
                    .ok()
                } else {
                    None
                }
            };

            let providers_quote = Arc::clone(&self.providers);
            let syms_quote = symbol_strings.clone();
            let quote_future = async move {
                providers_quote
                    .fetch(Capability::QUOTE, |p| {
                        let syms = syms_quote.clone();
                        let p = p.clone();
                        async move {
                            let syms_ref: Vec<&str> = syms.iter().map(String::as_str).collect();
                            p.as_quote()
                                .ok_or_else(|| {
                                    p.not_supported(crate::providers::Operation::QuotesBatch)
                                })?
                                .fetch_quotes_batch(&syms_ref)
                                .await
                        }
                    })
                    .await
            };

            let (batch_result, logo_result) = tokio::join!(quote_future, logo_future);
            let quote_data = match batch_result {
                Ok(data) => data,
                Err(e) if !falls_back_per_symbol(&e) => return Err(e),
                Err(_) => {
                    self.fetch_quotes_per_symbol(&symbol_strings, &mut response)
                        .await
                }
            };
            (quote_data, logo_result)
        } else {
            let providers = Arc::clone(&self.providers);
            let syms = symbol_strings.clone();
            let batch_result = providers
                .fetch(Capability::QUOTE, |p| {
                    let syms = syms.clone();
                    let p = p.clone();
                    async move {
                        let syms_ref: Vec<&str> = syms.iter().map(String::as_str).collect();
                        p.as_quote()
                            .ok_or_else(|| {
                                p.not_supported(crate::providers::Operation::QuotesBatch)
                            })?
                            .fetch_quotes_batch(&syms_ref)
                            .await
                    }
                })
                .await;
            let data = match batch_result {
                Ok(data) => data,
                Err(e) if !falls_back_per_symbol(&e) => return Err(e),
                Err(_) => {
                    self.fetch_quotes_per_symbol(&symbol_strings, &mut response)
                        .await
                }
            };
            (data, None)
        };

        let logo_map: HashMap<String, (Option<String>, Option<String>)> = logos
            .and_then(|l| l.get("quoteResponse")?.get("result")?.as_array().cloned())
            .map(|results| {
                results
                    .iter()
                    .filter_map(|r| {
                        let symbol = r.get("symbol")?.as_str()?.to_string();
                        let logo_url = r.get("logoUrl").and_then(|v| v.as_str()).map(String::from);
                        let company_logo_url = r
                            .get("companyLogoUrl")
                            .and_then(|v| v.as_str())
                            .map(String::from);
                        Some((symbol, (logo_url, company_logo_url)))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let requested: HashMap<String, &str> = self
            .symbols
            .iter()
            .map(|symbol| (symbol.to_ascii_uppercase(), &**symbol))
            .collect();

        for (symbol, summary) in quote_data {
            let logo_url = logo_map.get(&symbol).and_then(|(l, _)| l.clone());
            let company_logo_url = logo_map.get(&symbol).and_then(|(_, c)| c.clone());
            let quote = Quote::from_response(&summary, logo_url, company_logo_url);
            let key = requested
                .get(&symbol.to_ascii_uppercase())
                .map_or(symbol, |requested| requested.to_string());
            response.quotes.push(key, quote);
        }

        // Translate before caching so cached quotes are already localized
        // and repeat reads don't re-run the translation backend.
        #[cfg(feature = "translation")]
        self.translate_response(&mut response).await?;

        if self.cache_mode.enabled() {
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
                    let result = providers
                        .fetch(Capability::QUOTE, |p| {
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
                        .await;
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

    /// Get a specific quote by symbol (from cache or fetch all)
    pub async fn quote<F>(&self, symbol: &str) -> Result<Quote<F>>
    where
        F: Format,
        Quote<Both>: Into<Quote<F>>,
    {
        {
            let cache = self.quote_cache.read().await;
            if let Some(entry) = cache.get(symbol)
                && self.is_cache_fresh(Some(entry))
            {
                return Ok(entry.value.clone().into());
            }
        }

        let response = self.quotes().await?;

        response
            .quotes
            .get(symbol)
            .cloned()
            .map(Into::into)
            .ok_or_else(|| {
                FinanceError::symbol_not_found(
                    symbol,
                    response
                        .errors
                        .get(symbol)
                        .map_or_else(|| "Symbol not found".to_string(), |e| e.message.clone()),
                )
            })
    }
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
