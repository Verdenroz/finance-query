//! Tickers implementation for batch operations on multiple symbols.
//!
//! Optimizes data fetching by using batch endpoints and concurrent requests.

use super::macros::define_batch_response;
use crate::ClientHandle;
use crate::constants::{Frequency, Interval, Region, StatementType, TimeRange};
use crate::error::Result;
#[cfg(any(feature = "backtesting", feature = "indicators"))]
use crate::indicators;
use crate::models::chart::events::ChartEvents;
use crate::models::chart::spark::Spark;
use crate::models::chart::{CapitalGain, Chart, Dividend, Split};
use crate::models::corporate::news::News;
use crate::models::corporate::recommendation::Recommendation;
use crate::models::fundamentals::FinancialStatement;
use crate::models::options::Options;
use crate::models::quote::Quote;
use crate::providers::{
    Fetch, Provider, ProviderSet, REGISTRY, Routes, build_providers, shared_yahoo_set,
};
use chrono::NaiveDate;
use finance_query_base::support::cache::{CacheEntry, CacheMode};
use finance_query_base::support::config::ClientConfig;
use finance_query_yahoo::adapters::yahoo::session::session_of;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

#[cfg(any(feature = "backtesting", feature = "indicators"))]
mod analysis;
mod charts;
mod corporate;
mod fundamentals;
mod membership;
mod quotes;
mod spellings;

#[cfg(feature = "backtesting")]
pub use analysis::BatchBacktestResponse;
pub use corporate::BatchCalendarResponse;
pub use quotes::{BatchQuotesAs, BatchQuotesResponse};

// Type aliases: MapCache wraps values in CacheEntry for TTL support.
type MapCache<K, V> = RwLock<HashMap<K, CacheEntry<V>>>;
type ChartCacheKey = (Arc<str>, Interval, TimeRange);
type QuoteCache = MapCache<Arc<str>, Quote>;
type ChartCache = MapCache<ChartCacheKey, Chart>;
type EventsCache = MapCache<Arc<str>, ChartEvents>;
type FinancialsCache = MapCache<(Arc<str>, StatementType, Frequency), FinancialStatement>;
type NewsCache = MapCache<Arc<str>, Vec<News>>;
type RecommendationsCache = MapCache<(Arc<str>, u32), Recommendation>;
type OptionsCache = MapCache<(Arc<str>, Option<NaiveDate>), Options>;
type SparkCacheKey = (Arc<str>, Interval, TimeRange);
type SparkCache = MapCache<SparkCacheKey, Spark>;
#[cfg(feature = "indicators")]
type IndicatorsCache = MapCache<(Arc<str>, Interval, TimeRange), indicators::IndicatorsSummary>;

// Fetch guards for request deduplication: prevent concurrent duplicate fetches
type FetchGuard = Arc<tokio::sync::Mutex<()>>;
type FetchGuardMap<K> = Arc<RwLock<HashMap<K, FetchGuard>>>;

// Generate all batch response types
define_batch_response! {
    /// Response containing charts for multiple symbols.
    BatchChartsResponse => charts: Chart
}

define_batch_response! {
    /// Response containing spark data for multiple symbols.
    ///
    /// Spark data is optimized for sparkline rendering with only close prices.
    /// Unlike charts, spark data is fetched in batch requests of up to 20 symbols.
    BatchSparksResponse => sparks: Spark
}

define_batch_response! {
    /// Response containing dividends for multiple symbols.
    BatchDividendsResponse => dividends: Vec<Dividend>
}

define_batch_response! {
    /// Response containing splits for multiple symbols.
    BatchSplitsResponse => splits: Vec<Split>
}

define_batch_response! {
    /// Response containing capital gains for multiple symbols.
    BatchCapitalGainsResponse => capital_gains: Vec<CapitalGain>
}

define_batch_response! {
    /// Response containing financial statements for multiple symbols.
    BatchFinancialsResponse => financials: FinancialStatement
}

define_batch_response! {
    /// Response containing news articles for multiple symbols.
    BatchNewsResponse => news: Vec<News>
}

define_batch_response! {
    /// Response containing recommendations for multiple symbols.
    BatchRecommendationsResponse => recommendations: Recommendation
}

