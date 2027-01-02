//! Counting provider adapter for offline cache tests.

use super::{
    ChartProvider, CorporateProvider, Fetch, OptionsProvider, Provider, ProviderAdapter,
    ProviderCore, ProviderSet, QuoteProvider, Routes,
};
use crate::error::{FinanceError, Result};
use crate::init;
use crate::models::chart::events::ChartEvents;
use crate::models::chart::spark::Spark;
use crate::models::chart::{Chart, ChartMeta};
use crate::models::corporate::news::News;
use crate::models::options::Options;
use crate::models::quote::QuoteSummaryResponse;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

type MakeError = fn() -> FinanceError;

pub struct CountingProvider {
    quote_calls: AtomicUsize,
    chart_calls: AtomicUsize,
    news_calls: AtomicUsize,
    events_calls: AtomicUsize,
    options_calls: AtomicUsize,
    spark_symbols: AtomicUsize,
    failing_events: Option<&'static str>,
    failing_quote: Option<&'static str>,
    failing_options: Option<&'static str>,
    failing_dated_options: Option<(&'static str, MakeError)>,
    option_expiration: Option<chrono::NaiveDate>,
    slow_chart: Option<&'static str>,
    failing_chart: Option<&'static str>,
    failing_batch: Option<fn() -> FinanceError>,
}

impl CountingProvider {
    pub fn new() -> Arc<Self> {
        Self::build(None)
    }

    /// A provider whose events fetch fails for `symbol` alone.
    pub fn failing_events(symbol: &'static str) -> Arc<Self> {
        Self::build(Some(symbol))
    }

    /// A provider whose quote fetch fails for `symbol` alone.
    pub fn failing_quote(symbol: &'static str) -> Arc<Self> {
        Arc::new(Self {
            failing_quote: Some(symbol),
            ..Self::bare()
        })
    }

    /// A provider whose options fetch fails for `symbol` alone.
    pub fn failing_options(symbol: &'static str) -> Arc<Self> {
        Arc::new(Self {
            failing_options: Some(symbol),
            ..Self::bare()
        })
    }

    /// A provider whose quote fetch fails for `symbol` and whose option chains
    /// all list `expiration`.
    pub fn failing_quote_with_expiration(
        symbol: &'static str,
        expiration: chrono::NaiveDate,
    ) -> Arc<Self> {
        Arc::new(Self {
            failing_quote: Some(symbol),
            option_expiration: Some(expiration),
            ..Self::bare()
        })
    }

    /// A provider whose option chains all list `expiration` and whose chain
    /// for a given expiration fails for `symbol` alone.
    pub fn failing_dated_options(symbol: &'static str, expiration: chrono::NaiveDate) -> Arc<Self> {
        Self::failing_dated_options_with(symbol, expiration, || {
            FinanceError::server(502, "dated options upstream failed")
        })
    }

    /// [`failing_dated_options`](Self::failing_dated_options) failing with `error`.
    pub fn failing_dated_options_with(
        symbol: &'static str,
        expiration: chrono::NaiveDate,
        error: MakeError,
    ) -> Arc<Self> {
        Arc::new(Self {
            failing_dated_options: Some((symbol, error)),
            option_expiration: Some(expiration),
            ..Self::bare()
        })
    }

    /// A provider whose chart fetch for `symbol` finishes after every other symbol's.
    pub fn slow_chart(symbol: &'static str) -> Arc<Self> {
        Arc::new(Self {
            slow_chart: Some(symbol),
            ..Self::bare()
        })
    }

    /// A provider whose chart fetch fails for `symbol` alone.
    pub fn failing_chart(symbol: &'static str) -> Arc<Self> {
        Arc::new(Self {
            failing_chart: Some(symbol),
            ..Self::bare()
        })
    }

    /// A provider whose batch quote call is outside the plan while single quotes work.
    pub fn batch_not_entitled() -> Arc<Self> {
        Self::failing_batch(|| FinanceError::not_entitled("batch quotes need a paid plan"))
    }

    /// A provider whose batch quote call fails with `error()` while single quotes work.
    pub fn failing_batch(error: fn() -> FinanceError) -> Arc<Self> {
        Arc::new(Self {
            failing_batch: Some(error),
            ..Self::bare()
        })
    }

