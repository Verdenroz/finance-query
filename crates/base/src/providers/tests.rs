//! Tests for the provider registry, routing table, and dispatch.

use crate::init;
use std::sync::Arc;

use super::*;
use crate::error::{FinanceError, Result};

/// A CHART-capable provider that does not implement spark. It exercises the
/// default trait method and proves spark now dispatches through the set.
struct NoSparkProvider;

impl ProviderCore for NoSparkProvider {
    fn id(&self) -> Provider {
        Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl ChartProvider for NoSparkProvider {
    async fn fetch_chart(
        &self,
        _: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        Err(FinanceError::Internal(
            "not exercised by these tests".into(),
        ))
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for NoSparkProvider {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

#[test]
fn capabilities_derive_from_accessors() {
    let caps = ProviderAdapter::capabilities(&NoSparkProvider);
    assert_eq!(caps, Capability::CHART);
    assert!(!caps.contains(Capability::QUOTE));
}

struct MarketsOnlyProvider;

impl ProviderCore for MarketsOnlyProvider {
    fn id(&self) -> Provider {
        Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl CryptoProvider for MarketsOnlyProvider {
    async fn fetch_crypto_quote(
        &self,
        _: &str,
        _: &str,
    ) -> Result<crate::models::crypto::CryptoQuote> {
        Err(FinanceError::Internal(
            "not exercised by these tests".into(),
        ))
    }
}

#[async_trait::async_trait]
impl ForexProvider for MarketsOnlyProvider {
    async fn fetch_forex_quote(
        &self,
        _: &str,
        _: &str,
    ) -> Result<crate::models::forex::ForexQuote> {
        Err(FinanceError::Internal(
            "not exercised by these tests".into(),
        ))
    }
}

#[async_trait::async_trait]
impl EconomicProvider for MarketsOnlyProvider {
    async fn fetch_economic_series(
        &self,
        _: &str,
    ) -> Result<crate::models::economic::EconomicSeries> {
        Err(FinanceError::Internal(
            "not exercised by these tests".into(),
        ))
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for MarketsOnlyProvider {
    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }
    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }
}

#[test]
fn capabilities_report_crypto_forex_economic_without_features() {
    let caps = ProviderAdapter::capabilities(&MarketsOnlyProvider);
    assert_eq!(
        caps,
        Capability::CRYPTO | Capability::FOREX | Capability::ECONOMIC
    );
}

struct MoversOnlyProvider;

impl ProviderCore for MoversOnlyProvider {
    fn id(&self) -> Provider {
        Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl MarketProvider for MoversOnlyProvider {
    async fn fetch_market_movers(
        &self,
        _: crate::models::market::performance::MoverDirection,
    ) -> Result<Vec<crate::models::market::performance::MoverQuote>> {
        Err(FinanceError::Internal(
            "not exercised by these tests".into(),
        ))
    }
}

#[tokio::test]
async fn pe_defaults_report_their_own_operation() {
    let sector = MoversOnlyProvider.fetch_sector_pe().await.unwrap_err();
    let industry = MoversOnlyProvider.fetch_industry_pe().await.unwrap_err();
    assert!(matches!(
        sector,
        FinanceError::NotSupported {
            operation: Operation::SectorPe,
            ..
        }
    ));
    assert!(matches!(
        industry,
        FinanceError::NotSupported {
            operation: Operation::IndustryPe,
            ..
        }
    ));
}

#[tokio::test]
async fn fetch_spark_defaults_to_not_supported() {
    let err = NoSparkProvider
        .fetch_spark(
            &["AAPL"],
            crate::Interval::OneDay,
            crate::TimeRange::FiveDays,
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        FinanceError::NotSupported {
            operation: Operation::Spark,
            ..
        }
    ));
}

#[tokio::test]
async fn spark_routes_through_provider_set() {
    // The CHART default route resolves to the "yahoo"-id provider; routing a
    // provider that lacks spark must surface an error rather than silently
    // hitting a hardcoded Yahoo client.
    let set = ProviderSet::new(
        vec![Arc::new(NoSparkProvider)],
        Routes::new(Fetch::Sequential),
    );
    let result = set
        .fetch(Capability::CHART, |p| {
            let p = p.clone();
            async move {
                p.as_chart()
                    .ok_or_else(|| p.not_supported(Operation::Spark))?
                    .fetch_spark(
                        &["AAPL"],
                        crate::Interval::OneDay,
                        crate::TimeRange::FiveDays,
                    )
                    .await
            }
        })
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn all_candidates_unsupported_surfaces_precise_operation() {
    // NoSparkProvider supports CHART but not spark: the final error must
    // name the spark operation, not collapse to NoProviderAvailable(CHART).
    let set = ProviderSet::new(
        vec![Arc::new(NoSparkProvider)],
        Routes::new(Fetch::Sequential),
    );
    let err = set
        .fetch(Capability::CHART, |p| {
            let p = p.clone();
            async move {
                p.as_chart()
                    .ok_or_else(|| p.not_supported(Operation::Spark))?
                    .fetch_spark(
                        &["AAPL"],
                        crate::Interval::OneDay,
                        crate::TimeRange::FiveDays,
                    )
                    .await
            }
        })
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        FinanceError::NotSupported {
            operation: Operation::Spark,
            ..
        }
    ));
}

struct NoSparkEdgar;

impl ProviderCore for NoSparkEdgar {
    fn id(&self) -> Provider {
        Provider::Edgar
    }
}

#[async_trait::async_trait]
impl ChartProvider for NoSparkEdgar {
    async fn fetch_chart(
        &self,
        _: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        Err(FinanceError::Internal("not exercised".into()))
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for NoSparkEdgar {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

#[tokio::test]
async fn several_decliners_name_every_provider_tried() {
    let routes =
        Routes::new(Fetch::Sequential).route(Capability::CHART, [Provider::Yahoo, Provider::Edgar]);
    let set = ProviderSet::new(
        vec![Arc::new(NoSparkProvider), Arc::new(NoSparkEdgar)],
        routes,
    );
    let err = set
        .fetch(Capability::CHART, |p| {
            let p = p.clone();
            async move {
                p.as_chart()
                    .ok_or_else(|| p.not_supported(Operation::Spark))?
                    .fetch_spark(
                        &["AAPL"],
                        crate::Interval::OneDay,
                        crate::TimeRange::FiveDays,
                    )
                    .await
            }
        })
        .await
        .unwrap_err();
    match err {
        FinanceError::NoProviderSupports { operation, tried } => {
            assert_eq!(operation, Operation::Spark);
            assert_eq!(tried, vec![Provider::Yahoo, Provider::Edgar]);
        }
        other => panic!("got {other:?}"),
    }
}

#[tokio::test]
async fn real_errors_outrank_not_supported_in_final_error() {
    // Two candidates: one lacking the op (NotSupported), one failing for
    // real. The real failure is the actionable error and must win.
    struct FailingChartProvider;
    impl ProviderCore for FailingChartProvider {
        fn id(&self) -> Provider {
            Provider::Edgar
        }
    }
    #[async_trait::async_trait]
    impl ChartProvider for FailingChartProvider {
        async fn fetch_chart(
            &self,
            _: &str,
            _: crate::Interval,
            _: crate::TimeRange,
        ) -> Result<crate::models::chart::Chart> {
            Err(FinanceError::Internal("upstream 500".into()))
        }
        async fn fetch_spark(
            &self,
            _: &[&str],
            _: crate::Interval,
            _: crate::TimeRange,
        ) -> Result<Vec<(String, crate::models::chart::spark::Spark)>> {
            Err(FinanceError::Internal("upstream 500".into()))
        }
    }
    #[async_trait::async_trait]
    impl ProviderAdapter for FailingChartProvider {
        fn as_chart(&self) -> Option<&dyn ChartProvider> {
            Some(self)
        }
    }

    let routes =
        Routes::new(Fetch::Sequential).route(Capability::CHART, [Provider::Yahoo, Provider::Edgar]);
    let set = ProviderSet::new(
        vec![Arc::new(NoSparkProvider), Arc::new(FailingChartProvider)],
        routes,
    );
    let err = set
        .fetch(Capability::CHART, |p| {
            let p = p.clone();
            async move {
                p.as_chart()
                    .ok_or_else(|| p.not_supported(Operation::Spark))?
                    .fetch_spark(
                        &["AAPL"],
                        crate::Interval::OneDay,
                        crate::TimeRange::FiveDays,
                    )
                    .await
            }
        })
        .await
        .unwrap_err();
    assert!(matches!(err, FinanceError::Internal(_)), "got {err:?}");
}

/// A [`ChartProvider`] that returns `RateLimited` for its first
/// `fail_times` calls, then succeeds, for exercising [`RetryPolicy`].
struct FlakyChartProvider {
    id: Provider,
    fail_times: usize,
    retry_after: std::time::Duration,
    calls: std::sync::atomic::AtomicUsize,
}

impl FlakyChartProvider {
    fn new(id: Provider, fail_times: usize) -> Self {
        Self {
            id,
            fail_times,
            retry_after: std::time::Duration::from_secs(0),
            calls: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn retry_after(self, retry_after: std::time::Duration) -> Self {
        Self {
            retry_after,
            ..self
        }
    }

    fn call_count(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl ProviderCore for FlakyChartProvider {
    fn id(&self) -> Provider {
        self.id
    }
}

#[async_trait::async_trait]
impl ChartProvider for FlakyChartProvider {
    async fn fetch_chart(
        &self,
        symbol: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n < self.fail_times {
            return Err(FinanceError::rate_limited(Some(self.retry_after)));
        }
        Ok(init!(crate::models::chart::Chart {
            symbol: symbol.to_string(),
            meta: Default::default(),
            candles: Vec::new(),
            interval: None,
            range: None,
            provider_id: Some(self.id),
        }))
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FlakyChartProvider {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

async fn fetch_chart_via(set: &ProviderSet) -> Result<crate::models::chart::Chart> {
    set.fetch(Capability::CHART, |p| {
        let p = p.clone();
        async move {
            p.as_chart()
                .ok_or_else(|| p.not_supported(Operation::Chart))?
                .fetch_chart("AAPL", crate::Interval::OneDay, crate::TimeRange::FiveDays)
                .await
        }
    })
    .await
}

#[tokio::test]
async fn no_retry_policy_means_a_single_attempt_per_candidate() {
    let provider = Arc::new(FlakyChartProvider::new(Provider::Yahoo, usize::MAX));
    let set = ProviderSet::new(
        vec![provider.clone() as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    );
    let err = fetch_chart_via(&set).await.unwrap_err();
    assert!(matches!(err, FinanceError::RateLimited { .. }));
    assert_eq!(
        provider.call_count(),
        1,
        "no retry policy set: exactly one attempt"
    );
}

#[tokio::test]
async fn retry_policy_retries_rate_limited_then_succeeds() {
    let provider = Arc::new(FlakyChartProvider::new(Provider::Yahoo, 2));
    let set = ProviderSet::new(
        vec![provider.clone() as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    )
    .with_retry_policy(Some(RetryPolicy::new(5)));

    let chart = fetch_chart_via(&set)
        .await
        .expect("should eventually succeed");
    assert_eq!(chart.symbol, "AAPL");
    // 2 failures + 1 success = 3 calls.
    assert_eq!(provider.call_count(), 3);
}

#[tokio::test]
async fn retry_policy_exhausts_and_falls_through_to_next_provider() {
    let always_limited = Arc::new(FlakyChartProvider::new(Provider::Yahoo, usize::MAX));
    let succeeds = Arc::new(FlakyChartProvider::new(Provider::Edgar, 0));
    let routes =
        Routes::new(Fetch::Sequential).route(Capability::CHART, [Provider::Yahoo, Provider::Edgar]);
    let set = ProviderSet::new(
        vec![
            always_limited.clone() as Arc<dyn ProviderAdapter>,
            succeeds.clone() as Arc<dyn ProviderAdapter>,
        ],
        routes,
    )
    .with_retry_policy(Some(RetryPolicy::new(3)));

    let chart = fetch_chart_via(&set).await.expect("falls through to Edgar");
    assert_eq!(chart.provider_id, Some(Provider::Edgar));
    // Exhausts all 3 attempts on the first candidate before falling through.
    assert_eq!(always_limited.call_count(), 3);
    assert_eq!(succeeds.call_count(), 1);
}

#[tokio::test]
async fn a_hint_within_the_cap_is_retried() {
    let provider = Arc::new(
        FlakyChartProvider::new(Provider::Yahoo, 1)
            .retry_after(std::time::Duration::from_millis(1)),
    );
    let set = ProviderSet::new(
        vec![provider.clone() as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    )
    .with_retry_policy(Some(RetryPolicy::new(3)));

    fetch_chart_via(&set).await.expect("retried after the hint");
    assert_eq!(provider.call_count(), 2);
}

#[tokio::test]
async fn a_hint_beyond_the_cap_falls_through_without_waiting() {
    let exhausted = Arc::new(
        FlakyChartProvider::new(Provider::Yahoo, usize::MAX)
            .retry_after(std::time::Duration::from_secs(86_400)),
    );
    let succeeds = Arc::new(FlakyChartProvider::new(Provider::Edgar, 0));
    let routes =
        Routes::new(Fetch::Sequential).route(Capability::CHART, [Provider::Yahoo, Provider::Edgar]);
    let set = ProviderSet::new(
        vec![
            exhausted.clone() as Arc<dyn ProviderAdapter>,
            succeeds.clone() as Arc<dyn ProviderAdapter>,
        ],
        routes,
    )
    .with_retry_policy(Some(RetryPolicy::new(3)));

    let chart = tokio::time::timeout(std::time::Duration::from_secs(5), fetch_chart_via(&set))
        .await
        .expect("returned without sleeping on the hint")
        .expect("falls through to Edgar");
    assert_eq!(chart.provider_id, Some(Provider::Edgar));
    assert_eq!(exhausted.call_count(), 1);
}

#[tokio::test]
async fn health_reflects_failures_and_recovers_after_success() {
    let provider = Arc::new(FlakyChartProvider::new(Provider::Yahoo, 1));
    let set = ProviderSet::new(
        vec![provider.clone() as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    );

    // First call fails (RateLimited), recorded as a failure.
    assert!(fetch_chart_via(&set).await.is_err());
    let health = set.health();
    assert_eq!(health.len(), 1);
    assert_eq!(health[0].provider, Provider::Yahoo);
    assert_eq!(health[0].recent_failures, 1);
    assert!(health[0].last_error.is_some());

    // Second call succeeds, clearing last_error.
    assert!(fetch_chart_via(&set).await.is_ok());
    let health = set.health();
    assert_eq!(health[0].recent_successes, 1);
    assert!(health[0].last_error.is_none());
}

/// A provider that only implements `as_quote`, so a CHART dispatch hits
/// its `NotSupported` path, which must not count against its health.
struct QuoteOnlyProvider;

impl ProviderCore for QuoteOnlyProvider {
    fn id(&self) -> Provider {
        Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for QuoteOnlyProvider {}

#[tokio::test]
async fn not_supported_is_excluded_from_health_accounting() {
    let set = ProviderSet::new(
        vec![Arc::new(QuoteOnlyProvider) as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    );
    // Goes through the real `record_health`, not a copy of its match.
    assert!(fetch_chart_via(&set).await.is_err());

    let health = set.health();
    assert!(health[0].is_healthy);
    assert_eq!(health[0].recent_successes, 0);
    assert_eq!(health[0].recent_failures, 0);
    assert!(health[0].last_error.is_none());
}

struct UnknownSymbolProvider;

impl ProviderCore for UnknownSymbolProvider {
    fn id(&self) -> Provider {
        Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl ChartProvider for UnknownSymbolProvider {
    async fn fetch_chart(
        &self,
        symbol: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        Err(FinanceError::symbol_not_found(symbol, "no such ticker"))
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for UnknownSymbolProvider {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

#[tokio::test]
async fn symbol_not_found_is_excluded_from_health_accounting() {
    let set = ProviderSet::new(
        vec![Arc::new(UnknownSymbolProvider) as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    );
    for _ in 0..5 {
        let err = fetch_chart_via(&set).await.unwrap_err();
        assert!(err.is_not_found(), "got {err:?}");
    }

    let health = set.health();
    assert!(health[0].is_healthy);
    assert_eq!(health[0].recent_failures, 0);
    assert!(health[0].last_error.is_none());
}

struct RejectingProvider(fn() -> FinanceError);

impl ProviderCore for RejectingProvider {
    fn id(&self) -> Provider {
        Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl ChartProvider for RejectingProvider {
    async fn fetch_chart(
        &self,
        _: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        Err((self.0)())
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for RejectingProvider {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

async fn assert_excluded_from_health(error: fn() -> FinanceError) {
    let set = ProviderSet::new(
        vec![Arc::new(RejectingProvider(error)) as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    );
    assert!(fetch_chart_via(&set).await.is_err());

    let health = set.health();
    assert_eq!(health[0].recent_failures, 0);
    assert!(health[0].last_error.is_none());
}

#[tokio::test]
async fn provider_not_configured_is_excluded_from_health_accounting() {
    assert_excluded_from_health(|| {
        FinanceError::provider_not_configured(Provider::Yahoo, "YAHOO_API_KEY")
    })
    .await;
}

#[tokio::test]
async fn invalid_parameter_is_excluded_from_health_accounting() {
    assert_excluded_from_health(|| {
        FinanceError::invalid_parameter("interval", "not served over this range")
    })
    .await;
}

#[test]
fn a_route_without_a_mode_uses_the_table_default() {
    let routes = Routes::new(Fetch::Parallel).route(Capability::QUOTE, [Provider::Yahoo]);
    assert_eq!(routes.fetch_mode_for(Capability::QUOTE), Fetch::Parallel);
}

#[test]
fn a_route_mode_overrides_the_table_default() {
    let routes = Routes::new(Fetch::Parallel).route_with(
        Capability::FUNDAMENTALS,
        [Provider::Yahoo],
        Fetch::Sequential,
    );
    assert_eq!(
        routes.fetch_mode_for(Capability::FUNDAMENTALS),
        Fetch::Sequential
    );
    assert_eq!(routes.fetch_mode(), Fetch::Parallel);
}

#[test]
fn an_unrouted_capability_uses_the_table_default() {
    let routes = Routes::new(Fetch::Sequential).route_with(
        Capability::QUOTE,
        [Provider::Yahoo],
        Fetch::Parallel,
    );
    assert_eq!(routes.fetch_mode_for(Capability::CHART), Fetch::Sequential);
}

#[test]
fn modes_are_independent_across_capabilities() {
    let routes = Routes::new(Fetch::Sequential)
        .route_with(Capability::QUOTE, [Provider::Yahoo], Fetch::Parallel)
        .route(Capability::FUNDAMENTALS, [Provider::Yahoo]);
    assert_eq!(routes.fetch_mode_for(Capability::QUOTE), Fetch::Parallel);
    assert_eq!(
        routes.fetch_mode_for(Capability::FUNDAMENTALS),
        Fetch::Sequential
    );
}

struct CountingChartProvider {
    id: Provider,
    calls: std::sync::atomic::AtomicUsize,
}

impl CountingChartProvider {
    fn new(id: Provider) -> Self {
        Self {
            id,
            calls: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl ProviderCore for CountingChartProvider {
    fn id(&self) -> Provider {
        self.id
    }
}

#[async_trait::async_trait]
impl ChartProvider for CountingChartProvider {
    async fn fetch_chart(
        &self,
        symbol: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        tokio::task::yield_now().await;
        Ok(init!(crate::models::chart::Chart {
            symbol: symbol.to_string(),
            meta: Default::default(),
            candles: Vec::new(),
            interval: None,
            range: None,
            provider_id: Some(self.id),
        }))
    }
}

impl ProviderAdapter for CountingChartProvider {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

async fn chart_calls_under(routes: Routes) -> (usize, usize) {
    let first = Arc::new(CountingChartProvider::new(Provider::Yahoo));
    let second = Arc::new(CountingChartProvider::new(Provider::Edgar));
    let set = ProviderSet::new(
        vec![
            first.clone() as Arc<dyn ProviderAdapter>,
            second.clone() as Arc<dyn ProviderAdapter>,
        ],
        routes,
    );
    set.fetch(Capability::CHART, |p| {
        let p = p.clone();
        async move {
            p.as_chart()
                .ok_or_else(|| p.not_supported(Operation::Chart))?
                .fetch_chart("AAPL", crate::Interval::OneDay, crate::TimeRange::FiveDays)
                .await
        }
    })
    .await
    .expect("a provider succeeds");
    (first.calls(), second.calls())
}

#[tokio::test]
async fn a_sequential_route_stops_at_the_first_success() {
    let routes =
        Routes::new(Fetch::Sequential).route(Capability::CHART, [Provider::Yahoo, Provider::Edgar]);
    assert_eq!(chart_calls_under(routes).await, (1, 0));
}

#[tokio::test]
async fn route_with_parallel_overrides_a_sequential_default() {
    let routes = Routes::new(Fetch::Sequential).route_with(
        Capability::CHART,
        [Provider::Yahoo, Provider::Edgar],
        Fetch::Parallel,
    );
    assert_eq!(chart_calls_under(routes).await, (1, 1));
}

struct KeyObservingProvider {
    id: Provider,
    seen: std::sync::Mutex<Option<Option<String>>>,
}

impl KeyObservingProvider {
    fn new(id: Provider) -> Self {
        Self {
            id,
            seen: std::sync::Mutex::new(None),
        }
    }

    fn seen(&self) -> Option<String> {
        self.seen
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the adapter was called")
    }
}

impl ProviderCore for KeyObservingProvider {
    fn id(&self) -> Provider {
        self.id
    }
}

#[async_trait::async_trait]
impl ChartProvider for KeyObservingProvider {
    async fn fetch_chart(
        &self,
        symbol: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        let observed = crate::kit::keys::scoped_key("fmp").map(|k| k.api_key);
        *self.seen.lock().expect("not poisoned") = Some(observed);
        tokio::task::yield_now().await;
        Ok(init!(crate::models::chart::Chart {
            symbol: symbol.to_string(),
            meta: Default::default(),
            candles: Vec::new(),
            interval: None,
            range: None,
            provider_id: Some(self.id),
        }))
    }
}

impl ProviderAdapter for KeyObservingProvider {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

fn scoped_fmp(key: &str) -> crate::kit::keys::KeyMap {
    let mut keys = crate::kit::keys::KeyMap::new();
    keys.insert(
        "fmp",
        crate::kit::keys::ScopedKey::new(key.to_string(), std::time::Duration::from_secs(30)),
    );
    keys
}

async fn drive_chart(set: &ProviderSet) {
    set.fetch(Capability::CHART, |p| {
        let p = p.clone();
        async move {
            p.as_chart()
                .ok_or_else(|| p.not_supported(Operation::Chart))?
                .fetch_chart("AAPL", crate::Interval::OneDay, crate::TimeRange::FiveDays)
                .await
        }
    })
    .await
    .expect("a provider succeeds");
}

#[tokio::test]
async fn dispatch_publishes_a_scoped_key_to_the_adapter() {
    let provider = Arc::new(KeyObservingProvider::new(Provider::Yahoo));
    let set = ProviderSet::new(
        vec![provider.clone() as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    )
    .with_api_keys(scoped_fmp("scoped-key"));
    drive_chart(&set).await;
    assert_eq!(provider.seen(), Some("scoped-key".into()));
}

#[tokio::test]
async fn dispatch_without_scoped_keys_leaves_the_adapter_unscoped() {
    let provider = Arc::new(KeyObservingProvider::new(Provider::Yahoo));
    let set = ProviderSet::new(
        vec![provider.clone() as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential),
    );
    drive_chart(&set).await;
    assert_eq!(provider.seen(), None);
}

#[tokio::test]
async fn parallel_dispatch_publishes_the_scope_to_every_provider() {
    let first = Arc::new(KeyObservingProvider::new(Provider::Yahoo));
    let second = Arc::new(KeyObservingProvider::new(Provider::Edgar));
    let set = ProviderSet::new(
        vec![
            first.clone() as Arc<dyn ProviderAdapter>,
            second.clone() as Arc<dyn ProviderAdapter>,
        ],
        Routes::new(Fetch::Sequential).route_with(
            Capability::CHART,
            [Provider::Yahoo, Provider::Edgar],
            Fetch::Parallel,
        ),
    )
    .with_api_keys(scoped_fmp("scoped-key"));
    drive_chart(&set).await;
    assert_eq!(first.seen(), Some("scoped-key".into()));
    assert_eq!(second.seen(), Some("scoped-key".into()));
}

#[cfg(feature = "fred")]
mod injected_fred {
    use super::*;
    use crate::providers::build::Factory;
    use crate::providers::mock::{CountingProvider, ScheduledFred};

    const YAHOO_ONLY: &[(Provider, Factory)] =
        &[(Provider::Yahoo, |_, _| Ok(CountingProvider::new()))];

    async fn set_with(routes: Routes) -> Result<ProviderSet> {
        build_providers(
            &[Provider::Yahoo],
            vec![Arc::new(ScheduledFred)],
            &crate::config::ClientConfig::default(),
            routes,
            YAHOO_ONLY,
        )
        .await
    }

    fn is_yahoo_unsupported(err: &FinanceError) -> bool {
        matches!(
            err,
            FinanceError::NotSupported {
                provider: Provider::Yahoo,
                ..
            }
        )
    }

    #[tokio::test]
    async fn unrouted_set_still_serves_release_dates() {
        let set = set_with(Routes::new(Fetch::Sequential)).await.unwrap();

        let releases = set.economic_release_dates().await.unwrap();

        assert_eq!(releases[0].release_id, 10);
    }

    #[tokio::test]
    async fn a_route_without_release_dates_falls_back_to_fred() {
        let routes = Routes::new(Fetch::Sequential).route(Capability::ECONOMIC, [Provider::Yahoo]);
        let set = set_with(routes).await.unwrap();

        let releases = set.economic_release_dates().await.unwrap();

        assert_eq!(releases[0].release_id, 10);
    }

    #[tokio::test]
    async fn injection_leaves_other_capabilities_on_yahoo() {
        let set = set_with(Routes::new(Fetch::Sequential)).await.unwrap();

        let err = set
            .fetch(Capability::ECONOMIC, |p| {
                let p = p.clone();
                async move {
                    p.as_economic()
                        .ok_or_else(|| p.not_supported(Operation::EconomicSeries))?
                        .fetch_economic_series("CPIAUCSL")
                        .await
                }
            })
            .await
            .unwrap_err();

        assert!(is_yahoo_unsupported(&err));
    }
}

struct FailingWith {
    id: Provider,
    error: fn() -> FinanceError,
}

impl ProviderCore for FailingWith {
    fn id(&self) -> Provider {
        self.id
    }
}

#[async_trait::async_trait]
impl ChartProvider for FailingWith {
    async fn fetch_chart(
        &self,
        _: &str,
        _: crate::Interval,
        _: crate::TimeRange,
    ) -> Result<crate::models::chart::Chart> {
        Err((self.error)())
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FailingWith {
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}

async fn assert_reports(expected: fn() -> FinanceError, other: fn() -> FinanceError, fetch: Fetch) {
    for (first, second) in [(expected, other), (other, expected)] {
        let routes =
            Routes::new(fetch).route(Capability::CHART, [Provider::Yahoo, Provider::Edgar]);
        let set = ProviderSet::new(
            vec![
                Arc::new(FailingWith {
                    id: Provider::Yahoo,
                    error: first,
                }),
                Arc::new(FailingWith {
                    id: Provider::Edgar,
                    error: second,
                }),
            ],
            routes,
        );
        let err = fetch_chart_via(&set).await.unwrap_err();
        assert_eq!(
            std::mem::discriminant(&err),
            std::mem::discriminant(&expected()),
            "{fetch:?}: {first:?}, then {second:?}: got {err:?}",
            first = first(),
            second = second(),
        );
    }
}

fn rate_limited() -> FinanceError {
    FinanceError::rate_limited(None)
}

fn not_found() -> FinanceError {
    FinanceError::symbol_not_found("AAPL", "no data")
}

fn auth_failed() -> FinanceError {
    FinanceError::authentication_failed("bad key").with_provider(Provider::Fmp)
}

#[tokio::test]
async fn a_retriable_error_outranks_not_found() {
    assert_reports(rate_limited, not_found, Fetch::Sequential).await;
    assert_reports(rate_limited, not_found, Fetch::Parallel).await;
}

fn yahoo_session_failed() -> FinanceError {
    FinanceError::authentication_failed("crumb expired").with_provider(Provider::Yahoo)
}

#[tokio::test]
async fn a_retriable_auth_failure_outranks_not_found() {
    assert_reports(yahoo_session_failed, not_found, Fetch::Sequential).await;
    assert_reports(yahoo_session_failed, not_found, Fetch::Parallel).await;
}

#[tokio::test]
async fn not_found_outranks_an_auth_error() {
    assert_reports(not_found, auth_failed, Fetch::Sequential).await;
    assert_reports(not_found, auth_failed, Fetch::Parallel).await;
}

struct NoContracts;

impl ProviderCore for NoContracts {
    fn id(&self) -> Provider {
        Provider::Massive
    }
}

#[async_trait::async_trait]
impl OptionsProvider for NoContracts {
    async fn fetch_options(
        &self,
        symbol: &str,
        _: Option<chrono::NaiveDate>,
    ) -> Result<crate::models::options::Options> {
        Err(FinanceError::symbol_not_found(
            symbol,
            "no contracts expire on that date",
        ))
    }
}

impl ProviderAdapter for NoContracts {
    fn as_options(&self) -> Option<&dyn OptionsProvider> {
        Some(self)
    }
}

#[tokio::test]
async fn an_empty_options_answer_falls_through_to_the_next_provider() {
    let counting = super::mock::CountingProvider::new();
    let set = ProviderSet::new(
        vec![
            Arc::new(NoContracts) as Arc<dyn ProviderAdapter>,
            counting.clone() as Arc<dyn ProviderAdapter>,
        ],
        Routes::new(Fetch::Sequential)
            .route(Capability::OPTIONS, [Provider::Massive, Provider::Yahoo]),
    );

    let options = set
        .fetch(Capability::OPTIONS, |p| {
            let p = p.clone();
            async move {
                p.as_options()
                    .ok_or_else(|| p.not_supported(Operation::Options))?
                    .fetch_options("AAPL", chrono::NaiveDate::from_ymd_opt(2025, 1, 18))
                    .await
            }
        })
        .await
        .expect("the next provider answers");

    assert_eq!(options.provider_id, Some(Provider::Yahoo));
    assert_eq!(counting.options(), 1);
}