define_batch_response! {
    /// Response containing options chains for multiple symbols.
    BatchOptionsResponse => options: Options
}

#[cfg(feature = "indicators")]
define_batch_response! {
    /// Response containing technical indicators for multiple symbols.
    BatchIndicatorsResponse => indicators: indicators::IndicatorsSummary
}

/// A throttled or unauthorized batch call fails the same way for every further request.
fn halts_batch(error: &crate::FinanceError) -> bool {
    matches!(
        error,
        crate::FinanceError::RateLimited { .. } | crate::FinanceError::AuthenticationFailed { .. }
    )
}

/// `symbol` trimmed, or `None` when it is blank.
fn listed_symbol(symbol: impl Into<String>) -> Option<Arc<str>> {
    let symbol = symbol.into();
    let trimmed = symbol.trim();
    (!trimmed.is_empty()).then(|| Arc::from(trimmed))
}

type RejectedSymbol = (String, crate::tickers::SymbolError);

/// Splits `symbols` into those a comma-joined batch request can carry and an
/// error for each one holding a comma, which upstream would read as several.
fn batchable(symbols: &[Arc<str>]) -> (Cow<'_, [Arc<str>]>, Vec<RejectedSymbol>) {
    if !symbols.iter().any(|s| s.contains(',')) {
        return (Cow::Borrowed(symbols), Vec::new());
    }
    let error = crate::tickers::SymbolError::from(&crate::FinanceError::invalid_parameter(
        "symbol",
        "must not contain a comma",
    ));
    let (commas, batchable): (Vec<_>, Vec<_>) =
        symbols.iter().cloned().partition(|s| s.contains(','));
    let errors = commas
        .into_iter()
        .map(|s| (s.to_string(), error.clone()))
        .collect();
    (Cow::Owned(batchable), errors)
}

/// Default maximum concurrent requests for batch operations.
const DEFAULT_MAX_CONCURRENCY: usize = 10;

/// Builder for Tickers
///
/// The connection setters [`region`](Self::region), [`lang`](Self::lang),
/// [`region_code`](Self::region_code), [`timeout`](Self::timeout) and
/// [`proxy`](Self::proxy) configure the session this builder creates. A
/// builder from `Providers::tickers` or one given a session through
/// [`client`](Self::client) creates none, so `build` returns
/// [`FinanceError::InvalidParameter`](crate::FinanceError::InvalidParameter)
/// naming the setter when one is combined with them. Configure such handles
/// on `ProvidersBuilder` or on the handle the session came from.
pub struct TickersBuilder {
    symbols: Vec<Arc<str>>,
    config: ClientConfig,
    config_setter: Option<&'static str>,
    shared_client: Option<ClientHandle>,
    injected_providers: Option<Arc<ProviderSet>>,
    max_concurrency: usize,
    cache_mode: CacheMode,
    include_logo: bool,
    #[cfg(feature = "translation")]
    translate_to: Option<crate::translation::Lang>,
}