    fn build(failing_events: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            failing_events,
            ..Self::bare()
        })
    }

    fn bare() -> Self {
        Self {
            quote_calls: AtomicUsize::new(0),
            chart_calls: AtomicUsize::new(0),
            news_calls: AtomicUsize::new(0),
            events_calls: AtomicUsize::new(0),
            options_calls: AtomicUsize::new(0),
            spark_symbols: AtomicUsize::new(0),
            failing_events: None,
            failing_quote: None,
            failing_options: None,
            failing_dated_options: None,
            option_expiration: None,
            slow_chart: None,
            failing_chart: None,
            failing_batch: None,
        }
    }

    pub fn quotes(&self) -> usize {
        self.quote_calls.load(Ordering::SeqCst)
    }

    pub fn charts(&self) -> usize {
        self.chart_calls.load(Ordering::SeqCst)
    }

    pub fn news(&self) -> usize {
        self.news_calls.load(Ordering::SeqCst)
    }

    pub fn events(&self) -> usize {
        self.events_calls.load(Ordering::SeqCst)
    }

    pub fn options(&self) -> usize {
        self.options_calls.load(Ordering::SeqCst)
    }

    /// Symbols asked of `fetch_spark`, summed over its calls.
    pub fn spark_symbols(&self) -> usize {
        self.spark_symbols.load(Ordering::SeqCst)
    }
}

