//! Symbol-specific data access from multiple providers.

use crate::ClientHandle;
#[cfg(feature = "backtesting")]
use crate::backtesting;
use crate::constants::{Frequency, Interval, Region, StatementType, TimeRange};
use crate::error::{ErrorCategory, FinanceError, Result};
use crate::format::Both;
#[cfg(any(feature = "backtesting", feature = "indicators"))]
use crate::indicators;
use crate::models::chart::events::ChartEvents;
use crate::models::chart::{CapitalGain, Chart, Dividend, DividendAnalytics, Split};
use crate::models::corporate::news::News;
use crate::models::corporate::recommendation::Recommendation;
use crate::models::filings::{CompanyFacts, EdgarSubmissions, ProviderFilings};
use crate::models::format::Format;
use crate::models::fundamentals::FinancialStatement;
use crate::models::options::Options;
use crate::models::quote::{
    AssetProfile, CalendarEvents, DefaultKeyStatistics, Earnings, EarningsHistory, EarningsTrend,
    EquityPerformance, FinancialData, FundOwnership, FundPerformance, FundProfile, IndexTrend,
    IndustryTrend, InsiderHolders, InsiderTransactions, InstitutionOwnership,
    MajorHoldersBreakdown, NetSharePurchaseActivity, Price, Quote, QuoteSummaryResponse,
    QuoteTypeData, RecommendationTrend, SecFilings, SectorTrend, SummaryDetail, SummaryProfile,
    TopHoldings, UpgradeDowngradeHistory,
};
use chrono::NaiveDate;
use finance_query_base::support::common::dates::epoch_day_of;
use finance_query_base::support::config::ClientConfig;
use finance_query_edgar::adapters::edgar;
use finance_query_yahoo::adapters::yahoo::session::{client_of, session_of};

use super::macros::ticker_fetch;
use crate::providers::recommendation_from_similar;
use crate::providers::{
    Capability, Fetch, Provider, ProviderSet, REGISTRY, Routes, build_providers, shared_yahoo_set,
};
#[cfg(feature = "risk")]
use crate::risk;
use finance_query_base::support::cache::{CacheEntry, CacheMode, FetchGuards, filter_by_range};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

type Cache<T> = Arc<RwLock<Option<CacheEntry<T>>>>;
type MapCache<K, V> = Arc<RwLock<HashMap<K, CacheEntry<V>>>>;

/// Builder for constructing a [`Ticker`] with optional configuration.
///
/// Construct via [`Ticker::builder`]. All builder methods are optional;
/// call [`build`](TickerBuilder::build) to finalize.
///
/// The connection setters [`region`](Self::region), [`lang`](Self::lang),
/// [`region_code`](Self::region_code), [`timeout`](Self::timeout) and
/// [`proxy`](Self::proxy) configure the session this builder creates. A
/// builder from `Providers::ticker` or one given a session through
/// [`client`](Self::client) creates none, so `build` returns
/// [`FinanceError::InvalidParameter`] naming the setter when one is combined
/// with them. Configure such handles on `ProvidersBuilder` or on the
/// handle the session came from.
pub struct TickerBuilder {
    symbol: Arc<str>,
    config: ClientConfig,
    config_setter: Option<&'static str>,
    shared_client: Option<ClientHandle>,
    injected_providers: Option<Arc<ProviderSet>>,
    cache_mode: CacheMode,
    include_logo: bool,
    #[cfg(feature = "translation")]
    translate_to: Option<crate::translation::Lang>,
}

impl TickerBuilder {
    fn new(symbol: impl Into<String>) -> Self {
        Self {
            symbol: symbol.into().into(),
            config: finance_query_yahoo::adapters::yahoo::client::ambient_config(),
            config_setter: None,
            shared_client: None,
            injected_providers: None,
            cache_mode: CacheMode::default(),
            include_logo: false,
            #[cfg(feature = "translation")]
            translate_to: None,
        }
    }
    /// Set the region (automatically sets correct lang and region).
    pub fn region(mut self, region: Region) -> Self {
        self.config.lang = region.lang().to_string();
        self.config.region = region.region().to_string();
        self.config_setter = Some("region");
        self
    }
    /// Set the language code sent to the provider (e.g., "en-US", "ja-JP").
    ///
    /// This is a request hint only: it never translates response text. See
    /// `translate_to` (requires the `translation` feature) for translation.
    pub fn lang(mut self, lang: impl Into<String>) -> Self {
        self.config.lang = lang.into();
        self.config_setter = Some("lang");
        self
    }
    /// Set the region code (e.g., "US", "JP").
    pub fn region_code(mut self, r: impl Into<String>) -> Self {
        self.config.region = r.into();
        self.config_setter = Some("region_code");
        self
    }
    /// Set the HTTP request timeout.
    pub fn timeout(mut self, t: Duration) -> Self {
        self.config.timeout = t;
        self.config_setter = Some("timeout");
        self
    }
    /// Set the proxy URL.
    pub fn proxy(mut self, p: impl Into<String>) -> Self {
        self.config.proxy = Some(p.into());
        self.config_setter = Some("proxy");
        self
    }
    /// Pre-inject a shared provider set (used by `Providers::ticker`).
    ///
    /// Not part of the stable API, no semver guarantees.
    #[doc(hidden)]
    pub fn with_provider_set(mut self, set: Arc<ProviderSet>) -> Self {
        self.injected_providers = Some(set);
        self
    }
    /// Share an existing authenticated session instead of creating a new one.
    ///
    /// Avoids redundant auth handshakes when creating multiple `Ticker` instances.
    /// Obtain a handle from any existing `Ticker` via [`Ticker::client_handle`].
    ///
    /// The shared session keeps its own configuration, so `build` rejects this
    /// combined with `region`, `lang`, `region_code`, `timeout` or `proxy`.
    pub fn client(mut self, handle: ClientHandle) -> Self {
        self.shared_client = Some(handle);
        self
    }
    /// Cache responses for `ttl` instead of the default 60 seconds.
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
    /// By default a `Ticker` caches each response for 60 seconds, so
    /// repeated accessor calls within that window reuse one fetch.
    pub fn no_cache(mut self) -> Self {
        self.cache_mode = CacheMode::Off;
        self
    }
    /// Include company logo URLs in quote responses.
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