impl TickersBuilder {
    fn new<S, I>(symbols: I) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        Self {
            symbols: {
                let mut seen = std::collections::HashSet::new();
                symbols
                    .into_iter()
                    .filter_map(listed_symbol)
                    .filter(|s| seen.insert(Arc::clone(s)))
                    .collect()
            },
            config: finance_query_yahoo::adapters::yahoo::client::ambient_config(),
            config_setter: None,
            shared_client: None,
            injected_providers: None,
            max_concurrency: DEFAULT_MAX_CONCURRENCY,
            cache_mode: CacheMode::default(),
            include_logo: false,
            #[cfg(feature = "translation")]
            translate_to: None,
        }
    }

    /// Set the region (automatically sets correct lang and region code)
    pub fn region(mut self, region: Region) -> Self {
        self.config.lang = region.lang().to_string();
        self.config.region = region.region().to_string();
        self.config_setter = Some("region");
        self
    }

    /// Set the language code sent to the provider (e.g., "en-US", "ja-JP", "de-DE").
    ///
    /// This is a request hint only: it never translates response text. See
    /// `translate_to` (requires the `translation` feature) for translation.
    pub fn lang(mut self, lang: impl Into<String>) -> Self {
        self.config.lang = lang.into();
        self.config_setter = Some("lang");
        self
    }

    /// Set the region code (e.g., "US", "JP", "DE")
    pub fn region_code(mut self, region: impl Into<String>) -> Self {
        self.config.region = region.into();
        self.config_setter = Some("region_code");
        self
    }

    /// Set the HTTP request timeout
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.config.timeout = timeout;
        self.config_setter = Some("timeout");
        self
    }

    /// Set the proxy URL
    pub fn proxy(mut self, proxy: impl Into<String>) -> Self {
        self.config.proxy = Some(proxy.into());
        self.config_setter = Some("proxy");
        self
    }

    /// Set the maximum number of concurrent requests for batch operations.
    ///
    /// Controls how many HTTP requests run in parallel when methods like
    /// `charts()`, `financials()`, or `news()` fetch data for each symbol.
    /// Default is 10.
    ///
    /// Lower values reduce the risk of rate limiting from Yahoo Finance.
    /// Higher values increase throughput for large symbol lists. Zero makes
    /// [`build`](Self::build) fail with
    /// [`FinanceError::InvalidParameter`](crate::FinanceError::InvalidParameter).
    pub fn max_concurrency(mut self, n: usize) -> Self {
        self.max_concurrency = n;
        self
    }

    /// Cache responses for `ttl` instead of the default 60 seconds.
    ///
    /// Responses are reused until the TTL expires; stale entries are evicted
    /// on a later write.
    ///
    /// # Example
    ///
    /// ```no_run
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// use finance_query::Tickers;
    /// use std::time::Duration;
    ///
    /// let tickers = Tickers::builder(["AAPL", "MSFT"])
    ///     .cache(Duration::from_secs(30))
    ///     .build()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn cache(mut self, ttl: Duration) -> Self {
        self.cache_mode = CacheMode::Ttl(ttl);
        self
    }

    /// Cache responses for the handle's lifetime instead of the default 60
    /// seconds.
    pub fn cache_forever(mut self) -> Self {
        self.cache_mode = CacheMode::Lifetime;
        self
    }

    /// Disable caching: every call fetches fresh data.
    ///
    /// By default a `Tickers` handle caches each response for 60 seconds,
    /// so repeated calls within that window reuse one fetch.
    pub fn no_cache(mut self) -> Self {
        self.cache_mode = CacheMode::Off;
        self
    }

    /// Include company logo URLs in quote responses.
    ///
    /// When enabled, `quotes()` will fetch logo URLs in parallel with the
    /// quote batch request, adding a small extra request. When that request
    /// fails, the quotes come back without logos and are not cached.
    pub fn logo(mut self) -> Self {
        self.include_logo = true;
        self
    }

    /// Translate the human-readable text fields of quote and news responses
    /// into `lang`.
    ///
    /// Nothing is translated unless this is called. A translation failure
    /// fails the call that fetched the response.
    #[cfg(feature = "translation")]
    pub fn translate_to(mut self, lang: crate::translation::Lang) -> Self {
        self.translate_to = Some(lang);
        self
    }

    /// Pre-inject a shared provider set (used by `Providers::tickers`).
    ///
    /// Not part of the stable API, no semver guarantees.
    #[doc(hidden)]
    pub fn with_provider_set(mut self, set: Arc<ProviderSet>) -> Self {
        self.injected_providers = Some(set);
        self
    }

    /// Share an existing authenticated session instead of creating a new one.
    ///
    /// Avoids redundant auth handshakes when combining `Tickers` with other
    /// `Ticker` instances. Obtain a handle from any existing `Ticker` or
    /// `Tickers` via `.client_handle()`.
    ///
    /// The shared session keeps its own configuration, so `build` rejects this
    /// combined with `region`, `lang`, `region_code`, `timeout` or `proxy`.
    pub fn client(mut self, handle: ClientHandle) -> Self {
        self.shared_client = Some(handle);
        self
    }

    /// Build the Tickers instance
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`](crate::FinanceError::InvalidParameter)
    /// when `max_concurrency` is zero, when a connection setter is combined
    /// with a provider set from `Providers::tickers` or a shared
    /// [`client`](Self::client), or when both of those are given.
    pub async fn build(self) -> Result<Tickers> {
        if self.max_concurrency == 0 {
            return Err(crate::FinanceError::invalid_parameter(
                "max_concurrency",
                "must be at least 1",
            ));
        }
        crate::ticker::check_connection_setters(
            self.config_setter,
            self.injected_providers.is_some(),
            self.shared_client.is_some(),
        )?;
        let providers = if let Some(set) = self.injected_providers {
            set
        } else if let Some(handle) = self.shared_client {
            Arc::new(shared_yahoo_set(handle.0))
        } else {
            Arc::new(
                build_providers(
                    &[Provider::Yahoo],
                    Vec::new(),
                    &self.config,
                    Routes::new(Fetch::Sequential),
                    REGISTRY,
                )
                .await?,
            )
        };

        Ok(Tickers {
            symbols: self.symbols,
            providers,
            max_concurrency: self.max_concurrency,
            cache_mode: self.cache_mode,
            include_logo: self.include_logo,
            #[cfg(feature = "translation")]
            translate_lang: self.translate_to,
            quote_cache: Default::default(),
            chart_cache: Default::default(),
            events_cache: Default::default(),
            financials_cache: Default::default(),
            news_cache: Default::default(),
            recommendations_cache: Default::default(),
            options_cache: Default::default(),
            spark_cache: Default::default(),
            #[cfg(feature = "indicators")]
            indicators_cache: Default::default(),

            // Initialize fetch guards for request deduplication
            quotes_fetch: Arc::new(tokio::sync::Mutex::new(())),
            events_fetch: Arc::new(tokio::sync::Mutex::new(())),
            charts_fetch: Default::default(),
            financials_fetch: Default::default(),
            news_fetch: Arc::new(tokio::sync::Mutex::new(())),
            recommendations_fetch: Default::default(),
            options_fetch: Default::default(),
            spark_fetch: Default::default(),
            #[cfg(feature = "indicators")]
            indicators_fetch: Default::default(),
        })
    }
}

/// Multi-symbol ticker for efficient batch operations.
///
/// `Tickers` optimizes data fetching for multiple symbols by:
/// - Using batch endpoints where available (e.g., /v7/finance/quote)
/// - Fetching concurrently when batch endpoints don't exist
/// - Sharing a single authenticated client across all symbols
/// - Caching results per symbol
///
/// # Example
///
/// ```no_run
/// use finance_query::Tickers;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Create tickers for multiple symbols
/// let tickers = Tickers::new(["AAPL", "MSFT", "GOOGL"]).await?;
///
/// // Batch fetch all quotes (single API call)
/// let quotes = tickers.quotes().await?;
/// for (symbol, quote) in &quotes.quotes {
///     let price = quote.regular_market_price.as_ref().and_then(|v| v.raw).unwrap_or(0.0);
///     println!("{}: ${:.2}", symbol, price);
/// }
///
/// // Fetch charts concurrently
/// use finance_query::{Interval, TimeRange};
/// let charts = tickers.charts(Interval::OneDay, TimeRange::OneMonth).await?;
/// # Ok(())
/// # }
/// ```
pub struct Tickers {
    symbols: Vec<Arc<str>>,
    providers: Arc<ProviderSet>,
    max_concurrency: usize,
    cache_mode: CacheMode,
    include_logo: bool,
    #[cfg(feature = "translation")]
    translate_lang: Option<crate::translation::Lang>,
    quote_cache: QuoteCache,
    chart_cache: ChartCache,
    events_cache: EventsCache,
    financials_cache: FinancialsCache,
    news_cache: NewsCache,
    recommendations_cache: RecommendationsCache,
    options_cache: OptionsCache,
    spark_cache: SparkCache,
    #[cfg(feature = "indicators")]
    indicators_cache: IndicatorsCache,