impl ProviderCore for CountingProvider {
    fn id(&self) -> Provider {
        Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl QuoteProvider for CountingProvider {
    async fn fetch_quote(&self, symbol: &str) -> Result<QuoteSummaryResponse> {
        self.quote_calls.fetch_add(1, Ordering::SeqCst);
        if self.failing_quote == Some(symbol) {
            return Err(crate::error::FinanceError::server(
                502,
                "quote upstream failed",
            ));
        }
        Ok(QuoteSummaryResponse::default())
    }

    async fn fetch_quotes_batch(&self, _: &[&str]) -> Result<Vec<(String, QuoteSummaryResponse)>> {
        if let Some(error) = self.failing_batch {
            return Err(error());
        }
        Err(self.not_supported(super::Operation::QuotesBatch))
    }
}

#[async_trait::async_trait]
impl ChartProvider for CountingProvider {
    async fn fetch_chart_range(
        &self,
        _: &str,
        _: crate::Interval,
        _: i64,
        _: i64,
    ) -> Result<Chart> {
        self.chart_calls.fetch_add(1, Ordering::SeqCst);
        Err(self.not_supported(super::Operation::ChartRange))
    }

    async fn fetch_chart(
        &self,
        symbol: &str,
        _: crate::Interval,
        range: crate::TimeRange,
    ) -> Result<Chart> {
        self.chart_calls.fetch_add(1, Ordering::SeqCst);
        tokio::task::yield_now().await;
        if self.slow_chart == Some(symbol) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        if self.failing_chart == Some(symbol) {
            return Err(crate::error::FinanceError::server(
                502,
                "chart upstream failed",
            ));
        }
        Ok(init!(Chart {
            symbol: symbol.to_string(),
            meta: ChartMeta::default(),
            candles: (0..5)
                .map(|day| {
                    let close = 100.0 + day as f64;
                    crate::models::chart::Candle::__new(
                        1_700_000_000 + day * 86_400,
                        close,
                        close,
                        close,
                        close,
                        1_000.0,
                        None,
                        Some(Provider::Yahoo),
                    )
                })
                .collect(),
            interval: None,
            range: Some(range),
            provider_id: Some(Provider::Yahoo),
        }))
    }

    async fn fetch_spark(
        &self,
        symbols: &[&str],
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<Vec<(String, Spark)>> {
        self.spark_symbols
            .fetch_add(symbols.len(), Ordering::SeqCst);
        Ok(symbols
            .iter()
            .map(|symbol| {
                let symbol = finance_query_types::ticker_key(symbol).into_owned();
                let spark = init!(Spark {
                    symbol: symbol.clone(),
                    closes: vec![100.0],
                    ..Default::default()
                });
                (symbol, spark)
            })
            .collect())
    }
}

#[async_trait::async_trait]
impl CorporateProvider for CountingProvider {
    async fn fetch_news(&self, _: &str) -> Result<Vec<News>> {
        self.news_calls.fetch_add(1, Ordering::SeqCst);
        tokio::task::yield_now().await;
        Ok(Vec::new())
    }

    async fn fetch_events(&self, symbol: &str) -> Result<ChartEvents> {
        self.events_calls.fetch_add(1, Ordering::SeqCst);
        // A real network fetch always suspends; without a yield the mock resolves
        // inline and concurrent callers can never actually interleave.
        tokio::task::yield_now().await;
        if self.failing_events == Some(symbol) {
            return Err(crate::error::FinanceError::server(
                502,
                "events upstream failed",
            ));
        }
        Ok(ChartEvents::default())
    }

    async fn fetch_similar_symbols(
        &self,
        _: &str,
        _: u32,
    ) -> Result<Vec<crate::models::corporate::recommendation::SimilarSymbol>> {
        Ok(vec![init!(
            crate::models::corporate::recommendation::SimilarSymbol {
                symbol: "PEER".to_string(),
                score: Some(1.0),
            }
        )])
    }
}

#[async_trait::async_trait]
impl OptionsProvider for CountingProvider {
    async fn fetch_options(
        &self,
        symbol: &str,
        date: Option<chrono::NaiveDate>,
    ) -> Result<Options> {
        self.options_calls.fetch_add(1, Ordering::SeqCst);
        if self.failing_options == Some(symbol) {
            return Err(crate::error::FinanceError::server(
                502,
                "options upstream failed",
            ));
        }
        if let Some((failing, error)) = self.failing_dated_options
            && date.is_some()
            && failing == symbol
        {
            return Err(error());
        }
        Ok(Options {
            underlying_symbol: None,
            expiration_dates: self.option_expiration.into_iter().collect(),
            strikes: Vec::new(),
            chains: Vec::new(),
            provider_id: Some(Provider::Yahoo),
        })
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for CountingProvider {
    fn as_quote(&self) -> Option<&dyn QuoteProvider> {
        Some(self)
    }
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
    fn as_corporate(&self) -> Option<&dyn CorporateProvider> {
        Some(self)
    }
    fn as_options(&self) -> Option<&dyn OptionsProvider> {
        Some(self)
    }
}

/// An Alpha Vantage stand-in whose quote calls are all rate-limited.
#[cfg(feature = "alphavantage")]
pub struct RateLimitedQuotes;

#[cfg(feature = "alphavantage")]
impl ProviderCore for RateLimitedQuotes {
    fn id(&self) -> Provider {
        Provider::AlphaVantage
    }
}

#[cfg(feature = "alphavantage")]
#[async_trait::async_trait]
impl QuoteProvider for RateLimitedQuotes {
    async fn fetch_quote(&self, _: &str) -> Result<QuoteSummaryResponse> {
        Err(FinanceError::rate_limited(None))
    }

    async fn fetch_quotes_batch(&self, _: &[&str]) -> Result<Vec<(String, QuoteSummaryResponse)>> {
        Err(FinanceError::rate_limited(None))
    }
}

#[cfg(feature = "alphavantage")]
#[async_trait::async_trait]
impl ProviderAdapter for RateLimitedQuotes {
    fn as_quote(&self) -> Option<&dyn QuoteProvider> {
        Some(self)
    }
}

/// `providers` in order on the `QUOTE` route.
pub fn quote_route(providers: Vec<Arc<dyn ProviderAdapter>>) -> Arc<ProviderSet> {
    let ids: Vec<Provider> = providers.iter().map(|p| p.id()).collect();
    Arc::new(ProviderSet::new(
        providers,
        Routes::new(Fetch::Sequential).route(super::Capability::QUOTE, ids),
    ))
}

pub fn provider_set(provider: Arc<CountingProvider>) -> Arc<ProviderSet> {
    Arc::new(ProviderSet::new(
        vec![provider as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    ))
}

/// An economic provider whose release-dates fetch fails with `error()`.
pub struct FailingReleaseDates(pub MakeError);

impl ProviderCore for FailingReleaseDates {
    fn id(&self) -> Provider {
        Provider::custom("failing-releases")
    }
}

#[async_trait::async_trait]
impl super::EconomicProvider for FailingReleaseDates {
    async fn fetch_economic_series(
        &self,
        _: &str,
    ) -> Result<crate::models::economic::EconomicSeries> {
        Err(self.not_supported(super::Operation::EconomicSeries))
    }

    async fn fetch_economic_release_dates(
        &self,
    ) -> Result<Vec<crate::models::economic::ReleaseDate>> {
        Err((self.0)())
    }
}

impl ProviderAdapter for FailingReleaseDates {
    fn as_economic(&self) -> Option<&dyn super::EconomicProvider> {
        Some(self)
    }
}

/// [`provider_set`] with `ECONOMIC` routed to `economic`.
pub fn provider_set_with_economic(
    provider: Arc<CountingProvider>,
    economic: Arc<dyn ProviderAdapter>,
) -> Arc<ProviderSet> {
    let route = [economic.id()];
    Arc::new(ProviderSet::new(
        vec![provider as Arc<dyn ProviderAdapter>, economic],
        Routes::new(Fetch::Sequential).route(super::Capability::ECONOMIC, route),
    ))
}

/// A FRED stand-in that schedules one CPI release tomorrow.
#[cfg(feature = "fred")]
pub struct ScheduledFred;

#[cfg(feature = "fred")]
impl ProviderCore for ScheduledFred {
    fn id(&self) -> Provider {
        Provider::Fred
    }
}

#[cfg(feature = "fred")]
#[async_trait::async_trait]
impl super::EconomicProvider for ScheduledFred {
    async fn fetch_economic_series(
        &self,
        _: &str,
    ) -> Result<crate::models::economic::EconomicSeries> {
        Err(self.not_supported(super::Operation::EconomicSeries))
    }

    async fn fetch_economic_release_dates(
        &self,
    ) -> Result<Vec<crate::models::economic::ReleaseDate>> {
        Ok(vec![crate::models::economic::ReleaseDate {
            release_id: 10,
            release_name: "Consumer Price Index".to_string(),
            date: (chrono::Utc::now() + chrono::Duration::days(1)).date_naive(),
        }])
    }
}

#[cfg(feature = "fred")]
#[async_trait::async_trait]
impl ProviderAdapter for ScheduledFred {
    fn as_economic(&self) -> Option<&dyn super::EconomicProvider> {
        Some(self)
    }
}

/// A news source that serves one crypto and one forex headline.
pub struct HeadlineDesk;

impl HeadlineDesk {
    fn headline(title: &str) -> Vec<News> {
        vec![News {
            title: title.to_string(),
            ..News::default()
        }]
    }
}

impl ProviderCore for HeadlineDesk {
    fn id(&self) -> Provider {
        Provider::custom("headlines")
    }
}

#[async_trait::async_trait]
impl super::CryptoProvider for HeadlineDesk {
    async fn fetch_crypto_quote(
        &self,
        _: &str,
        _: &str,
    ) -> Result<crate::models::crypto::CryptoQuote> {
        Err(self.not_supported(super::Operation::CryptoQuote))
    }

    async fn fetch_crypto_news(&self, _: u32) -> Result<Vec<News>> {
        Ok(Self::headline("Bitcoin soars to a great record high"))
    }
}

#[async_trait::async_trait]
impl super::ForexProvider for HeadlineDesk {
    async fn fetch_forex_quote(
        &self,
        _: &str,
        _: &str,
    ) -> Result<crate::models::forex::ForexQuote> {
        Err(self.not_supported(super::Operation::ForexQuote))
    }

    async fn fetch_forex_news(&self, _: u32) -> Result<Vec<News>> {
        Ok(Self::headline(
            "Dollar slumps in a terrible, painful selloff",
        ))
    }
}

impl ProviderAdapter for HeadlineDesk {
    fn as_crypto(&self) -> Option<&dyn super::CryptoProvider> {
        Some(self)
    }

    fn as_forex(&self) -> Option<&dyn super::ForexProvider> {
        Some(self)
    }
}