    /// Build the Ticker instance.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] when the symbol is blank or a
    /// bare `.` or `..`, when a connection setter is combined with a provider
    /// set from `Providers::ticker` or a shared [`client`](Self::client), or
    /// when both of those are given.
    pub async fn build(self) -> Result<Ticker> {
        let trimmed = finance_query_base::support::common::validate_symbol(&self.symbol)?;
        let symbol: Arc<str> = if trimmed.len() == self.symbol.len() {
            Arc::clone(&self.symbol)
        } else {
            trimmed.into()
        };
        check_connection_setters(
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
        Ok(Ticker {
            symbol,
            providers,
            cache_mode: self.cache_mode,
            include_logo: self.include_logo,
            #[cfg(feature = "translation")]
            translate_lang: self.translate_to,
            quote_cache: Default::default(),
            quote_fetch: Arc::new(tokio::sync::Mutex::new(())),
            chart_cache: Default::default(),
            chart_guards: Default::default(),
            events_cache: Default::default(),
            events_fetch: Arc::new(tokio::sync::Mutex::new(())),
            news_cache: Default::default(),
            news_fetch: Arc::new(tokio::sync::Mutex::new(())),
            logo_cache: Default::default(),
            options_cache: Default::default(),
            options_guards: Default::default(),
            financials_cache: Default::default(),
            financials_guards: Default::default(),
            #[cfg(feature = "indicators")]
            indicators_cache: Default::default(),
            #[cfg(feature = "indicators")]
            indicators_guards: Default::default(),
            edgar_submissions_cache: Default::default(),
            edgar_submissions_fetch: Arc::new(tokio::sync::Mutex::new(())),
            edgar_facts_cache: Default::default(),
            edgar_facts_fetch: Arc::new(tokio::sync::Mutex::new(())),
        })
    }
}

/// `InvalidParameter` naming the last connection setter called on a builder
/// that reuses a provider set or a shared client, which ignore it.
pub(crate) fn check_connection_setters(
    config_setter: Option<&'static str>,
    injected_providers: bool,
    shared_client: bool,
) -> Result<()> {
    let reused = match (injected_providers, shared_client) {
        (true, true) => Some(("client", "the provider set")),
        (true, false) => config_setter.map(|s| (s, "the provider set")),
        (false, true) => config_setter.map(|s| (s, "the shared client")),
        (false, false) => None,
    };
    match reused {
        Some((setter, source)) => Err(FinanceError::invalid_parameter(
            setter,
            format!("has no effect: the handle uses {source}'s configuration"),
        )),
        None => Ok(()),
    }
}

/// The primary entry point for querying financial data for a single symbol.
///
/// Data is fetched on first access and cached for 60 seconds by default.
/// Use the builder via [`Ticker::builder`] for custom configuration, including
/// [`cache`](TickerBuilder::cache) and [`no_cache`](TickerBuilder::no_cache).
pub struct Ticker {
    symbol: Arc<str>,
    providers: Arc<ProviderSet>,
    cache_mode: CacheMode,
    include_logo: bool,
    #[cfg(feature = "translation")]
    translate_lang: Option<crate::translation::Lang>,
    quote_cache: Cache<QuoteSummaryResponse>,
    quote_fetch: Arc<tokio::sync::Mutex<()>>,
    chart_cache: MapCache<(Interval, TimeRange), Chart>,
    chart_guards: FetchGuards<(Interval, TimeRange)>,
    events_cache: Cache<ChartEvents>,
    events_fetch: Arc<tokio::sync::Mutex<()>>,
    news_cache: Cache<Vec<News>>,
    news_fetch: Arc<tokio::sync::Mutex<()>>,
    logo_cache: Cache<(Option<String>, Option<String>)>,
    options_cache: MapCache<Option<NaiveDate>, Options>,
    options_guards: FetchGuards<Option<NaiveDate>>,
    financials_cache: MapCache<(StatementType, Frequency), FinancialStatement>,
    financials_guards: FetchGuards<(StatementType, Frequency)>,
    #[cfg(feature = "indicators")]
    indicators_cache: MapCache<(Interval, TimeRange), indicators::IndicatorsSummary>,
    #[cfg(feature = "indicators")]
    indicators_guards: FetchGuards<(Interval, TimeRange)>,
    edgar_submissions_cache: Cache<EdgarSubmissions>,
    edgar_submissions_fetch: Arc<tokio::sync::Mutex<()>>,
    edgar_facts_cache: Cache<CompanyFacts>,
    edgar_facts_fetch: Arc<tokio::sync::Mutex<()>>,
}

/// The window `calendar` methods collect events in, from today in New York.
pub(crate) fn calendar_window(until: NaiveDate) -> Result<(i64, i64)> {
    finance_query_base::support::calendar::calendar_window(until, chrono::Utc::now())
}

/// Whether an options error means the symbol has no chain or nothing serves
/// options, so `calendar` methods add no expiration events instead of failing.
pub(crate) fn lists_no_options(category: ErrorCategory) -> bool {
    matches!(
        category,
        ErrorCategory::NotFound | ErrorCategory::Validation
    )
}

#[cfg(feature = "backtesting")]
#[derive(Debug)]
struct BenchmarkChartError {
    symbol: String,
    source: FinanceError,
}

#[cfg(feature = "backtesting")]
impl std::fmt::Display for BenchmarkChartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "benchmark {}: {}", self.symbol, self.source)
    }
}

#[cfg(feature = "backtesting")]
impl std::error::Error for BenchmarkChartError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

#[cfg(feature = "backtesting")]
/// Dividends to credit and the fetch error to report. No provider serving
/// dividends means the symbol has none to credit, which is not a failure.
fn split_dividends(fetched: Result<Vec<Dividend>>) -> (Vec<Dividend>, Option<FinanceError>) {
    match fetched {
        Ok(dividends) => (dividends, None),
        Err(error) if error.is_not_served() => (Vec::new(), None),
        Err(error) => (Vec::new(), Some(error)),
    }
}

/// `config`, validated, or the default config annualised on the calendar the
/// charted instrument trades on.
#[cfg(feature = "backtesting")]
fn config_for(
    config: Option<backtesting::BacktestConfig>,
    interval: Interval,
    meta: &crate::models::chart::ChartMeta,
) -> backtesting::Result<backtesting::BacktestConfig> {
    match config {
        Some(config) => Ok(config),
        None => backtesting::BacktestConfig::builder()
            .bars_per_year(meta.bars_per_year(interval))
            .build(),
    }
}

#[cfg(feature = "backtesting")]
fn note_dividend_failure(result: &mut backtesting::BacktestResult, error: Option<FinanceError>) {
    if let Some(error) = error {
        result.diagnostics.push(format!(
            "dividend fetch failed, dividend income omitted: {error}"
        ));
    }
}