    // Fetch guards prevent duplicate concurrent requests
    quotes_fetch: FetchGuard,
    events_fetch: FetchGuard,
    charts_fetch: FetchGuardMap<(Interval, TimeRange)>,
    financials_fetch: FetchGuardMap<(StatementType, Frequency)>,
    news_fetch: FetchGuard,
    recommendations_fetch: FetchGuardMap<u32>,
    options_fetch: FetchGuardMap<Option<NaiveDate>>,
    spark_fetch: FetchGuardMap<(Interval, TimeRange)>,
    #[cfg(feature = "indicators")]
    indicators_fetch: FetchGuardMap<(Interval, TimeRange)>,
}

impl std::fmt::Debug for Tickers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tickers")
            .field("symbols", &self.symbols)
            .field("max_concurrency", &self.max_concurrency)
            .field("cache_mode", &self.cache_mode)
            .finish_non_exhaustive()
    }
}

impl Tickers {
    /// Creates new tickers with default configuration
    ///
    /// Symbols are trimmed, and blank or repeated entries are dropped. A handle
    /// left with no symbols sends no request and answers every batch call with
    /// an empty response, except `backtest`, which returns
    /// `BacktestError::InvalidParameter` because a portfolio needs a symbol.
    ///
    /// # Arguments
    ///
    /// * `symbols` - Iterable of stock symbols (e.g., `["AAPL", "MSFT"]`)
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::Tickers;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let tickers = Tickers::new(["AAPL", "MSFT", "GOOGL"]).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn new<S, I>(symbols: I) -> Result<Self>
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        Self::builder(symbols).build().await
    }

    /// Creates a new builder for Tickers
    pub fn builder<S, I>(symbols: I) -> TickersBuilder
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        TickersBuilder::new(symbols)
    }

    /// Returns the symbols this tickers instance manages
    pub fn symbols(&self) -> Vec<&str> {
        self.symbols.iter().map(|s| &**s).collect()
    }

    /// Number of symbols
    pub fn len(&self) -> usize {
        self.symbols.len()
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    /// Returns a handle to the underlying Yahoo Finance session.
    ///
    /// Pass to `Ticker::builder` or other
    /// [`Tickers::builder`] calls via `.client(handle)` to share the
    /// authenticated session without a new auth handshake.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::NoProviderAvailable`](crate::FinanceError::NoProviderAvailable)
    /// if these tickers were created via `Providers` with no Yahoo provider
    /// configured. For session sharing across multiple tickers, prefer
    /// `Providers::tickers` instead.
    pub fn client_handle(&self) -> Result<ClientHandle> {
        session_of(&self.providers).map(ClientHandle)
    }

    /// The handle's own spelling of `symbol` trimmed: an exact match, else one
    /// with the same ticker key (ASCII case aside, a preferred share kept
    /// apart), else `symbol` trimmed.
    fn resolve_symbol<'a>(&'a self, symbol: &'a str) -> &'a str {
        let symbol = symbol.trim();
        spellings::own_spelling(&self.symbols, symbol).unwrap_or(symbol)
    }

    /// Returns `true` if a cache entry exists and is still usable.
    #[inline]
    fn is_cache_fresh<T>(&self, entry: Option<&CacheEntry<T>>) -> bool {
        CacheEntry::is_fresh_entry(entry, self.cache_mode)
    }

    /// Translate a response value when a target language was requested
    /// (no-op otherwise).
    #[cfg(feature = "translation")]
    pub(crate) async fn translate_response<T: crate::translation::Translatable>(
        &self,
        value: &mut T,
    ) -> Result<()> {
        if let Some(lang) = &self.translate_lang {
            crate::translation::translate_with(value, lang).await?;
        }
        Ok(())
    }

    /// Returns `true` if all keys are present and fresh in a map cache.
    fn all_cached<K: Eq + std::hash::Hash, V>(
        &self,
        map: &HashMap<K, CacheEntry<V>>,
        keys: impl Iterator<Item = K>,
    ) -> bool {
        if !self.cache_mode.enabled() {
            return false;
        }
        keys.into_iter()
            .all(|k| map.get(&k).is_some_and(|e| e.is_fresh(self.cache_mode)))
    }

    /// Insert into a map cache, amortizing eviction.
    ///
    /// The eviction threshold scales with the basket size. These caches key one
    /// entry per symbol and `all_cached` only serves a hit when *every* symbol is
    /// fresh, so a fixed cap below the basket size would evict part of the basket
    /// on every pass and the handle would never register a single cache hit.
    #[inline]
    fn cache_insert<K: Eq + std::hash::Hash, V>(
        &self,
        map: &mut HashMap<K, CacheEntry<V>>,
        key: K,
        value: V,
    ) {
        finance_query_base::support::cache::cache_insert(
            map,
            key,
            value,
            self.cache_mode,
            finance_query_base::support::cache::eviction_threshold_for(self.symbols.len()),
        );
    }

    /// Helper to get or create a fetch guard for a given key.
    ///
    /// Returns the guard from the map, never a locally-created copy that
    /// could diverge under contention.
    async fn get_fetch_guard<K: Clone + Eq + std::hash::Hash>(
        guard_map: &FetchGuardMap<K>,
        key: K,
    ) -> FetchGuard {
        {
            let guards = guard_map.read().await;
            if let Some(guard) = guards.get(&key) {
                return Arc::clone(guard);
            }
        }

        let mut guards = guard_map.write().await;
        Arc::clone(
            guards
                .entry(key)
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::mock::CountingProvider;

    #[tokio::test]
    async fn an_exact_spelling_resolves_to_itself() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["aapl", "AAPL"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();

        assert_eq!(tickers.resolve_symbol("AAPL"), "AAPL");
        assert_eq!(tickers.resolve_symbol("aapl"), "aapl");
        assert_eq!(tickers.resolve_symbol("Aapl"), "aapl");
    }

    #[tokio::test]
    async fn a_preferred_share_never_resolves_to_its_uppercase_ticker() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let build = |symbols: [&'static str; 2]| async move {
            Tickers::builder(symbols)
                .with_provider_set(provider_set(CountingProvider::new()))
                .build()
                .await
                .unwrap()
        };
        let preferred = build(["TpC", "aapl"]).await;
        assert_eq!(preferred.resolve_symbol("TPC"), "TPC");
        assert_eq!(preferred.resolve_symbol("tpc"), "tpc");
        assert_eq!(preferred.resolve_symbol("AAPL"), "aapl");
        let common = build(["TPC", "MSFT"]).await;
        assert_eq!(common.resolve_symbol("TpC"), "TpC");
        assert_eq!(common.resolve_symbol("tpc"), "TPC");
    }

    #[tokio::test]
    async fn default_caches_quotes_across_calls() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let _ = tickers.quotes().await.unwrap();
        let _ = tickers.quotes().await.unwrap();

        assert_eq!(provider.quotes(), 2, "one per symbol, fetched once");
    }

    #[tokio::test]
    async fn no_cache_refetches_quotes() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .no_cache()
            .build()
            .await
            .unwrap();

        let _ = tickers.quotes().await.unwrap();
        let _ = tickers.quotes().await.unwrap();

        assert_eq!(provider.quotes(), 4);
    }

    #[tokio::test]
    async fn concurrent_event_accessors_fetch_once() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL", "MSFT"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let (d, s) = tokio::join!(
            tickers.dividends(TimeRange::OneYear),
            tickers.splits(TimeRange::OneYear)
        );
        assert!(d.is_ok() && s.is_ok());
        assert_eq!(provider.events(), 2, "one event fetch per symbol, not two");
    }

    #[tokio::test]
    async fn calendar_reuses_the_options_cache() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let _ = tickers.options(None).await;
        let before = provider.options();
        let _ = tickers
            .calendar(chrono::Utc::now().date_naive() + chrono::Days::new(30))
            .await;
        assert_eq!(
            provider.options(),
            before,
            "calendar refetched a cached chain"
        );
    }

    async fn chart_keys(tickers: &Tickers) -> Vec<String> {
        let response = tickers
            .charts(Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();
        response.charts.keys().cloned().collect()
    }

    #[tokio::test]
    async fn batch_keys_follow_input_order_fetched_and_cached() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["MSFT", "AAPL", "GOOG"])
            .with_provider_set(provider_set(CountingProvider::slow_chart("MSFT")))
            .build()
            .await
            .unwrap();

        assert_eq!(chart_keys(&tickers).await, ["MSFT", "AAPL", "GOOG"]);
        assert_eq!(chart_keys(&tickers).await, ["MSFT", "AAPL", "GOOG"]);
    }

    #[tokio::test]
    async fn duplicate_symbols_keep_first_occurrence_order() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["MSFT", "AAPL", "MSFT", "GOOG", "AAPL"])
            .with_provider_set(provider_set(CountingProvider::slow_chart("MSFT")))
            .build()
            .await
            .unwrap();

        assert_eq!(chart_keys(&tickers).await, ["MSFT", "AAPL", "GOOG"]);
    }

    #[tokio::test]
    async fn duplicate_input_symbols_are_dropped() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["A", "B", "A"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();

        assert_eq!(tickers.symbols(), ["A", "B"]);
    }

    #[tokio::test]
    async fn symbols_are_trimmed_and_blank_entries_dropped() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let mut tickers = Tickers::builder([" AAPL ", "", "  ", "AAPL"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();
        assert_eq!(tickers.symbols(), ["AAPL"]);

        tickers.add_symbols([" MSFT", "\t", "AAPL "]);
        assert_eq!(tickers.symbols(), ["AAPL", "MSFT"]);
    }

    #[tokio::test]
    async fn untrimmed_symbols_reach_the_trimmed_entries() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let mut tickers = Tickers::builder([" AAPL", "MSFT"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        tickers.quote::<crate::format::Raw>(" AAPL").await.unwrap();
        tickers
            .chart("AAPL ", Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();

        tickers.remove_symbols([" AAPL "]);
        assert_eq!(tickers.symbols(), ["MSFT"]);
        assert!(!tickers.quote_cache.read().await.contains_key("AAPL"));
    }

    async fn empty_tickers(
        symbols: &[&str],
        provider: &Arc<CountingProvider>,
        cache: bool,
    ) -> Tickers {
        let builder = Tickers::builder(symbols.iter().copied()).with_provider_set(
            finance_query_base::support::mock::provider_set(Arc::clone(provider)),
        );
        let builder = if cache { builder } else { builder.no_cache() };
        builder.build().await.unwrap()
    }

    #[tokio::test]
    async fn empty_tickers_answer_every_batch_call_without_a_request() {
        let inputs: [&[&str]; 2] = [&[], &["", " "]];
        for (symbols, cache) in inputs.into_iter().flat_map(|s| [(s, false), (s, true)]) {
            let provider =
                CountingProvider::failing_batch(|| crate::FinanceError::rate_limited(None));
            let tickers = empty_tickers(symbols, &provider, cache).await;
            let (day, month) = (Interval::OneDay, TimeRange::OneMonth);
            let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);

            assert_eq!(tickers.quotes().await.unwrap().success_count(), 0);
            assert_eq!(tickers.charts(day, month).await.unwrap().success_count(), 0);
            assert_eq!(
                tickers
                    .charts_range(day, 0, 1)
                    .await
                    .unwrap()
                    .success_count(),
                0
            );
            assert_eq!(tickers.sparks(day, month).await.unwrap().success_count(), 0);
            assert_eq!(tickers.dividends(month).await.unwrap().success_count(), 0);
            assert_eq!(tickers.splits(month).await.unwrap().success_count(), 0);
            assert_eq!(
                tickers.capital_gains(month).await.unwrap().success_count(),
                0
            );
            let calendar = tickers.calendar(until).await.unwrap();
            assert!(calendar.events.is_empty() && calendar.economic.is_empty());
            let financials = tickers
                .financials(StatementType::Income, Frequency::Annual)
                .await
                .unwrap();
            assert_eq!(financials.success_count(), 0);
            assert_eq!(tickers.news().await.unwrap().success_count(), 0);
            assert_eq!(tickers.similar_symbols(5).await.unwrap().success_count(), 0);
            assert_eq!(tickers.options(None).await.unwrap().success_count(), 0);
            #[cfg(feature = "indicators")]
            assert_eq!(
                tickers
                    .indicators(day, month)
                    .await
                    .unwrap()
                    .success_count(),
                0
            );

            let calls = [
                provider.quotes(),
                provider.charts(),
                provider.news(),
                provider.events(),
                provider.options(),
            ];
            assert_eq!(calls, [0; 5], "{symbols:?} cache {cache}");
            assert!(tickers.quote_cache.read().await.is_empty());

            #[cfg(feature = "backtesting")]
            {
                let backtest = tickers
                    .backtest(day, month, None, |_| {
                        crate::backtesting::SmaCrossover::new(2, 3)
                    })
                    .await;
                assert!(
                    matches!(
                        backtest,
                        Err(crate::backtesting::BacktestError::InvalidParameter { .. })
                    ),
                    "{symbols:?} cache {cache}"
                );
                assert_eq!(provider.charts(), 0);
            }
        }
    }

    #[tokio::test]
    async fn zero_max_concurrency_is_rejected_at_build() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let err = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .max_concurrency(0)
            .build()
            .await
            .unwrap_err();
        assert!(
            matches!(err, crate::FinanceError::InvalidParameter { .. }),
            "{err}"
        );
    }

    #[tokio::test]
    async fn single_symbol_accessors_ignore_case() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let provider = CountingProvider::new();
        let tickers = Tickers::builder(["aapl"])
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        tickers.quote::<crate::format::Raw>("AAPL").await.unwrap();
        tickers.quote::<crate::format::Raw>("Aapl").await.unwrap();
        tickers
            .chart("AAPL", Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();
        tickers
            .chart("aApL", Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();

        assert_eq!(provider.quotes(), 1, "the second quote came from the cache");
        assert_eq!(provider.charts(), 1, "the second chart came from the cache");
    }

    #[tokio::test]
    async fn lang_is_not_validated_at_build() {
        let tickers = Tickers::builder(["AAPL"]).lang("!").build().await;
        assert!(tickers.is_ok());
    }

    async fn rejected_setter(builder: TickersBuilder) -> String {
        match builder.build().await {
            Err(crate::FinanceError::InvalidParameter { param, .. }) => param,
            Err(e) => panic!("expected InvalidParameter, got {e}"),
            Ok(_) => panic!("expected InvalidParameter, got tickers"),
        }
    }

    #[tokio::test]
    async fn connection_setters_with_a_provider_set_fail_to_build() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let injected =
            || Tickers::builder(["AAPL"]).with_provider_set(provider_set(CountingProvider::new()));
        assert_eq!(
            rejected_setter(injected().region(Region::Japan)).await,
            "region"
        );
        assert_eq!(rejected_setter(injected().lang("ja-JP")).await, "lang");
        assert_eq!(
            rejected_setter(injected().region_code("JP")).await,
            "region_code"
        );
        assert_eq!(
            rejected_setter(injected().timeout(Duration::from_secs(1))).await,
            "timeout"
        );
        assert_eq!(
            rejected_setter(injected().proxy("http://127.0.0.1:9")).await,
            "proxy"
        );
    }

    #[tokio::test]
    async fn connection_setters_with_a_shared_client_fail_to_build() {
        let source = Tickers::new(["AAPL"]).await.unwrap();
        let builder = Tickers::builder(["MSFT"])
            .timeout(Duration::from_secs(1))
            .client(source.client_handle().unwrap());
        assert_eq!(rejected_setter(builder).await, "timeout");
    }

    #[tokio::test]
    async fn a_shared_client_with_a_provider_set_fails_to_build() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let handle = Tickers::new(["AAPL"])
            .await
            .unwrap()
            .client_handle()
            .unwrap();
        let builder = Tickers::builder(["MSFT"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .client(handle);
        assert_eq!(rejected_setter(builder).await, "client");
    }

    #[tokio::test]
    async fn handle_options_with_a_provider_set_build() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let tickers = Tickers::builder(["AAPL"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .max_concurrency(2)
            .no_cache()
            .logo()
            .build()
            .await;
        assert!(tickers.is_ok());
    }

    #[tokio::test]
    async fn providers_tickers_builds() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let providers = crate::Providers::from_set(provider_set(CountingProvider::new()));
        assert!(providers.tickers(["AAPL"]).build().await.is_ok());
    }

    #[cfg(feature = "translation")]
    #[tokio::test]
    async fn lang_alone_does_not_translate() {
        let tickers = Tickers::builder(["7203.T"])
            .lang("ja-JP")
            .build()
            .await
            .unwrap();
        assert!(tickers.translate_lang.is_none());
    }

    #[cfg(feature = "translation")]
    #[tokio::test]
    async fn translate_to_sets_the_target_language() {
        use finance_query_base::support::mock::{CountingProvider, provider_set};

        let ja = crate::translation::Lang::parse("ja").unwrap();
        let tickers = Tickers::builder(["7203.T"])
            .with_provider_set(provider_set(CountingProvider::new()))
            .translate_to(ja.clone())
            .build()
            .await
            .unwrap();
        assert_eq!(tickers.translate_lang, Some(ja));
    }
}