impl Ticker {
    /// Creates a new ticker with default configuration.
    ///
    /// The symbol is trimmed. A blank symbol, or a bare `.` or `..`, fails
    /// with [`FinanceError::InvalidParameter`] before any request.
    pub async fn new(symbol: impl Into<String>) -> Result<Self> {
        Self::builder(symbol).build().await
    }
    /// Creates a new builder for Ticker.
    pub fn builder(symbol: impl Into<String>) -> TickerBuilder {
        TickerBuilder::new(symbol)
    }
    /// Returns the ticker symbol.
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// Returns a handle to the underlying Yahoo Finance session.
    ///
    /// Pass to other builders via `.client(handle)` to share the authenticated
    /// session without a new auth handshake.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::NoProviderAvailable`](crate::FinanceError::NoProviderAvailable)
    /// if this ticker was created via `Providers` with no Yahoo provider
    /// configured. For session sharing across multiple tickers, prefer
    /// `Providers::ticker` instead.
    pub fn client_handle(&self) -> Result<ClientHandle> {
        session_of(&self.providers).map(ClientHandle)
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

    /// A handle for `symbol` on this handle's provider set and cache setting.
    #[cfg(any(feature = "backtesting", feature = "risk"))]
    async fn sibling(&self, symbol: &str) -> Result<Ticker> {
        TickerBuilder {
            cache_mode: self.cache_mode,
            ..Ticker::builder(symbol).with_provider_set(Arc::clone(&self.providers))
        }
        .build()
        .await
    }

    fn is_cache_fresh<T>(&self, entry: Option<&CacheEntry<T>>) -> bool {
        CacheEntry::is_fresh_entry(entry, self.cache_mode)
    }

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
            finance_query_base::support::cache::EVICTION_THRESHOLD,
        );
    }

    /// Get full quote data, optionally including logo URLs.
    pub async fn quote<F>(&self) -> Result<Quote<F>>
    where
        F: Format,
        Quote<Both>: Into<Quote<F>>,
    {
        let logo_fut = async {
            if !self.include_logo {
                return (None, None);
            }
            if let Some(e) = self.logo_cache.read().await.as_ref()
                && self.is_cache_fresh(Some(e))
            {
                return e.value.clone();
            }
            let fetched = match client_of(&self.providers).await {
                Ok(y) => y.get_logo_url(&self.symbol).await,
                Err(e) => Err(e),
            };
            // Only a successful lookup is cached. A symbol that genuinely has no
            // logo resolves to `(None, None)` and caches like any other answer;
            // a transport error does not, so one blip can't become permanent for
            // the handle's life.
            match fetched {
                Ok(logos) => {
                    if self.cache_mode.enabled() {
                        *self.logo_cache.write().await = Some(CacheEntry::new(logos.clone()));
                    }
                    logos
                }
                Err(_) => (None, None),
            }
        };

        let (cache, (logo_url, company_logo_url)) = tokio::join!(self.ensure_quote(), logo_fut);
        let cache = cache?;
        let summary = cache.as_ref().ok_or_else(|| {
            FinanceError::Internal("Quote summary cache was empty after fetch".to_string())
        })?;
        let quote = Quote::from_response(&summary.value, logo_url, company_logo_url);
        #[cfg(feature = "translation")]
        let quote = {
            drop(cache);
            let mut quote = quote;
            self.translate_response(&mut quote).await?;
            quote
        };
        Ok(quote.into())
    }

    /// Stamp the requested interval and range on a provider's chart.
    ///
    /// A provider that serves less than the requested range reports
    /// `range: None` (Binance past 10,000 candles, Kraken past 720, Massive
    /// past one page), so the range is only stamped where the provider kept
    /// one.
    fn chart_from_provider_data(
        mut data: Chart,
        interval: Option<Interval>,
        range: Option<TimeRange>,
    ) -> Chart {
        data.interval = interval;
        data.range = data.range.and(range);
        data
    }

    /// Get historical OHLCV chart data.
    pub async fn chart(&self, interval: Interval, range: TimeRange) -> Result<Chart> {
        let key = (interval, range);
        {
            let cache = self.chart_cache.read().await;
            if let Some(entry) = cache.get(&key)
                && self.is_cache_fresh(Some(entry))
            {
                return Ok(entry.value.clone());
            }
        }
        self.chart_guards
            .dedup(key, || async {
                {
                    let cache = self.chart_cache.read().await;
                    if let Some(entry) = cache.get(&key)
                        && self.is_cache_fresh(Some(entry))
                    {
                        return Ok(entry.value.clone());
                    }
                }
                let data =
                    ticker_fetch!(self, CHART, as_chart, Chart, fetch_chart, interval, range)?;
                let chart = Self::chart_from_provider_data(data, Some(interval), Some(range));
                if self.cache_mode.enabled() {
                    let mut cache = self.chart_cache.write().await;
                    self.cache_insert(&mut cache, key, chart.clone());
                }
                Ok(chart)
            })
            .await
    }

    /// Get chart data for a custom start/end timestamp range.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] naming `end` when `end` is
    /// not after `start`. Yahoo keeps intraday bars for a limited time (30
    /// days for one minute, 60 for other sub-hour intervals, 730 for one
    /// hour). When Yahoo serves the chart, an intraday `interval` with an
    /// older `start` fails with `InvalidParameter` naming `start`, and a one
    /// minute `interval` spanning more than 8 days fails with
    /// `InvalidParameter` naming `range`, both before any request is sent.
    pub async fn chart_range(&self, interval: Interval, start: i64, end: i64) -> Result<Chart> {
        if start >= end {
            return Err(FinanceError::invalid_parameter(
                "end",
                format!("end ({end}) must be > start ({start})"),
            ));
        }
        let data = ticker_fetch!(
            self,
            CHART,
            as_chart,
            ChartRange,
            fetch_chart_range,
            interval,
            start,
            end
        )?;
        Ok(Self::chart_from_provider_data(data, Some(interval), None))
    }

    async fn ensure_events(&self) -> Result<()> {
        {
            let cache = self.events_cache.read().await;
            if self.is_cache_fresh(cache.as_ref()) {
                return Ok(());
            }
        }
        let _guard = self.events_fetch.lock().await;
        {
            let cache = self.events_cache.read().await;
            if self.is_cache_fresh(cache.as_ref()) {
                return Ok(());
            }
        }
        let events = ticker_fetch!(self, CORPORATE, as_corporate, Events, fetch_events)?;
        let mut cache = self.events_cache.write().await;
        *cache = Some(CacheEntry::new(events));
        Ok(())
    }

    /// Get dividend history.
    pub async fn dividends(&self, range: TimeRange) -> Result<Vec<Dividend>> {
        self.ensure_events().await?;
        let cache = self.events_cache.read().await;
        let all = cache
            .as_ref()
            .map(|e| e.value.to_dividends())
            .unwrap_or_default();
        Ok(filter_by_range(all, range))
    }
    /// Compute dividend analytics for the requested time range.
    pub async fn dividend_analytics(&self, range: TimeRange) -> Result<DividendAnalytics> {
        let divs = self.dividends(range).await?;
        Ok(DividendAnalytics::from_dividends(&divs))
    }
    /// Get stock split history.
    pub async fn splits(&self, range: TimeRange) -> Result<Vec<Split>> {
        self.ensure_events().await?;
        let cache = self.events_cache.read().await;
        let all = cache
            .as_ref()
            .map(|e| e.value.to_splits())
            .unwrap_or_default();
        Ok(filter_by_range(all, range))
    }
    /// Get capital gains distribution history.
    pub async fn capital_gains(&self, range: TimeRange) -> Result<Vec<CapitalGain>> {
        self.ensure_events().await?;
        let cache = self.events_cache.read().await;
        let all = cache
            .as_ref()
            .map(|e| e.value.to_capital_gains())
            .unwrap_or_default();
        Ok(filter_by_range(all, range))
    }

    /// Get symbols similar to this one.
    pub async fn similar_symbols(&self, limit: u32) -> Result<Recommendation> {
        if limit == 0 {
            return Err(FinanceError::invalid_parameter(
                "limit",
                "limit must be > 0",
            ));
        }
        let sym = self.symbol.clone();
        let (provider_id, items) = self
            .providers
            .fetch(Capability::CORPORATE, move |p| {
                let sym = sym.clone();
                let p = p.clone();
                async move {
                    let r = p
                        .as_corporate()
                        .ok_or_else(|| {
                            p.not_supported(crate::providers::Operation::SimilarSymbols)
                        })?
                        .fetch_similar_symbols(&sym, limit)
                        .await?;
                    Ok((p.id(), r))
                }
            })
            .await?;
        Ok(recommendation_from_similar(
            self.symbol.to_string(),
            Some(provider_id),
            items,
            Some(limit),
        ))
    }

    /// Get news articles for this symbol.
    pub async fn news(&self) -> Result<Vec<News>> {
        {
            let cache = self.news_cache.read().await;
            if let Some(e) = cache.as_ref()
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        let _guard = self.news_fetch.lock().await;
        {
            let cache = self.news_cache.read().await;
            if let Some(e) = cache.as_ref()
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        let data = ticker_fetch!(self, CORPORATE, as_corporate, News, fetch_news)?;
        // Score titles before translation: VADER is English-lexicon based.
        let news = crate::models::corporate::news::scored(data);
        #[cfg(feature = "translation")]
        let news = {
            let mut news = news;
            self.translate_response(&mut news).await?;
            news
        };
        if self.cache_mode.enabled() {
            let mut c = self.news_cache.write().await;
            *c = Some(CacheEntry::new(news.clone()));
        }
        Ok(news)
    }

    /// Average sentiment across recent news headlines for this symbol.
    ///
    /// Positive = net bullish coverage, negative = net bearish. Returns a
    /// neutral, zero-confidence score when there are no headlines.
    ///
    /// Only available when the `sentiment` feature is enabled.
    #[cfg(feature = "sentiment")]
    pub async fn news_sentiment(&self) -> Result<crate::models::sentiment::Sentiment> {
        let news = self.news().await?;
        let scores: Vec<f64> = news
            .iter()
            .filter_map(|n| n.sentiment.as_ref().map(|s| s.score))
            .collect();
        Ok(crate::models::sentiment::aggregate(&scores)
            .unwrap_or_else(crate::models::sentiment::Sentiment::neutral))
    }

    /// Expiration date that `options(None)` resolves to.
    ///
    /// Fetches the chain via [`options`](Self::options), so it is served from
    /// the cache when caching is on. `None` when the symbol has no listed options.
    pub async fn nearest_expiration(&self) -> Result<Option<NaiveDate>> {
        Ok(self.options(None).await?.loaded_expiration())
    }

    /// Get the options chain.
    ///
    /// With Yahoo, `date: None` loads the nearest expiration only; pass an
    /// expiration from [`Options::expiration_dates`] for another, or use
    /// [`nearest_expiration`](Self::nearest_expiration) to see which one
    /// `None` resolves to. Other providers may load several expirations.
    pub async fn options(&self, date: Option<NaiveDate>) -> Result<Options> {
        {
            let cache = self.options_cache.read().await;
            if let Some(e) = cache.get(&date)
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        self.options_guards
            .dedup(date, || async {
                {
                    let cache = self.options_cache.read().await;
                    if let Some(e) = cache.get(&date)
                        && self.is_cache_fresh(Some(e))
                    {
                        return Ok(e.value.clone());
                    }
                }
                let opts = ticker_fetch!(self, OPTIONS, as_options, Options, fetch_options, date)?;
                if self.cache_mode.enabled() {
                    let mut c = self.options_cache.write().await;
                    self.cache_insert(&mut c, date, opts.clone());
                }
                Ok(opts)
            })
            .await
    }

    /// Get financial statements.
    pub async fn financials(
        &self,
        stmt_type: StatementType,
        frequency: Frequency,
    ) -> Result<FinancialStatement> {
        let key = (stmt_type, frequency);
        {
            let cache = self.financials_cache.read().await;
            if let Some(e) = cache.get(&key)
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        self.financials_guards
            .dedup(key, || async {
                {
                    let cache = self.financials_cache.read().await;
                    if let Some(e) = cache.get(&key)
                        && self.is_cache_fresh(Some(e))
                    {
                        return Ok(e.value.clone());
                    }
                }
                let stmt = ticker_fetch!(
                    self,
                    FUNDAMENTALS,
                    as_fundamentals,
                    Financials,
                    fetch_financials,
                    stmt_type,
                    frequency
                )?;
                if self.cache_mode.enabled() {
                    let mut c = self.financials_cache.write().await;
                    self.cache_insert(&mut c, key, stmt.clone());
                }
                Ok(stmt)
            })
            .await
    }

    #[cfg(feature = "indicators")]
    /// Calculate all technical indicators from chart data.
    pub async fn indicators(
        &self,
        interval: Interval,
        range: TimeRange,
    ) -> Result<indicators::IndicatorsSummary> {
        let key = (interval, range);
        {
            let cache = self.indicators_cache.read().await;
            if let Some(e) = cache.get(&key)
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        self.indicators_guards
            .dedup(key, || async {
                {
                    let cache = self.indicators_cache.read().await;
                    if let Some(e) = cache.get(&key)
                        && self.is_cache_fresh(Some(e))
                    {
                        return Ok(e.value.clone());
                    }
                }
                let chart = self.chart(interval, range).await?;
                let ind = indicators::summary::calculate_indicators(&chart.candles);
                if self.cache_mode.enabled() {
                    let mut c = self.indicators_cache.write().await;
                    self.cache_insert(&mut c, key, ind.clone());
                }
                Ok(ind)
            })
            .await
    }

    /// Get SEC EDGAR filing history for this symbol.
    ///
    /// Always uses EDGAR directly: this is an EDGAR-specific API (CIK-based submission
    /// history and XBRL company facts) that no other provider replicates. For routable
    /// provider-agnostic filing data use [`filings`](Self::filings) instead.
    pub async fn edgar_submissions(&self) -> Result<EdgarSubmissions> {
        {
            let cache = self.edgar_submissions_cache.read().await;
            if let Some(e) = cache.as_ref()
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        let _guard = self.edgar_submissions_fetch.lock().await;
        {
            let cache = self.edgar_submissions_cache.read().await;
            if let Some(e) = cache.as_ref()
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        let subs = self
            .providers
            .scope(edgar::submissions_for_symbol(&self.symbol))
            .await?;
        if self.cache_mode.enabled() {
            let mut c = self.edgar_submissions_cache.write().await;
            *c = Some(CacheEntry::new(subs.clone()));
        }
        Ok(subs)
    }

    /// Get SEC EDGAR company facts (structured XBRL financial data).
    ///
    /// Always uses EDGAR directly: XBRL `us-gaap`/`ifrs`/`dei` fact data is unique
    /// to the SEC's EDGAR API. For routable filing data use [`filings`](Self::filings).
    pub async fn edgar_company_facts(&self) -> Result<CompanyFacts> {
        {
            let cache = self.edgar_facts_cache.read().await;
            if let Some(e) = cache.as_ref()
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        let _guard = self.edgar_facts_fetch.lock().await;
        {
            let cache = self.edgar_facts_cache.read().await;
            if let Some(e) = cache.as_ref()
                && self.is_cache_fresh(Some(e))
            {
                return Ok(e.value.clone());
            }
        }
        let facts = self
            .providers
            .scope(edgar::company_facts_for_symbol(&self.symbol))
            .await?;
        if self.cache_mode.enabled() {
            let mut c = self.edgar_facts_cache.write().await;
            *c = Some(CacheEntry::new(facts.clone()));
        }
        Ok(facts)
    }

    /// Fetch SEC filings via the configured [`Capability::FILINGS`] provider.
    ///
    /// Routes through the provider system; EDGAR is always available as a fallback
    /// (auto-injected when no explicit FILINGS route is set). To prefer Massive:
    /// `.route(Capability::FILINGS, [Provider::Massive, Provider::Edgar])`.
    ///
    /// For the full EDGAR submissions response or structured XBRL data, use
    /// [`edgar_submissions`](Self::edgar_submissions) / [`edgar_company_facts`](Self::edgar_company_facts).
    pub async fn filings(&self) -> Result<ProviderFilings> {
        ticker_fetch!(self, FILINGS, as_filings, Filings, fetch_filings)
    }

    /// Fetch short-interest settlement reports via the configured
    /// [`Capability::FUNDAMENTALS`] provider. The default Yahoo route derives
    /// the current and prior-month snapshots from key statistics (keyless);
    /// route to Massive for the full bi-monthly history:
    /// `.route(Capability::FUNDAMENTALS, [Provider::Massive, Provider::Yahoo])`.
    pub async fn short_interest(&self) -> Result<Vec<crate::models::fundamentals::ShortInterest>> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            ShortInterest,
            fetch_short_interest
        )
    }

    /// Fetch daily short-volume data via the configured
    /// [`Capability::FUNDAMENTALS`] provider (FINRA or Massive).
    pub async fn short_volume(&self) -> Result<Vec<crate::models::fundamentals::ShortVolume>> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            ShortVolume,
            fetch_short_volume
        )
    }

    /// Fetch share float and shares outstanding via the configured
    /// [`Capability::FUNDAMENTALS`] provider (Yahoo-derived on the default
    /// route; Massive serves it too).
    pub async fn share_float(&self) -> Result<crate::models::fundamentals::ShareFloat> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            ShareFloat,
            fetch_share_float
        )
    }

    /// Fetch the company's own press releases via the configured
    /// [`Capability::CORPORATE`] provider (FMP, or EDGAR's 8-K EX-99
    /// exhibits). Distinct from [`news`](Self::news), which returns press
    /// coverage.
    ///
    /// On EDGAR, `limit` caps how many 8-K filings are read. A missing or
    /// unreadable filing is skipped; the call fails if every filing does.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] when `limit` is zero.
    pub async fn press_releases(
        &self,
        limit: u32,
    ) -> Result<Vec<crate::models::corporate::press_release::PressRelease>> {
        if limit == 0 {
            return Err(FinanceError::invalid_parameter(
                "limit",
                "must be at least 1",
            ));
        }
        ticker_fetch!(
            self,
            CORPORATE,
            as_corporate,
            PressReleases,
            fetch_press_releases,
            limit
        )
    }

    /// Fetch the aggregated analyst price-target consensus (high/low/mean/median)
    /// via the configured [`Capability::FUNDAMENTALS`] provider (Yahoo or FMP).
    pub async fn price_target_consensus(
        &self,
    ) -> Result<crate::models::fundamentals::PriceTargetConsensus> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            PriceTargetConsensus,
            fetch_price_target_consensus
        )
    }

    /// Fetch price-target publication activity over trailing windows (last
    /// month/quarter/year/all time) via the configured
    /// [`Capability::FUNDAMENTALS`] provider (currently FMP only).
    pub async fn price_target_summary(
        &self,
    ) -> Result<crate::models::fundamentals::PriceTargetSummary> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            PriceTargetSummary,
            fetch_price_target_summary
        )
    }

    /// Fetch the aggregated analyst rating consensus (grade distribution plus a
    /// headline label) via the configured [`Capability::FUNDAMENTALS`] provider
    /// (Yahoo or FMP). From Yahoo it is the current month of
    /// [`recommendation_trend`](Self::recommendation_trend), with no headline
    /// label.
    pub async fn rating_consensus(&self) -> Result<crate::models::fundamentals::RatingConsensus> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            RatingConsensus,
            fetch_rating_consensus
        )
    }

    /// Fetch the trailing-twelve-month key-metrics snapshot via the configured
    /// [`Capability::FUNDAMENTALS`] provider (Yahoo or FMP).
    ///
    /// A TTM snapshot is a single always-current rollup, so callers do not need
    /// to fetch the latest fiscal period and reason about whether it is still
    /// current. See [`financials`](Self::financials) for the period series.
    pub async fn key_metrics_ttm(&self) -> Result<crate::models::fundamentals::KeyMetricsTtm> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            KeyMetricsTtm,
            fetch_key_metrics_ttm
        )
    }

    /// Fetch the trailing-twelve-month financial-ratios snapshot via the
    /// configured [`Capability::FUNDAMENTALS`] provider (Yahoo or FMP).
    pub async fn ratios_ttm(&self) -> Result<crate::models::fundamentals::FinancialRatiosTtm> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            RatiosTtm,
            fetch_ratios_ttm
        )
    }

    /// Fetch reported executive compensation (most recent fiscal year first)
    /// via the configured [`Capability::CORPORATE`] provider (EDGAR or FMP).
    /// Extracted from DEF 14A proxy statements, so it lags the filing.
    pub async fn executive_compensation(
        &self,
    ) -> Result<Vec<crate::models::corporate::governance::ExecutiveCompensation>> {
        ticker_fetch!(
            self,
            CORPORATE,
            as_corporate,
            ExecutiveCompensation,
            fetch_executive_compensation
        )
    }

    /// Fetch reported employee headcount history (most recent period first) via
    /// the configured [`Capability::CORPORATE`] provider (EDGAR or FMP).
    /// Taken from 10-K cover pages, so it is annual.
    pub async fn employee_count(
        &self,
    ) -> Result<Vec<crate::models::corporate::governance::EmployeeCount>> {
        ticker_fetch!(
            self,
            CORPORATE,
            as_corporate,
            EmployeeCount,
            fetch_employee_count
        )
    }

    /// Fetch this fund's profile and portfolio holdings via the configured
    /// [`Capability::FUNDAMENTALS`] provider (Yahoo, Alpha Vantage, or FMP).
    ///
    /// Holdings come back heaviest-first. Errors for a symbol that is not a
    /// fund.
    pub async fn etf_profile(&self) -> Result<crate::models::fundamentals::EtfProfile> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            EtfProfile,
            fetch_etf_profile
        )
    }

    /// Fetch earnings-surprise history (most recent first) via the configured
    /// [`Capability::FUNDAMENTALS`] provider (Yahoo, Alpha Vantage, or FMP).
    pub async fn earnings_surprises(
        &self,
    ) -> Result<Vec<crate::models::fundamentals::EarningsSurprise>> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            EarningsSurprises,
            fetch_earnings_surprises
        )
    }

    /// Fetch the raw per-analyst grade-action history via the configured
    /// [`Capability::FUNDAMENTALS`] provider (Yahoo or FMP). Distinct from
    /// [`rating_consensus`](Self::rating_consensus), which returns an aggregated
    /// rollup of analyst grades.
    pub async fn grading_actions(&self) -> Result<Vec<crate::models::fundamentals::GradingAction>> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            GradingActions,
            fetch_grading_actions
        )
    }

    /// Score this symbol from the sentiment insights on its recent news via the
    /// configured [`Capability::CORPORATE`] provider (currently Massive only).
    /// Distinct from `news_sentiment`, which scores headlines offline.
    pub async fn symbol_sentiment(&self) -> Result<crate::models::sentiment::SymbolSentiment> {
        ticker_fetch!(
            self,
            CORPORATE,
            as_corporate,
            SymbolSentiment,
            fetch_symbol_sentiment
        )
    }

    /// Fetch the company's identity/classification profile via the
    /// configured [`Capability::FUNDAMENTALS`] provider (Yahoo, Alpha Vantage, or FMP).
    pub async fn company_profile(&self) -> Result<crate::models::fundamentals::CompanyProfile> {
        ticker_fetch!(
            self,
            FUNDAMENTALS,
            as_fundamentals,
            CompanyProfile,
            fetch_company_profile
        )
    }

    /// Fetch an earnings call transcript via the configured
    /// [`Capability::CORPORATE`] provider (Yahoo or Alpha Vantage). `quarter`
    /// and `year` narrow to a specific call; Alpha Vantage requires both,
    /// Yahoo defaults to the latest when omitted. Paragraphs are filled only
    /// when the provider reports them. For a Yahoo-pinned fetch that also
    /// scores sentiment, see
    /// [`finance::yahoo_transcript`](crate::finance::yahoo_transcript).
    pub async fn earnings_transcript(
        &self,
        quarter: Option<crate::FiscalQuarter>,
        year: Option<i32>,
    ) -> Result<crate::models::corporate::earnings_transcript::EarningsTranscript> {
        ticker_fetch!(
            self,
            CORPORATE,
            as_corporate,
            EarningsTranscript,
            fetch_earnings_transcript,
            quarter,
            year
        )
    }

    #[cfg(feature = "indicators")]
    /// Calculate a specific technical indicator over a time range.
    pub async fn indicator(
        &self,
        indicator: indicators::Indicator,
        interval: Interval,
        range: TimeRange,
    ) -> Result<indicators::IndicatorResult> {
        let chart = self.chart(interval, range).await?;
        Ok(crate::models::chart::compute::compute_indicator(
            &indicator, &chart,
        )?)
    }

    #[cfg(feature = "backtesting")]
    /// Run a backtest with the given strategy and configuration.
    ///
    /// With `config` as `None`, the default config's `bars_per_year` follows
    /// `interval` on the calendar of the instrument type the chart's provider
    /// reports: 365 days for crypto, 260 for currency pairs, 252 days of 23
    /// hours for futures and commodities, else 252 days of 6.5 hours, also
    /// when it reports none (FMP and Alpha Vantage). An explicit config's
    /// `bars_per_year` is used as given.
    pub async fn backtest<S: backtesting::Strategy>(
        &self,
        strategy: S,
        interval: Interval,
        range: TimeRange,
        config: Option<backtesting::BacktestConfig>,
    ) -> backtesting::Result<backtesting::BacktestResult> {
        if let Some(config) = &config {
            config.validate()?;
        }
        // Chart and dividends hit disjoint caches and disjoint capabilities
        // (CHART vs CORPORATE), so neither warms the other.
        let (chart, dividends) = tokio::join!(self.chart(interval, range), self.dividends(range));
        let chart = chart.map_err(backtesting::BacktestError::chart)?;
        let config = config_for(config, interval, &chart.meta)?;
        let (dividends, dividend_error) = split_dividends(dividends);
        let mut result = backtesting::BacktestEngine::new(config).run_with_dividends(
            &self.symbol,
            &chart.candles,
            strategy,
            &dividends,
        )?;
        note_dividend_failure(&mut result, dividend_error);
        Ok(result)
    }

    #[cfg(feature = "backtesting")]
    /// Run a backtest and compare performance against a benchmark symbol.
    ///
    /// The benchmark chart is fetched through this handle's providers, so
    /// `benchmark` must be a symbol the routed `CHART` provider serves. A
    /// failed benchmark fetch returns [`BacktestError::Chart`](backtesting::BacktestError::Chart)
    /// naming the benchmark.
    ///
    /// The comparison covers only the time span both charts share, and a
    /// benchmark whose chart shares none is an `InvalidParameter` error.
    /// Buy-and-hold and benchmark returns include each symbol's dividends;
    /// when the benchmark's dividends cannot be fetched they are left out and
    /// `diagnostics` says so.
    ///
    /// With `config` as `None`, the default config's `bars_per_year` follows
    /// `interval` on the symbol's calendar, as in [`backtest`](Self::backtest),
    /// and its `benchmark_bars_per_year` on the sparser of the symbol's and the
    /// benchmark's calendars. An explicit config is used as given.
    pub async fn backtest_with_benchmark<S: backtesting::Strategy>(
        &self,
        strategy: S,
        interval: Interval,
        range: TimeRange,
        config: Option<backtesting::BacktestConfig>,
        benchmark: &str,
    ) -> backtesting::Result<backtesting::BacktestResult> {
        if let Some(config) = &config {
            config.validate()?;
        }
        let bench_fut = async {
            let bench_ticker = self.sibling(benchmark).await?;
            let (chart, dividends) = tokio::join!(
                bench_ticker.chart(interval, range),
                bench_ticker.dividends(range)
            );
            Result::Ok((chart?, dividends))
        };
        // `join!`, not `try_join!`: both charts are awaited to completion and the
        // errors resolved in a fixed order, so the surfaced error is always the
        // primary symbol's rather than whichever future happened to fail first.
        let (chart, bench, dividends) = tokio::join!(
            self.chart(interval, range),
            bench_fut,
            self.dividends(range)
        );
        let chart = chart.map_err(backtesting::BacktestError::chart)?;
        let (bench_chart, bench_dividends) = bench.map_err(|source| {
            backtesting::BacktestError::chart(BenchmarkChartError {
                symbol: benchmark.to_string(),
                source,
            })
        })?;
        let config = match config {
            Some(config) => config,
            None => backtesting::BacktestConfig::builder()
                .bars_per_year(chart.meta.bars_per_year(interval))
                .benchmark_bars_per_year(
                    chart
                        .meta
                        .bars_per_year(interval)
                        .min(bench_chart.meta.bars_per_year(interval)),
                )
                .build()?,
        };
        let (dividends, dividend_error) = split_dividends(dividends);
        let (bench_dividends, bench_dividend_error) = split_dividends(bench_dividends);
        let mut result = backtesting::BacktestEngine::new(config).run_with_benchmark(
            &self.symbol,
            &chart.candles,
            strategy,
            &dividends,
            benchmark,
            &bench_chart.candles,
            &bench_dividends,
        )?;
        note_dividend_failure(&mut result, dividend_error);
        if let Some(error) = bench_dividend_error {
            result.diagnostics.push(format!(
                "benchmark dividend fetch failed, benchmark returns exclude dividends: {error}"
            ));
        }
        Ok(result)
    }

    #[cfg(feature = "risk")]
    /// Compute a risk summary for this symbol, annualised on the calendar of
    /// the instrument type the chart's provider reports: 365 days for crypto,
    /// 260 for currency pairs, 252 days of 23 hours for futures and
    /// commodities, else 252 days of 6.5 hours, also when it reports none (FMP
    /// and Alpha Vantage). Metrics paired with `benchmark` annualise on the
    /// sparser of the symbol's and the benchmark's calendars.
    pub async fn risk(
        &self,
        interval: Interval,
        range: TimeRange,
        benchmark: Option<&str>,
    ) -> Result<risk::RiskSummary> {
        let bench_fut = async {
            let Some(sym) = benchmark else {
                return Result::Ok(None);
            };
            Result::Ok(Some(self.sibling(sym).await?.chart(interval, range).await?))
        };
        // `join!`, not `try_join!`: resolving in a fixed order keeps the primary
        // symbol's error as the surfaced one, matching the previous sequential
        // `self.chart(..).await?` ordering.
        let (chart, bench_chart) = tokio::join!(self.chart(interval, range), bench_fut);
        let chart = chart?;
        let bench_chart = bench_chart?;
        Ok(
            finance_query_base::support::risk::from_candles_with_offsets(
                &chart.candles,
                chart.meta.gmt_offset.unwrap_or(0),
                bench_chart.as_ref().map(|c| {
                    (
                        c.candles.as_slice(),
                        c.meta.gmt_offset.unwrap_or(0),
                        c.meta.bars_per_year(interval),
                    )
                }),
                interval,
                chart.meta.bars_per_year(interval),
            ),
        )
    }

    /// Aggregate upcoming financial events for this ticker into a single
    /// time-sorted list.
    ///
    /// Combines earnings, ex-dividend and dividend-payment dates with standard
    /// monthly options expirations, plus, when an `ECONOMIC` provider serves
    /// release dates, a curated set of major economic releases (CPI, NFP, GDP, …).
    /// An event is kept when its `date`, a UTC calendar day, falls from today's
    /// New York date through `until`. Events are sorted ascending by timestamp.
    ///
    /// A symbol with no listed options contributes no expiration events rather
    /// than failing the call.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] when `until` is more than one
    /// day before today's New York date. The day before is read as today, so a
    /// caller whose local date trails New York is not rejected. Returns the
    /// options error when the options fetch fails, or when an extra monthly
    /// chain fails with an error a retry may fix.
    /// Returns the economic release-dates error when a retry may succeed.
    pub async fn calendar(
        &self,
        until: NaiveDate,
    ) -> Result<Vec<crate::models::calendar::CalendarEvent>> {
        let window = calendar_window(until)?;

        // The economic-release fetch is independent of the per-symbol
        // quote/options work, so run all three concurrently.
        let (calendar_events, options, releases) = tokio::join!(
            self.calendar_events(),
            self.options(None),
            self.providers.economic_release_dates(),
        );

        let calendar_events = calendar_events?;
        let options = match options {
            Ok(options) => Some(options),
            Err(e) if lists_no_options(e.category()) => None,
            Err(e) => return Err(e),
        };
        let mut extra_chains = Vec::new();
        if let Some(opts) = &options {
            let dates = crate::models::calendar::uncounted_monthly_expirations(opts, window);
            let chains = futures::future::join_all(
                dates
                    .into_iter()
                    .filter_map(epoch_day_of)
                    .map(|day| self.options(Some(day))),
            )
            .await;
            for chain in chains {
                match chain {
                    Ok(chain) => extra_chains.push(chain),
                    Err(e) if e.is_retriable() => return Err(e),
                    Err(e) => {
                        tracing::warn!(target: module_path!(), "{} options chain failed: {e}", self.symbol);
                    }
                }
            }
        }
        let dividend_amount = self
            .default_key_statistics()
            .await?
            .as_ref()
            .and_then(crate::models::calendar::last_dividend_value);

        let mut events = crate::models::calendar::build_symbol_events(
            &self.symbol,
            calendar_events.as_ref(),
            options.as_ref(),
            &extra_chains,
            dividend_amount,
            window,
        );

        match releases {
            Ok(releases) => events.extend(
                finance_query_base::support::calendar::build_economic_events(releases, window),
            ),
            Err(e) if e.is_retriable() => return Err(e),
            Err(_) => {}
        }

        crate::models::calendar::sort_events(&mut events);
        Ok(events)
    }

    async fn ensure_quote(
        &self,
    ) -> Result<tokio::sync::RwLockReadGuard<'_, Option<CacheEntry<QuoteSummaryResponse>>>> {
        {
            let cache = self.quote_cache.read().await;
            if self.is_cache_fresh(cache.as_ref()) {
                return Ok(cache);
            }
        }
        let _guard = self.quote_fetch.lock().await;
        {
            let cache = self.quote_cache.read().await;
            if self.is_cache_fresh(cache.as_ref()) {
                return Ok(cache);
            }
        }
        let summary = ticker_fetch!(self, QUOTE, as_quote, Quote, fetch_quote)?;
        {
            let mut cache = self.quote_cache.write().await;
            *cache = Some(CacheEntry::new(summary));
        }
        Ok(self.quote_cache.read().await)
    }
}

super::macros::define_quote_accessors! {
    /// Regular, pre- and post-market price, plus the day's range and volume.
    price -> Price, price,
    /// Trading summary: previous close, bid and ask, market cap, yield and 52-week range.
    summary_detail -> SummaryDetail, summary_detail,
    /// Analyst targets, margins, cash, debt and other headline financials.
    financial_data -> FinancialData, financial_data,
    /// Valuation and share statistics such as enterprise value, float and short interest.
    default_key_statistics -> DefaultKeyStatistics, default_key_statistics,
    /// Company profile: sector, industry, address, business summary and officers.
    asset_profile -> AssetProfile, asset_profile,
    /// Upcoming earnings and dividend dates.
    calendar_events -> CalendarEvents, calendar_events,
    /// Reported earnings and revenue by quarter and year.
    earnings -> Earnings, earnings,
    /// Analyst estimates and revisions for upcoming periods.
    earnings_trend -> EarningsTrend, earnings_trend,
    /// Reported earnings per share against the estimate for past quarters.
    earnings_history -> EarningsHistory, earnings_history,
    /// Analyst buy, hold and sell counts by month.
    recommendation_trend -> RecommendationTrend, recommendation_trend,
    /// Insiders and the shares each holds.
    insider_holders -> InsiderHolders, insider_holders,
    /// Recent purchases and sales by insiders.
    insider_transactions -> InsiderTransactions, insider_transactions,
    /// Largest institutional holders.
    institution_ownership -> InstitutionOwnership, institution_ownership,
    /// Largest mutual fund holders.
    fund_ownership -> FundOwnership, fund_ownership,
    /// Share of the company held by insiders and institutions.
    major_holders_breakdown -> MajorHoldersBreakdown, major_holders_breakdown,
    /// Net insider share purchases over the reporting period.
    net_share_purchase_activity -> NetSharePurchaseActivity, net_share_purchase_activity,
    /// Instrument type, exchange and time zone.
    quote_type -> QuoteTypeData, quote_type,
    /// Short company profile: sector, industry, address and business summary.
    summary_profile -> SummaryProfile, summary_profile,
    /// Recent SEC filings.
    sec_filings -> SecFilings, sec_filings,
    /// Analyst upgrades and downgrades.
    upgrade_downgrade_history -> UpgradeDowngradeHistory, upgrade_downgrade_history,
    /// Fund returns over trailing and annual periods.
    fund_performance -> FundPerformance, fund_performance,
    /// Fund family, category, fees and management.
    fund_profile -> FundProfile, fund_profile,
    /// A fund's largest holdings and its sector and asset weights.
    top_holdings -> TopHoldings, top_holdings,
    /// Growth estimates for the instrument's index.
    index_trend -> IndexTrend, index_trend,
    /// Trend data for the instrument's industry.
    industry_trend -> IndustryTrend, industry_trend,
    /// Trend data for the instrument's sector.
    sector_trend -> SectorTrend, sector_trend,
    /// Price performance against a benchmark over standard periods.
    equity_performance -> EquityPerformance, equity_performance,
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::mock::{CountingProvider, provider_set};

    #[test]
    fn a_chart_cut_short_by_its_provider_keeps_no_range() {
        let chart = |range| {
            let mut chart = Chart::default();
            chart.range = range;
            chart
        };
        let full = Ticker::chart_from_provider_data(
            chart(Some(TimeRange::OneYear)),
            Some(Interval::OneHour),
            Some(TimeRange::OneYear),
        );
        assert_eq!(full.range, Some(TimeRange::OneYear));
        assert_eq!(full.interval, Some(Interval::OneHour));

        let cut = Ticker::chart_from_provider_data(
            chart(None),
            Some(Interval::OneHour),
            Some(TimeRange::OneYear),
        );
        assert_eq!(cut.range, None);
    }

    #[cfg(feature = "backtesting")]
    #[test]
    fn dividends_nobody_serves_are_silent_and_failed_fetches_are_reported() {
        use crate::providers::{Capability, Operation};

        let unserved = [
            FinanceError::not_supported(Provider::Yahoo, Operation::Events, Vec::new()),
            FinanceError::no_provider_supports(Operation::Events, vec![Provider::Yahoo]),
        ];
        for error in unserved {
            assert!(split_dividends(Err(error)).1.is_none());
        }
        let unavailable = FinanceError::no_provider_available(Capability::CORPORATE, Vec::new());
        assert!(split_dividends(Err(unavailable)).1.is_some());
    }

    #[tokio::test]
    async fn calendar_fails_when_options_fail() {
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(CountingProvider::failing_options("AAPL")))
            .build()
            .await
            .unwrap();
        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);

        let err = ticker.calendar(until).await.unwrap_err();

        assert!(err.to_string().contains("options upstream failed"), "{err}");
    }

    fn next_third_friday() -> NaiveDate {
        use chrono::Datelike;
        chrono::Utc::now()
            .date_naive()
            .iter_days()
            .find(|d| d.weekday() == chrono::Weekday::Fri && (15..=21).contains(&d.day()))
            .unwrap()
    }

    #[tokio::test]
    async fn a_failed_extra_options_chain_fails_the_calendar() {
        let third_friday = next_third_friday();
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(CountingProvider::failing_dated_options(
                "AAPL",
                third_friday,
            )))
            .build()
            .await
            .unwrap();

        let err = ticker.calendar(third_friday).await.unwrap_err();

        assert!(
            err.to_string().contains("dated options upstream failed"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn a_refused_key_on_an_extra_options_chain_is_skipped() {
        let third_friday = next_third_friday();
        let provider = CountingProvider::failing_dated_options_with("AAPL", third_friday, || {
            FinanceError::authentication_failed("invalid key")
                .with_provider(Provider::custom("keyed"))
        });
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(provider))
            .build()
            .await
            .unwrap();

        let calendar = ticker.calendar(third_friday).await;

        assert!(calendar.is_ok(), "{calendar:?}");
    }

    #[tokio::test]
    async fn an_extra_options_chain_that_cannot_load_is_skipped() {
        let third_friday = next_third_friday();
        let provider = CountingProvider::failing_dated_options_with("AAPL", third_friday, || {
            FinanceError::symbol_not_found("AAPL", "no chain")
        });
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(provider))
            .build()
            .await
            .unwrap();

        assert!(ticker.calendar(third_friday).await.is_ok());
    }

    async fn calendar_with_release_dates_failing(
        error: fn() -> FinanceError,
    ) -> Result<Vec<crate::models::calendar::CalendarEvent>> {
        use finance_query_base::support::mock::{FailingReleaseDates, provider_set_with_economic};

        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set_with_economic(
                CountingProvider::new(),
                Arc::new(FailingReleaseDates(error)),
            ))
            .build()
            .await
            .unwrap();
        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);
        ticker.calendar(until).await
    }

    #[tokio::test]
    async fn a_transient_economic_failure_fails_the_calendar() {
        let err = calendar_with_release_dates_failing(|| {
            FinanceError::timeout(std::time::Duration::from_secs(1))
        })
        .await
        .unwrap_err();

        assert!(matches!(err, FinanceError::Timeout { .. }), "{err:?}");
    }

    #[tokio::test]
    async fn a_permanent_economic_failure_is_skipped() {
        let calendar =
            calendar_with_release_dates_failing(|| FinanceError::authentication_failed("bad key"))
                .await;

        assert!(calendar.is_ok(), "{calendar:?}");
    }

    #[tokio::test]
    async fn calendar_answers_without_an_options_provider() {
        use finance_query_base::providers::{Fetch, ProviderAdapter, ProviderSet, Routes};
        let routes = Routes::new(Fetch::Sequential).route(
            crate::providers::Capability::OPTIONS,
            [crate::providers::Provider::custom("absent")],
        );
        let set = ProviderSet::new(
            vec![CountingProvider::new() as Arc<dyn ProviderAdapter>],
            routes,
        );
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(Arc::new(set))
            .build()
            .await
            .unwrap();
        let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);

        assert!(ticker.calendar(until).await.is_ok());
    }

    #[tokio::test]
    async fn default_caches_quote_across_accessors() {
        let provider = CountingProvider::new();
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let _ = ticker.price().await.unwrap();
        let _ = ticker.summary_detail().await.unwrap();
        let _ = ticker.asset_profile().await.unwrap();

        assert_eq!(provider.quotes(), 1);
    }

    #[tokio::test]
    async fn no_cache_refetches_every_accessor() {
        let provider = CountingProvider::new();
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .no_cache()
            .build()
            .await
            .unwrap();

        let _ = ticker.price().await.unwrap();
        let _ = ticker.summary_detail().await.unwrap();
        let _ = ticker.asset_profile().await.unwrap();

        assert_eq!(provider.quotes(), 3);
    }

    #[tokio::test]
    async fn charts_cache_per_interval_and_range() {
        let provider = CountingProvider::new();
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .build()
            .await
            .unwrap();

        let _ = ticker
            .chart(Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();
        let _ = ticker
            .chart(Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();
        assert_eq!(provider.charts(), 1);

        let _ = ticker
            .chart(Interval::OneDay, TimeRange::OneYear)
            .await
            .unwrap();
        assert_eq!(provider.charts(), 2);
    }

    #[tokio::test]
    async fn unresolved_logo_is_not_cached() {
        let provider = CountingProvider::new();
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .logo()
            .build()
            .await
            .unwrap();

        let _: Quote<crate::format::Raw> = ticker.quote().await.unwrap();
        assert!(
            ticker.logo_cache.read().await.is_none(),
            "an unresolved logo must not be cached, or one blip is permanent"
        );
    }

    #[tokio::test]
    async fn concurrent_chart_misses_dedup_to_one_fetch() {
        let provider = CountingProvider::new();
        let ticker = Arc::new(
            Ticker::builder("AAPL")
                .with_provider_set(provider_set(Arc::clone(&provider)))
                .build()
                .await
                .unwrap(),
        );

        let mut handles = Vec::new();
        for _ in 0..8 {
            let ticker = Arc::clone(&ticker);
            handles.push(tokio::spawn(async move {
                ticker
                    .chart(Interval::OneDay, TimeRange::OneMonth)
                    .await
                    .unwrap()
            }));
        }
        for h in handles {
            h.await.unwrap();
        }

        assert_eq!(provider.charts(), 1);
    }

    #[tokio::test]
    async fn concurrent_news_misses_dedup_to_one_fetch() {
        let provider = CountingProvider::new();
        let ticker = Arc::new(
            Ticker::builder("AAPL")
                .with_provider_set(provider_set(Arc::clone(&provider)))
                .build()
                .await
                .unwrap(),
        );

        let mut handles = Vec::new();
        for _ in 0..8 {
            let ticker = Arc::clone(&ticker);
            handles.push(tokio::spawn(async move { ticker.news().await.unwrap() }));
        }
        for h in handles {
            h.await.unwrap();
        }

        assert_eq!(provider.news(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn ttl_expires() {
        let provider = CountingProvider::new();
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(Arc::clone(&provider)))
            .cache(Duration::from_secs(60))
            .build()
            .await
            .unwrap();

        let _ = ticker
            .chart(Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();
        tokio::time::advance(Duration::from_secs(120)).await;
        let _ = ticker
            .chart(Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();

        assert_eq!(provider.charts(), 2);
    }

    #[tokio::test]
    async fn building_a_ticker_defers_auth_until_a_fetch_needs_it() {
        let ticker = Ticker::builder("AAPL")
            .proxy("http://127.0.0.1:9")
            .build()
            .await
            .unwrap();
        assert!(client_of(&ticker.providers).await.is_err());
    }

    #[tokio::test]
    async fn lang_is_not_validated_at_build() {
        let ticker = Ticker::builder("AAPL").lang("!").build().await;
        assert!(ticker.is_ok());
    }

    #[tokio::test]
    async fn a_blank_symbol_is_rejected_before_any_request() {
        for symbol in ["", "  ", ".", " .. "] {
            let provider = CountingProvider::new();
            let built = Ticker::builder(symbol)
                .with_provider_set(provider_set(Arc::clone(&provider)))
                .build()
                .await;
            let result = match built {
                Ok(ticker) => ticker.quote::<Both>().await.map(|_| ()),
                Err(error) => Err(error),
            };
            assert!(
                matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "symbol"),
                "{symbol:?}: {result:?}"
            );
            assert_eq!(provider.quotes(), 0, "{symbol:?}");
        }
    }

    #[tokio::test]
    async fn zero_press_releases_are_rejected() {
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();
        let err = ticker.press_releases(0).await.unwrap_err();
        assert!(
            matches!(&err, FinanceError::InvalidParameter { param, .. } if param == "limit"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn a_symbol_is_trimmed() {
        let ticker = Ticker::builder(" AAPL ")
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();
        assert_eq!(ticker.symbol(), "AAPL");
    }

    async fn rejected_setter(builder: TickerBuilder) -> String {
        match builder.build().await {
            Err(FinanceError::InvalidParameter { param, .. }) => param,
            Err(e) => panic!("expected InvalidParameter, got {e}"),
            Ok(_) => panic!("expected InvalidParameter, got a ticker"),
        }
    }

    #[tokio::test]
    async fn connection_setters_with_a_provider_set_fail_to_build() {
        let injected =
            || Ticker::builder("AAPL").with_provider_set(provider_set(CountingProvider::new()));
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
        let source = Ticker::new("AAPL").await.unwrap();
        let handle = source.client_handle().unwrap();
        let builder = Ticker::builder("MSFT")
            .timeout(Duration::from_secs(1))
            .client(handle);
        assert_eq!(rejected_setter(builder).await, "timeout");
    }

    #[tokio::test]
    async fn a_shared_client_with_a_provider_set_fails_to_build() {
        let handle = Ticker::new("AAPL").await.unwrap().client_handle().unwrap();
        let builder = Ticker::builder("MSFT")
            .with_provider_set(provider_set(CountingProvider::new()))
            .client(handle);
        assert_eq!(rejected_setter(builder).await, "client");
    }

    #[tokio::test]
    async fn handle_options_with_a_provider_set_build() {
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(CountingProvider::new()))
            .no_cache()
            .logo()
            .build()
            .await;
        assert!(ticker.is_ok());
    }

    #[cfg(feature = "translation")]
    #[tokio::test]
    async fn lang_alone_does_not_translate() {
        let ticker = Ticker::builder("7203.T")
            .lang("ja-JP")
            .build()
            .await
            .unwrap();
        assert!(ticker.translate_lang.is_none());
    }

    #[cfg(feature = "translation")]
    #[tokio::test]
    async fn translate_to_sets_the_target_language() {
        let ja = crate::translation::Lang::parse("ja").unwrap();
        let ticker = Ticker::builder("7203.T")
            .with_provider_set(provider_set(CountingProvider::new()))
            .translate_to(ja.clone())
            .build()
            .await
            .unwrap();
        assert_eq!(ticker.translate_lang, Some(ja));
    }

    #[tokio::test]
    async fn calendar_rejects_a_past_date() {
        let ticker = Ticker::builder("AAPL")
            .with_provider_set(provider_set(CountingProvider::new()))
            .build()
            .await
            .unwrap();
        let three_days_ago = chrono::Utc::now().date_naive() - chrono::Days::new(3);

        let err = ticker.calendar(three_days_ago).await.unwrap_err();

        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err}"
        );
    }
}
