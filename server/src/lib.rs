//! finance-query-server library: shared types and modules used by both the
//! HTTP server binary and the MCP server.

pub mod cache;
mod feed_dedup;
pub mod graphql;
pub mod lang;
pub mod limits;
pub mod metrics;
pub mod params;
pub mod rate_limit;
pub mod rejections;
pub mod responses;
pub mod services;

use finance_query::feeds::{FeedEntry, FeedSource};
use finance_query::streaming::{NewsStream, NewsStreamBuilder, PriceStream, PriceUpdate};
use finance_query::{FinanceError, StreamErrorKind};
use futures_util::{Stream, StreamExt};
use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio_stream::wrappers::BroadcastStream;

pub use feed_dedup::SentLinks;

/// Fan-out channel depth, matching the library's own price-stream capacity.
const FANOUT_CAPACITY: usize = 1024;

#[derive(Clone)]
pub struct AppState {
    pub cache: cache::Cache,
    pub stream_hub: StreamHub,
    pub feed_hub: FeedHub,
    /// Multi-provider routing for capabilities beyond Yahoo (e.g. Alpha
    /// Vantage-backed company profile/earnings/transcripts). `Providers`
    /// isn't `Clone`, hence the `Arc`.
    pub providers: Arc<finance_query::Providers>,
}

/// Which keyed providers are configured, driving [`route_table`].
struct ProviderFlags {
    fmp: bool,
    alphavantage: bool,
    fred: bool,
    massive: bool,
}

/// The capability → provider fallback list for every routed capability.
/// Keyless providers stay in the route unconditionally; keyed providers are
/// added only when their flag is set, so a capability never depends solely
/// on a key that isn't configured when a free alternative exists.
fn route_table(
    flags: ProviderFlags,
) -> Vec<(finance_query::Capability, Vec<finance_query::Provider>)> {
    use finance_query::{Capability, Provider};

    let mut routes = Vec::new();

    // Capabilities Yahoo already serves keyless: FMP/AV are additive alternates.
    for cap in [
        Capability::QUOTE,
        Capability::CHART,
        Capability::MARKET,
        Capability::OPTIONS,
    ] {
        let mut route = vec![Provider::Yahoo];
        if flags.fmp && cap != Capability::OPTIONS {
            route.push(Provider::Fmp); // FMP has no OptionsProvider impl
        }
        if flags.alphavantage {
            route.push(Provider::AlphaVantage);
        }
        routes.push((cap, route));
    }

    let mut corporate = vec![Provider::Yahoo];
    if flags.fmp {
        corporate.push(Provider::Fmp);
    }
    if flags.alphavantage {
        corporate.push(Provider::AlphaVantage);
    }
    corporate.push(Provider::Edgar); // press releases via 8-K exhibits
    routes.push((Capability::CORPORATE, corporate));

    let mut fundamentals = Vec::new();
    if flags.fmp {
        fundamentals.push(Provider::Fmp);
    }
    if flags.alphavantage {
        fundamentals.push(Provider::AlphaVantage);
    }
    fundamentals.push(Provider::Yahoo);
    fundamentals.push(Provider::Finra); // short-sale volume only
    routes.push((Capability::FUNDAMENTALS, fundamentals));

    let mut discovery = Vec::new();
    if flags.fmp {
        discovery.push(Provider::Fmp);
    }
    if flags.alphavantage {
        discovery.push(Provider::AlphaVantage);
    }
    discovery.push(Provider::Yahoo);
    discovery.push(Provider::LocalExchange); // static exchange table
    routes.push((Capability::DISCOVERY, discovery));

    let mut calendar = vec![Provider::Yahoo, Provider::LocalMarketCalendar];
    if flags.fmp {
        calendar.push(Provider::Fmp);
    }
    if flags.alphavantage {
        calendar.push(Provider::AlphaVantage);
    }
    calendar.push(Provider::Nasdaq);
    if flags.fred {
        calendar.push(Provider::Fred);
    }
    routes.push((Capability::CALENDAR, calendar));

    let mut commodities = vec![Provider::Yahoo];
    if flags.fmp {
        commodities.push(Provider::Fmp);
    }
    if flags.alphavantage {
        commodities.push(Provider::AlphaVantage);
    }
    routes.push((Capability::COMMODITIES, commodities));

    let mut indices = vec![Provider::Yahoo, Provider::Wikipedia];
    if flags.fmp {
        indices.push(Provider::Fmp); // INDICES has no AV route among integrated providers.
    }
    routes.push((Capability::INDICES, indices));

    routes.push((Capability::FUTURES, vec![Provider::Yahoo, Provider::Cftc]));

    let mut economic = Vec::new();
    if flags.fred {
        economic.push(Provider::Fred);
    }
    economic.push(Provider::WorldBank);
    economic.push(Provider::FiscalData);
    if flags.alphavantage {
        economic.push(Provider::AlphaVantage);
    }
    economic.push(Provider::Bls);
    routes.push((Capability::ECONOMIC, economic));

    let mut crypto = Vec::new();
    if flags.fmp {
        crypto.push(Provider::Fmp);
    }
    crypto.push(Provider::CoinGecko);
    crypto.push(Provider::Binance);
    crypto.push(Provider::Kraken);
    crypto.push(Provider::DefiLlama); // TVL and stablecoin supply only
    crypto.push(Provider::Gdelt); // market-wide news only
    routes.push((Capability::CRYPTO, crypto));

    let mut forex = Vec::new();
    if flags.fmp {
        forex.push(Provider::Fmp);
    }
    if flags.alphavantage {
        forex.push(Provider::AlphaVantage);
    }
    forex.push(Provider::Frankfurter);
    forex.push(Provider::Gdelt); // market-wide news only
    routes.push((Capability::FOREX, forex));

    let mut filings = Vec::new();
    if flags.fmp {
        filings.push(Provider::Fmp);
    }
    filings.push(Provider::Edgar);
    filings.push(Provider::CongressTrades);
    filings.push(Provider::Yahoo);
    routes.push((Capability::FILINGS, filings));

    if flags.massive {
        // Appended last so a Massive key widens reach without reordering the
        // providers already serving these capabilities.
        const MASSIVE_CAPS: [Capability; 13] = [
            Capability::QUOTE,
            Capability::CHART,
            Capability::OPTIONS,
            Capability::CORPORATE,
            Capability::FUNDAMENTALS,
            Capability::DISCOVERY,
            Capability::CALENDAR,
            Capability::INDICES,
            Capability::FUTURES,
            Capability::ECONOMIC,
            Capability::CRYPTO,
            Capability::FOREX,
            Capability::FILINGS,
        ];
        for (cap, route) in &mut routes {
            if MASSIVE_CAPS.contains(cap) {
                route.push(Provider::Massive);
            }
        }
    }

    routes
}

/// Attempts at the provider build. Covers Yahoo's live cookie + crumb
/// handshake, which a retry re-runs rather than replaying (only successful
/// sessions are cached), and any other transient failure a route depends on.
/// A non-retriable error, like a missing provider key, returns immediately.
const PROVIDER_BUILD_ATTEMPTS: u32 = 3;

/// Delay before the first retry, scaled by the attempt number.
const PROVIDER_BUILD_BACKOFF: Duration = Duration::from_millis(500);

/// Whether a failed build attempt should be retried rather than returned.
fn should_retry(err: &FinanceError, attempt: u32) -> bool {
    attempt < PROVIDER_BUILD_ATTEMPTS && err.is_retriable()
}

/// Whether a keyed provider's env var counts as configured: present and
/// non-blank. GitHub Actions renders `${{ secrets.X }}` for an unset secret
/// as an empty string, which still satisfies `env::var(..).is_ok()`.
fn key_configured(value: Option<&str>) -> bool {
    value.is_some_and(|v| !v.trim().is_empty())
}

/// Reads `var`, warning if it's set but blank rather than routing the
/// provider in with a singleton that never gets initialized.
fn keyed_flag(name: &str, var: &str) -> bool {
    let value = std::env::var(var).ok();
    let configured = key_configured(value.as_deref());
    if !configured && value.is_some() {
        tracing::warn!("{var} is set but empty; {name} is left out of routing");
    }
    configured
}

/// Build the multi-provider routing shared by `AppState`. Each keyed
/// provider is only routed in when its API key env var is set; a field
/// backed solely by an unconfigured provider falls through to
/// `NotSupported`, surfaced as a `501` by `finance_error_to_gql`.
///
/// Errors after [`PROVIDER_BUILD_ATTEMPTS`] rather than degrading to a
/// narrower set: a caller handed a partial route table answers
/// `NotSupported` for capabilities the deployment is configured to serve.
pub async fn build_providers() -> Result<Arc<finance_query::Providers>, FinanceError> {
    use finance_query::Providers;

    let log_routing = |name: &str, key: &str, enabled: bool| match enabled {
        true => tracing::info!("{name} routing enabled"),
        false => tracing::info!("{name} not configured (set {key} to enable)"),
    };
    let flags = ProviderFlags {
        fmp: keyed_flag("FMP", "FMP_API_KEY"),
        alphavantage: keyed_flag("Alpha Vantage", "ALPHAVANTAGE_API_KEY"),
        fred: keyed_flag("FRED", "FRED_API_KEY"),
        massive: keyed_flag("Massive", "MASSIVE_API_KEY")
            || keyed_flag("Massive", "POLYGON_API_KEY"),
    };
    log_routing("Alpha Vantage", "ALPHAVANTAGE_API_KEY", flags.alphavantage);
    log_routing("FMP", "FMP_API_KEY", flags.fmp);
    log_routing("FRED", "FRED_API_KEY", flags.fred);
    log_routing("Massive", "MASSIVE_API_KEY", flags.massive);

    let routes = route_table(flags);
    let mut attempt = 1;
    loop {
        let mut builder = Providers::builder();
        for (cap, route) in routes.clone() {
            builder = builder.route(cap, route);
        }
        match builder.build().await {
            Ok(providers) => return Ok(Arc::new(providers)),
            Err(e) => {
                if !should_retry(&e, attempt) {
                    return Err(e);
                }
                tracing::warn!(
                    "Provider routing build failed (attempt {attempt}/{PROVIDER_BUILD_ATTEMPTS}), retrying: {e}"
                );
                tokio::time::sleep(PROVIDER_BUILD_BACKOFF * attempt).await;
                attempt += 1;
            }
        }
    }
}

#[cfg(test)]
mod provider_routing_tests {
    use super::*;
    use finance_query::{Capability, Provider};

    fn route(routes: &[(Capability, Vec<Provider>)], cap: Capability) -> Option<&[Provider]> {
        routes
            .iter()
            .find(|(c, _)| *c == cap)
            .map(|(_, r)| r.as_slice())
    }

    #[test]
    fn a_blank_key_is_not_configured() {
        assert!(!key_configured(None));
        assert!(!key_configured(Some("")));
        assert!(!key_configured(Some("   ")));
        assert!(key_configured(Some("a-real-key")));
    }

    #[test]
    fn retriable_errors_retry_until_the_last_attempt() {
        let err = FinanceError::timeout(Duration::from_secs(5));
        assert!(should_retry(&err, 1));
        assert!(should_retry(&err, PROVIDER_BUILD_ATTEMPTS - 1));
        assert!(!should_retry(&err, PROVIDER_BUILD_ATTEMPTS));
    }

    #[test]
    fn a_config_error_never_retries() {
        let err = FinanceError::provider_not_configured(Provider::Fmp, "FMP_API_KEY");
        assert!(!should_retry(&err, 1));
    }

    #[test]
    fn no_keys_keeps_a_keyless_floor() {
        let routes = route_table(ProviderFlags {
            fmp: false,
            alphavantage: false,
            fred: false,
            massive: false,
        });
        assert_eq!(
            route(&routes, Capability::QUOTE),
            Some(&[Provider::Yahoo][..])
        );
        assert_eq!(
            route(&routes, Capability::CRYPTO),
            Some(
                &[
                    Provider::CoinGecko,
                    Provider::Binance,
                    Provider::Kraken,
                    Provider::DefiLlama,
                    Provider::Gdelt
                ][..]
            )
        );
        assert_eq!(
            route(&routes, Capability::FOREX),
            Some(&[Provider::Frankfurter, Provider::Gdelt][..])
        );
        assert_eq!(
            route(&routes, Capability::ECONOMIC),
            Some(&[Provider::WorldBank, Provider::FiscalData, Provider::Bls][..])
        );
        assert_eq!(
            route(&routes, Capability::DISCOVERY),
            Some(&[Provider::Yahoo, Provider::LocalExchange][..])
        );
        assert_eq!(
            route(&routes, Capability::INDICES),
            Some(&[Provider::Yahoo, Provider::Wikipedia][..])
        );
        assert_eq!(
            route(&routes, Capability::COMMODITIES),
            Some(&[Provider::Yahoo][..])
        );
        assert_eq!(
            route(&routes, Capability::FUTURES),
            Some(&[Provider::Yahoo, Provider::Cftc][..])
        );
        assert_eq!(
            route(&routes, Capability::CALENDAR),
            Some(
                &[
                    Provider::Yahoo,
                    Provider::LocalMarketCalendar,
                    Provider::Nasdaq
                ][..]
            )
        );
        assert_eq!(
            route(&routes, Capability::FILINGS),
            Some(&[Provider::Edgar, Provider::CongressTrades, Provider::Yahoo][..])
        );
    }

    #[test]
    fn fmp_key_adds_fmp_everywhere_it_serves_but_not_options() {
        let routes = route_table(ProviderFlags {
            fmp: true,
            alphavantage: false,
            fred: false,
            massive: false,
        });
        assert!(
            route(&routes, Capability::QUOTE)
                .unwrap()
                .contains(&Provider::Fmp)
        );
        assert!(
            !route(&routes, Capability::OPTIONS)
                .unwrap()
                .contains(&Provider::Fmp)
        );
        assert_eq!(
            route(&routes, Capability::INDICES),
            Some(&[Provider::Yahoo, Provider::Wikipedia, Provider::Fmp][..])
        );
        assert_eq!(
            route(&routes, Capability::FILINGS),
            Some(
                &[
                    Provider::Fmp,
                    Provider::Edgar,
                    Provider::CongressTrades,
                    Provider::Yahoo
                ][..]
            )
        );
    }

    #[test]
    fn fundamentals_always_has_a_yahoo_floor() {
        let routes = route_table(ProviderFlags {
            fmp: true,
            alphavantage: true,
            fred: false,
            massive: false,
        });
        let fundamentals = route(&routes, Capability::FUNDAMENTALS).unwrap();
        let position = |p| fundamentals.iter().position(|q| *q == p);
        assert!(position(Provider::Yahoo) > position(Provider::Fmp));
        assert!(position(Provider::Yahoo) > position(Provider::AlphaVantage));
    }

    #[test]
    fn keyless_providers_are_reachable_with_no_key_set() {
        let routes = route_table(ProviderFlags {
            fmp: false,
            alphavantage: false,
            fred: false,
            massive: false,
        });
        let serves = |cap, provider| route(&routes, cap).unwrap().contains(&provider);
        assert!(serves(Capability::FUNDAMENTALS, Provider::Finra));
        assert!(serves(Capability::CRYPTO, Provider::DefiLlama));
        assert!(serves(Capability::CRYPTO, Provider::Gdelt));
        assert!(serves(Capability::FOREX, Provider::Gdelt));
        assert!(serves(Capability::FUTURES, Provider::Cftc));
        assert!(serves(Capability::DISCOVERY, Provider::LocalExchange));
        assert!(serves(Capability::ECONOMIC, Provider::Bls));
    }

    #[test]
    fn a_massive_key_appends_without_reordering() {
        let keyless = route_table(ProviderFlags {
            fmp: false,
            alphavantage: false,
            fred: false,
            massive: false,
        });
        let keyed = route_table(ProviderFlags {
            fmp: false,
            alphavantage: false,
            fred: false,
            massive: true,
        });
        for (cap, before) in &keyless {
            let after = route(&keyed, *cap).unwrap();
            match after.len() == before.len() {
                true => assert_eq!(after, before.as_slice()),
                false => {
                    assert_eq!(&after[..before.len()], before.as_slice());
                    assert_eq!(after.last(), Some(&Provider::Massive));
                }
            }
        }
        assert!(
            route(&keyed, Capability::QUOTE)
                .unwrap()
                .contains(&Provider::Massive)
        );
    }

    #[test]
    fn massive_stays_out_of_capabilities_it_does_not_serve() {
        let routes = route_table(ProviderFlags {
            fmp: false,
            alphavantage: false,
            fred: false,
            massive: true,
        });
        assert!(
            !route(&routes, Capability::MARKET)
                .unwrap()
                .contains(&Provider::Massive)
        );
        assert!(
            !route(&routes, Capability::COMMODITIES)
                .unwrap()
                .contains(&Provider::Massive)
        );
    }
}

/// One price tick plus its wire JSON, shared by every connected client.
///
/// Serializing per client rebuilt identical JSON once per client per tick; the
/// first consumer that needs the wire form now builds it for all of them, and
/// consumers that never need it (GraphQL) pay nothing.
pub struct SharedTick {
    update: PriceUpdate,
    json: OnceLock<Arc<str>>,
}

impl SharedTick {
    fn new(update: PriceUpdate) -> Self {
        Self {
            update,
            json: OnceLock::new(),
        }
    }

    /// The decoded tick.
    pub fn update(&self) -> &PriceUpdate {
        &self.update
    }

    /// The tick's JSON encoding, built once and shared.
    pub fn json(&self) -> Arc<str> {
        self.json
            .get_or_init(|| {
                serde_json::to_string(&self.update)
                    .unwrap_or_default()
                    .into()
            })
            .clone()
    }
}

/// One fan-out item: an update, or the error that ended the upstream stream.
pub type HubEvent<T = Arc<SharedTick>> = Result<T, Arc<FinanceError>>;

/// A per-client receiver over a hub's shared fan-out.
///
/// It stays open while nothing is subscribed. When the upstream fails it
/// yields that error once and ends.
pub struct HubStream<T> {
    inner: BroadcastStream<HubEvent<T>>,
}

/// A client's receiver on the [`StreamHub`].
pub type TickStream = HubStream<Arc<SharedTick>>;

impl<T: Clone + Send + 'static> Stream for HubStream<T> {
    type Item = HubEvent<T>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            match Pin::new(&mut this.inner).poll_next(cx) {
                Poll::Ready(Some(Ok(event))) => return Poll::Ready(Some(event)),
                // A lag means this client missed updates, not that the feed ended.
                Poll::Ready(Some(Err(_))) => continue,
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// The form a symbol is ref-counted under on the price stream: trimmed and
/// uppercase, as ticks carry it, and `None` when blank.
pub fn stream_symbol(raw: &str) -> Option<String> {
    Some(raw.trim().to_uppercase()).filter(|s| !s.is_empty())
}

/// Process-wide hub that maintains a single upstream Yahoo Finance stream.
///
/// Multiple downstream WebSocket clients can subscribe/unsubscribe to symbols.
/// Symbol subscriptions are ref-counted so each symbol is only subscribed once upstream.
#[derive(Clone, Default)]
pub struct StreamHub {
    inner: Arc<tokio::sync::Mutex<StreamHubInner>>,
    /// Serializes upstream creation so concurrent first subscribers share one
    /// connect, without holding `inner` while it runs.
    connect_lock: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default)]
struct StreamHubInner {
    /// Subscription changes queued for the live upstream.
    upstream: Option<mpsc::UnboundedSender<UpstreamChange<String>>>,
    /// Re-broadcast of `upstream` carrying shareable ticks.
    fanout: Option<broadcast::Sender<HubEvent>>,
    pump: Option<tokio::task::JoinHandle<()>>,
    symbol_ref_counts: HashMap<String, usize>,
    /// Failed upstream connects so far and the latest error, so subscribers
    /// queued behind a failed connect share its outcome.
    connect_failures: u64,
    last_connect_error: Option<(StreamErrorKind, String)>,
}

/// Whether `error` reports skipped updates on a stream that is still running.
pub fn is_lag(error: &FinanceError) -> bool {
    matches!(
        error,
        FinanceError::Stream {
            kind: StreamErrorKind::Lagged,
            ..
        }
    )
}

/// Hub state that can forget an upstream which has failed.
trait DropUpstream {
    fn drop_upstream(&mut self);
}

impl DropUpstream for StreamHubInner {
    fn drop_upstream(&mut self) {
        self.fanout = None;
        self.pump = None;
        self.upstream = None;
    }
}

/// Read the upstream stream once and hand every client the same update.
///
/// An upstream error goes to every client, and the hub drops the dead
/// upstream so the next subscribe connects a new one. A lag is logged and
/// the pump carries on.
async fn pump_upstream<S, T, H>(
    mut upstream: S,
    fanout: broadcast::Sender<HubEvent<T>>,
    hub: Arc<tokio::sync::Mutex<H>>,
) where
    S: Stream<Item = Result<T, FinanceError>> + Unpin,
    H: DropUpstream,
{
    while let Some(update) = upstream.next().await {
        match update {
            Ok(update) => {
                let _ = fanout.send(Ok(update));
            }
            Err(e) if is_lag(&e) => tracing::warn!("Hub fell behind upstream: {e}"),
            Err(e) => {
                let mut inner = hub.lock().await;
                let _ = fanout.send(Err(Arc::new(e)));
                inner.drop_upstream();
                return;
            }
        }
    }
}

/// A subscription change for the upstream, applied in the order queued.
enum UpstreamChange<T> {
    Add(Vec<T>),
    Remove(Vec<T>),
}

/// Live subscription control of an upstream stream.
trait UpstreamControl<T>: Send + Sync + 'static {
    fn add(&self, items: Vec<T>) -> impl Future<Output = ()> + Send;
    fn remove(&self, items: Vec<T>) -> impl Future<Output = ()> + Send;
    fn close(&self) -> impl Future<Output = ()> + Send;
}

impl UpstreamControl<String> for PriceStream {
    async fn add(&self, symbols: Vec<String>) {
        self.add_symbols(symbols).await;
    }

    async fn remove(&self, symbols: Vec<String>) {
        self.remove_symbols(symbols).await;
    }

    async fn close(&self) {
        PriceStream::close(self).await;
    }
}

impl UpstreamControl<FeedSource> for NewsStream {
    async fn add(&self, sources: Vec<FeedSource>) {
        self.add_sources(sources).await;
    }

    async fn remove(&self, sources: Vec<FeedSource>) {
        self.remove_sources(sources).await;
    }

    async fn close(&self) {
        NewsStream::close(self).await;
    }
}

/// Hand `upstream` to a task that applies queued changes in order and closes
/// it once the returned sender is dropped. Queuing never waits, so an
/// upstream that stops reading commands holds no hub lock.
fn spawn_forwarder<T: Send + 'static>(
    upstream: impl UpstreamControl<T>,
) -> mpsc::UnboundedSender<UpstreamChange<T>> {
    let (changes_tx, mut changes) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(change) = changes.recv().await {
            match change {
                UpstreamChange::Add(symbols) => upstream.add(symbols).await,
                UpstreamChange::Remove(symbols) => upstream.remove(symbols).await,
            }
        }
        upstream.close().await;
    });
    changes_tx
}

impl StreamHubInner {
    /// Pump `upstream` into the fan-out clients already hold, or a new one.
    fn start_pump<S>(&mut self, upstream: S, hub: Arc<tokio::sync::Mutex<Self>>)
    where
        S: Stream<Item = Result<PriceUpdate, FinanceError>> + Unpin + Send + 'static,
    {
        let fanout = self
            .fanout
            .get_or_insert_with(|| broadcast::channel(FANOUT_CAPACITY).0)
            .clone();
        let ticks = upstream.map(|update| update.map(|u| Arc::new(SharedTick::new(u))));
        self.pump = Some(tokio::spawn(pump_upstream(ticks, fanout, hub)));
    }
}

impl StreamHub {
    /// Create a new empty hub.
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn resubscribe(&self) -> Option<TickStream> {
        let inner = self.inner.lock().await;
        inner.fanout.as_ref().map(|fanout| HubStream {
            inner: BroadcastStream::new(fanout.subscribe()),
        })
    }

    /// Count `symbols` against the shared upstream, creating it if needed.
    ///
    /// Counts are taken only once the subscribe succeeds, so a caller must not
    /// unsubscribe symbols whose subscribe is still pending; cancel the future
    /// instead.
    pub async fn subscribe_symbols(&self, symbols: &[String]) -> Result<(), FinanceError> {
        self.subscribe_symbols_via(symbols, |unique| async move {
            PriceStream::subscribe(unique).await
        })
        .await
    }

    async fn subscribe_symbols_via<F, Fut>(
        &self,
        symbols: &[String],
        connect: F,
    ) -> Result<(), FinanceError>
    where
        F: FnOnce(Vec<String>) -> Fut,
        Fut: std::future::Future<Output = Result<PriceStream, FinanceError>>,
    {
        let unique: Vec<String> = symbols
            .iter()
            .filter_map(|s| stream_symbol(s))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        if unique.is_empty() || self.join_upstream(&unique).await {
            return Ok(());
        }

        let failures_seen = self.inner.lock().await.connect_failures;
        let _creating = self.connect_lock.lock().await;
        if self.join_upstream(&unique).await {
            return Ok(());
        }
        let carried: Vec<String> = {
            let inner = self.inner.lock().await;
            if inner.connect_failures != failures_seen
                && let Some((kind, context)) = inner.last_connect_error.clone()
            {
                return Err(FinanceError::stream(kind, context));
            }
            // Symbols still counted from an upstream that failed.
            inner
                .symbol_ref_counts
                .keys()
                .filter(|s| !unique.contains(s))
                .cloned()
                .collect()
        };

        // Counts change only at commit, so a failed or cancelled connect
        // leaves nothing to undo; dropping the stream stops its task.
        let connected = connect(unique.iter().cloned().chain(carried).collect()).await;

        let mut inner = self.inner.lock().await;
        let stream = match connected {
            Ok(stream) => stream,
            Err(e) => {
                inner.connect_failures += 1;
                if let FinanceError::Stream { kind, context, .. } = &e {
                    inner.last_connect_error = Some((*kind, context.clone()));
                }
                return Err(e);
            }
        };
        for symbol in &unique {
            *inner.symbol_ref_counts.entry(symbol.clone()).or_insert(0) += 1;
        }
        metrics::STREAM_SUBSCRIPTIONS_ACTIVE.set(inner.symbol_ref_counts.len() as f64);

        inner.start_pump(stream.resubscribe(), Arc::clone(&self.inner));
        inner.upstream = Some(spawn_forwarder(stream));
        Ok(())
    }

    /// Count `unique` against the live upstream and add the symbols it was not
    /// yet carrying. `false` when there is no upstream to join.
    async fn join_upstream(&self, unique: &[String]) -> bool {
        let mut inner = self.inner.lock().await;
        let Some(changes) = inner.upstream.as_ref() else {
            return false;
        };

        let newly_needed: Vec<String> = unique
            .iter()
            .filter(|symbol| !inner.symbol_ref_counts.contains_key(*symbol))
            .cloned()
            .collect();
        if !newly_needed.is_empty() {
            let _ = changes.send(UpstreamChange::Add(newly_needed));
        }

        for symbol in unique {
            *inner.symbol_ref_counts.entry(symbol.clone()).or_insert(0) += 1;
        }
        metrics::STREAM_SUBSCRIPTIONS_ACTIVE.set(inner.symbol_ref_counts.len() as f64);
        true
    }

    pub async fn unsubscribe_symbols(&self, symbols: &[String]) {
        let unique: HashSet<String> = symbols.iter().filter_map(|s| stream_symbol(s)).collect();

        if unique.is_empty() {
            return;
        }

        let mut inner = self.inner.lock().await;

        let mut newly_unneeded: Vec<String> = Vec::new();
        for symbol in &unique {
            if let Some(count) = inner.symbol_ref_counts.get_mut(symbol)
                && *count > 0
            {
                *count -= 1;
                if *count == 0 {
                    newly_unneeded.push(symbol.clone());
                }
            }
        }

        for symbol in &newly_unneeded {
            inner.symbol_ref_counts.remove(symbol);
        }
        metrics::STREAM_SUBSCRIPTIONS_ACTIVE.set(inner.symbol_ref_counts.len() as f64);

        if let Some(changes) = inner.upstream.as_ref()
            && !newly_unneeded.is_empty()
        {
            let _ = changes.send(UpstreamChange::Remove(newly_unneeded));
        }

        // If nothing is subscribed anywhere, close upstream to stop background tasks.
        // The fan-out stays so connected clients can subscribe again.
        if inner.symbol_ref_counts.is_empty() {
            if let Some(pump) = inner.pump.take() {
                pump.abort();
            }
            inner.upstream = None;
        }
    }
}

/// Process-wide hub that maintains a single upstream `NewsStream`, polling
/// RSS/Atom sources on an interval (RSS/Atom has no push transport of its
/// own: see `finance_query::streaming::NewsStream`).
///
/// Multiple downstream WebSocket/GraphQL clients can subscribe/unsubscribe to
/// sources. The fan-out carries an article once per source listing it, so each
/// client filters through [`SentLinks`]. Sources are ref-counted by URL (mirroring `StreamHub`'s symbol
/// ref-counting) so each source is only polled once upstream regardless of
/// how many clients want it.
#[derive(Clone, Default)]
pub struct FeedHub {
    inner: Arc<tokio::sync::Mutex<FeedHubInner>>,
}

#[derive(Default)]
struct FeedHubInner {
    /// Source changes queued for the live upstream.
    upstream: Option<mpsc::UnboundedSender<UpstreamChange<FeedSource>>>,
    /// Re-broadcast of `upstream`, outliving it while nothing is subscribed.
    fanout: Option<broadcast::Sender<HubEvent<FeedEntry>>>,
    pump: Option<tokio::task::JoinHandle<()>>,
    /// Source URL to the source and how many subscribers hold it.
    source_ref_counts: HashMap<String, (FeedSource, usize)>,
}

impl DropUpstream for FeedHubInner {
    fn drop_upstream(&mut self) {
        self.fanout = None;
        self.pump = None;
        self.upstream = None;
    }
}

impl FeedHubInner {
    /// Pump `upstream` into the fan-out clients already hold, or a new one.
    fn start_pump<S>(&mut self, upstream: S, hub: Arc<tokio::sync::Mutex<Self>>)
    where
        S: Stream<Item = Result<FeedEntry, FinanceError>> + Unpin + Send + 'static,
    {
        let fanout = self
            .fanout
            .get_or_insert_with(|| broadcast::channel(FANOUT_CAPACITY).0)
            .clone();
        self.pump = Some(tokio::spawn(pump_upstream(upstream, fanout, hub)));
    }
}

impl FeedHub {
    /// Create a new empty hub.
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn resubscribe(&self) -> Option<HubStream<FeedEntry>> {
        let inner = self.inner.lock().await;
        inner.fanout.as_ref().map(|fanout| HubStream {
            inner: BroadcastStream::new(fanout.subscribe()),
        })
    }

    pub async fn subscribe_sources(&self, sources: &[FeedSource]) -> Result<(), FinanceError> {
        self.subscribe_sources_via(sources, |wanted| async move {
            NewsStreamBuilder::new()
                .sources(wanted)
                .dedup_per_source()
                .build()
                .await
        })
        .await
    }

    async fn subscribe_sources_via<F, Fut>(
        &self,
        sources: &[FeedSource],
        connect: F,
    ) -> Result<(), FinanceError>
    where
        F: FnOnce(Vec<FeedSource>) -> Fut,
        Fut: std::future::Future<Output = Result<NewsStream, FinanceError>>,
    {
        if sources.is_empty() {
            return Ok(());
        }

        let mut inner = self.inner.lock().await;

        let creates_upstream = inner.upstream.is_none();
        if creates_upstream {
            // Sources still counted from an upstream that failed.
            let carried = inner
                .source_ref_counts
                .iter()
                .filter(|(url, _)| sources.iter().all(|s| s.url() != **url))
                .map(|(_, (source, _))| source.clone());
            let wanted = sources.iter().cloned().chain(carried).collect();
            let stream = connect(wanted).await?;
            inner.start_pump(stream.resubscribe(), Arc::clone(&self.inner));
            inner.upstream = Some(spawn_forwarder(stream));
        }

        let mut newly_needed: Vec<FeedSource> = Vec::new();
        for source in sources {
            let url = source.url();
            if !inner.source_ref_counts.contains_key(&url)
                && !newly_needed.iter().any(|s| s.url() == url)
            {
                newly_needed.push(source.clone());
            }
        }
        if !creates_upstream
            && !newly_needed.is_empty()
            && let Some(changes) = inner.upstream.as_ref()
        {
            let _ = changes.send(UpstreamChange::Add(newly_needed));
        }

        for source in sources {
            inner
                .source_ref_counts
                .entry(source.url())
                .or_insert_with(|| (source.clone(), 0))
                .1 += 1;
        }
        metrics::FEED_SUBSCRIPTIONS_ACTIVE.set(inner.source_ref_counts.len() as f64);
        Ok(())
    }

    pub async fn unsubscribe_sources(&self, sources: &[FeedSource]) {
        if sources.is_empty() {
            return;
        }

        let mut inner = self.inner.lock().await;

        let mut newly_unneeded: Vec<FeedSource> = Vec::new();
        for source in sources {
            let url = source.url();
            if let Some((_, count)) = inner.source_ref_counts.get_mut(&url)
                && *count > 0
            {
                *count -= 1;
                if *count == 0 {
                    newly_unneeded.push(source.clone());
                }
            }
        }

        for source in &newly_unneeded {
            inner.source_ref_counts.remove(&source.url());
        }
        metrics::FEED_SUBSCRIPTIONS_ACTIVE.set(inner.source_ref_counts.len() as f64);

        if let Some(changes) = inner.upstream.as_ref()
            && !newly_unneeded.is_empty()
        {
            let _ = changes.send(UpstreamChange::Remove(newly_unneeded));
        }

        // If nothing is subscribed anywhere, close upstream to stop the poll loop.
        // The fan-out stays so connected clients can subscribe again.
        if inner.source_ref_counts.is_empty() {
            if let Some(pump) = inner.pump.take() {
                pump.abort();
            }
            inner.upstream = None;
        }
    }
}

#[cfg(test)]
mod stream_hub_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn symbols(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    async fn hold_creation(hub: &StreamHub, release: Arc<tokio::sync::Notify>) {
        let hub = hub.clone();
        tokio::spawn(async move {
            let _ = hub
                .subscribe_symbols_via(&symbols(&["AAPL"]), |_| async move {
                    release.notified().await;
                    Err(FinanceError::stream(StreamErrorKind::Connect, "refused"))
                })
                .await;
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    #[test]
    fn stream_symbols_are_trimmed_and_uppercased() {
        assert_eq!(stream_symbol(" btc-usd ").as_deref(), Some("BTC-USD"));
        assert_eq!(stream_symbol("  "), None);
    }

    #[tokio::test]
    async fn lowercase_and_padded_symbols_connect_as_uppercase() {
        let hub = StreamHub::new();
        let connected = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&connected);

        let _ = hub
            .subscribe_symbols_via(&symbols(&["btc-usd", " BTC-USD "]), |unique| async move {
                *sink.lock().unwrap() = unique;
                Err(FinanceError::stream(StreamErrorKind::Connect, "refused"))
            })
            .await;

        assert_eq!(*connected.lock().unwrap(), ["BTC-USD"]);
    }

    #[tokio::test]
    async fn failed_upstream_connect_counts_nothing() {
        let hub = StreamHub::new();

        let result = hub
            .subscribe_symbols_via(&symbols(&["AAPL", "NVDA"]), |_| async {
                Err(FinanceError::stream(StreamErrorKind::Connect, "refused"))
            })
            .await;

        assert!(result.is_err());
        assert!(hub.inner.lock().await.symbol_ref_counts.is_empty());
    }

    #[tokio::test]
    async fn pending_creation_does_not_block_unsubscribe_or_resubscribe() {
        let hub = StreamHub::new();
        let release = Arc::new(tokio::sync::Notify::new());
        hold_creation(&hub, Arc::clone(&release)).await;

        let timeout = Duration::from_secs(1);
        assert!(
            tokio::time::timeout(timeout, hub.unsubscribe_symbols(&symbols(&["AAPL"])))
                .await
                .is_ok()
        );
        assert!(
            tokio::time::timeout(timeout, hub.resubscribe())
                .await
                .is_ok()
        );
        release.notify_one();
    }

    pub(super) struct StuckUpstream;

    impl<T: Send + 'static> UpstreamControl<T> for StuckUpstream {
        async fn add(&self, _items: Vec<T>) {
            std::future::pending().await
        }

        async fn remove(&self, _items: Vec<T>) {
            std::future::pending().await
        }

        async fn close(&self) {
            std::future::pending().await
        }
    }

    #[tokio::test]
    async fn a_stuck_upstream_blocks_no_other_subscribe_or_unsubscribe() {
        let hub = StreamHub::new();
        {
            let mut inner = hub.inner.lock().await;
            inner.upstream = Some(spawn_forwarder(StuckUpstream));
            inner.symbol_ref_counts.insert("AAPL".into(), 1);
        }

        let timeout = Duration::from_secs(1);
        for symbol in ["NVDA", "TSLA", "MSFT"] {
            let subscribed = tokio::time::timeout(
                timeout,
                hub.subscribe_symbols_via(&symbols(&[symbol]), |_| async {
                    std::future::pending().await
                }),
            )
            .await;
            assert!(matches!(subscribed, Ok(Ok(()))), "{symbol}");
        }
        assert!(
            tokio::time::timeout(timeout, hub.unsubscribe_symbols(&symbols(&["NVDA"])))
                .await
                .is_ok()
        );
        assert_eq!(hub.inner.lock().await.symbol_ref_counts.len(), 3);
    }

    #[tokio::test]
    async fn cancelled_creator_leaves_counts_at_zero() {
        let hub = StreamHub::new();
        let wanted = symbols(&["AAPL"]);
        let pending =
            hub.subscribe_symbols_via(&wanted, |_| async { std::future::pending().await });
        assert!(
            tokio::time::timeout(Duration::from_millis(50), pending)
                .await
                .is_err()
        );

        assert!(hub.inner.lock().await.symbol_ref_counts.is_empty());
        let next = hub
            .subscribe_symbols_via(&symbols(&["AAPL"]), |_| async {
                Err(FinanceError::stream(StreamErrorKind::Connect, "refused"))
            })
            .await;
        assert!(next.is_err());
    }

    #[tokio::test]
    async fn queued_first_subscribers_share_a_failed_connect() {
        let hub = StreamHub::new();
        let connects = Arc::new(AtomicUsize::new(0));
        let subscribe = |symbol: &'static str| {
            let hub = hub.clone();
            let connects = Arc::clone(&connects);
            async move {
                hub.subscribe_symbols_via(&symbols(&[symbol]), |_| async move {
                    connects.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    Err(FinanceError::stream(StreamErrorKind::Connect, "refused"))
                })
                .await
            }
        };

        let results =
            futures_util::future::join_all(["AAPL", "NVDA", "TSLA", "MSFT"].map(subscribe)).await;

        assert!(results.iter().all(Result::is_err));
        assert_eq!(connects.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn concurrent_first_subscribers_share_one_upstream() {
        let hub = StreamHub::new();
        let connects = Arc::new(AtomicUsize::new(0));
        let subscribe = |symbol: &'static str| {
            let hub = hub.clone();
            let connects = Arc::clone(&connects);
            async move {
                hub.subscribe_symbols_via(&symbols(&[symbol]), |unique| async move {
                    connects.fetch_add(1, Ordering::SeqCst);
                    PriceStream::subscribe(unique).await
                })
                .await
            }
        };

        let (a, b) = tokio::join!(subscribe("BTC-USD"), subscribe("ETH-USD"));

        assert!(a.is_ok() && b.is_ok());
        assert_eq!(connects.load(Ordering::SeqCst), 1);
        let inner = hub.inner.lock().await;
        assert!(inner.upstream.is_some());
        assert_eq!(inner.symbol_ref_counts.len(), 2);
    }

    #[tokio::test]
    async fn an_upstream_lag_is_skipped_and_the_hub_keeps_its_upstream() {
        let hub = StreamHub::new();
        let (fanout, _) = broadcast::channel(16);
        hub.inner.lock().await.fanout = Some(fanout.clone());
        let mut client = hub.resubscribe().await.unwrap();
        let upstream = futures_util::stream::iter(vec![
            Ok(PriceUpdate::default()),
            Err(FinanceError::stream(
                StreamErrorKind::Lagged,
                "skipped 3 updates",
            )),
            Ok(PriceUpdate::default()),
        ]);
        let ticks = upstream.map(|u| u.map(|u| Arc::new(SharedTick::new(u))));

        pump_upstream(ticks, fanout, Arc::clone(&hub.inner)).await;

        assert!(matches!(client.next().await, Some(Ok(_))));
        assert!(matches!(client.next().await, Some(Ok(_))));
        assert!(hub.inner.lock().await.fanout.is_some());
    }

    #[tokio::test]
    async fn a_failed_upstream_reaches_every_client_and_is_replaced() {
        let hub = StreamHub::new();
        let (fanout, _) = broadcast::channel(16);
        {
            let mut inner = hub.inner.lock().await;
            inner.fanout = Some(fanout.clone());
            inner.symbol_ref_counts.insert("AAPL".into(), 1);
        }
        let mut client = hub.resubscribe().await.unwrap();
        let upstream = futures_util::stream::iter(vec![
            Ok(PriceUpdate::default()),
            Err(FinanceError::stream(StreamErrorKind::Connect, "gave up")),
        ]);
        let ticks = upstream.map(|u| u.map(|u| Arc::new(SharedTick::new(u))));

        pump_upstream(ticks, fanout, Arc::clone(&hub.inner)).await;

        assert!(matches!(client.next().await, Some(Ok(_))));
        assert!(matches!(
            client.next().await,
            Some(Err(e)) if matches!(e.as_ref(), FinanceError::Stream { kind: StreamErrorKind::Connect, .. })
        ));
        assert!(client.next().await.is_none());
        assert!(hub.resubscribe().await.is_none());

        let requested = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&requested);
        let _ = hub
            .subscribe_symbols_via(&symbols(&["NVDA"]), |wanted| async move {
                *seen.lock().unwrap() = wanted;
                Err(FinanceError::stream(StreamErrorKind::Connect, "refused"))
            })
            .await;
        let mut requested = requested.lock().unwrap().clone();
        requested.sort();
        assert_eq!(requested, ["AAPL", "NVDA"]);
    }

    #[tokio::test]
    async fn emptying_the_hub_keeps_client_streams_open() {
        let hub = StreamHub::new();
        let (fanout, _) = broadcast::channel(16);
        {
            let mut inner = hub.inner.lock().await;
            inner.fanout = Some(fanout);
            inner.symbol_ref_counts.insert("AAPL".into(), 1);
        }
        let mut client = hub.resubscribe().await.unwrap();
        metrics::STREAM_SUBSCRIPTIONS_ACTIVE.set(1.0);
        hub.unsubscribe_symbols(&symbols(&["AAPL"])).await;

        assert_eq!(metrics::STREAM_SUBSCRIPTIONS_ACTIVE.get(), 0.0);
        assert!(hub.inner.lock().await.symbol_ref_counts.is_empty());
        assert!(
            tokio::time::timeout(Duration::from_millis(50), client.next())
                .await
                .is_err(),
            "client stream ended when the hub emptied"
        );
        assert!(
            hub.resubscribe().await.is_some(),
            "no stream for a client joining an empty hub"
        );
    }

    #[tokio::test]
    async fn clients_receive_ticks_after_the_hub_is_emptied_and_refilled() {
        let hub = StreamHub::new();
        {
            let mut inner = hub.inner.lock().await;
            inner.start_pump(futures_util::stream::pending(), Arc::clone(&hub.inner));
            inner.symbol_ref_counts.insert("AAPL".into(), 1);
        }
        let mut before = hub.resubscribe().await.unwrap();
        hub.unsubscribe_symbols(&symbols(&["AAPL"])).await;
        let mut during = hub.resubscribe().await.unwrap();

        hub.inner.lock().await.start_pump(
            futures_util::stream::iter([Ok(PriceUpdate::default())]),
            Arc::clone(&hub.inner),
        );

        for client in [&mut before, &mut during] {
            let tick = tokio::time::timeout(Duration::from_secs(1), client.next()).await;
            assert!(matches!(tick, Ok(Some(Ok(_)))));
        }
    }
}

#[cfg(test)]
mod feed_hub_tests {
    use super::*;

    #[tokio::test]
    async fn emptying_the_hub_keeps_client_streams_open() {
        let hub = FeedHub::new();
        {
            let mut inner = hub.inner.lock().await;
            inner.upstream = Some(spawn_forwarder(NewsStream::subscribe([]).await.unwrap()));
            inner.start_pump(futures_util::stream::pending(), Arc::clone(&hub.inner));
            inner
                .source_ref_counts
                .insert(FeedSource::Bloomberg.url(), (FeedSource::Bloomberg, 1));
        }
        let mut client = hub.resubscribe().await.unwrap();
        hub.unsubscribe_sources(&[FeedSource::Bloomberg]).await;

        {
            let inner = hub.inner.lock().await;
            assert!(inner.source_ref_counts.is_empty());
            assert!(inner.upstream.is_none() && inner.pump.is_none());
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(50), client.next())
                .await
                .is_err(),
            "client stream ended when the hub emptied"
        );
    }

    fn entry() -> FeedEntry {
        serde_json::from_value(serde_json::json!({
            "title": "headline",
            "link": "https://example.com/1",
            "source": FeedSource::Bloomberg.name(),
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn clients_receive_entries_after_the_hub_is_emptied_and_refilled() {
        let hub = FeedHub::new();
        {
            let mut inner = hub.inner.lock().await;
            inner.start_pump(futures_util::stream::pending(), Arc::clone(&hub.inner));
            inner
                .source_ref_counts
                .insert(FeedSource::Bloomberg.url(), (FeedSource::Bloomberg, 1));
        }
        let mut before = hub.resubscribe().await.unwrap();
        hub.unsubscribe_sources(&[FeedSource::Bloomberg]).await;
        let mut during = hub.resubscribe().await.unwrap();

        hub.inner.lock().await.start_pump(
            futures_util::stream::iter([Ok(entry())]),
            Arc::clone(&hub.inner),
        );

        for client in [&mut before, &mut during] {
            let received = tokio::time::timeout(Duration::from_secs(1), client.next()).await;
            assert!(matches!(received, Ok(Some(Ok(_)))));
        }
    }

    #[tokio::test]
    async fn a_new_upstream_carries_sources_still_counted() {
        let hub = FeedHub::new();
        let offline = |_| async { NewsStream::subscribe([]).await };
        hub.subscribe_sources_via(&[FeedSource::Bloomberg], offline)
            .await
            .unwrap();
        hub.inner.lock().await.drop_upstream();

        let connected = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&connected);
        hub.subscribe_sources_via(&[FeedSource::MarketWatch], |wanted| async move {
            sink.lock()
                .unwrap()
                .extend(wanted.iter().map(FeedSource::url));
            NewsStream::subscribe([]).await
        })
        .await
        .unwrap();
        hub.subscribe_sources_via(&[FeedSource::Bloomberg], offline)
            .await
            .unwrap();

        let mut connected = connected.lock().unwrap().clone();
        connected.sort();
        let mut expected = [FeedSource::Bloomberg.url(), FeedSource::MarketWatch.url()];
        expected.sort();
        assert_eq!(connected, expected);

        hub.unsubscribe_sources(&[FeedSource::Bloomberg, FeedSource::MarketWatch])
            .await;
        hub.unsubscribe_sources(&[FeedSource::Bloomberg]).await;
        assert!(hub.inner.lock().await.source_ref_counts.is_empty());
        assert_eq!(metrics::FEED_SUBSCRIPTIONS_ACTIVE.get(), 0.0);
    }

    #[tokio::test]
    async fn clients_with_overlapping_sources_each_get_a_shared_entry() {
        let mut server = mockito::Server::new_async().await;
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>t</title>
            <item><title>shared</title><link>https://example.com/shared</link></item>
            </channel></rss>"#;
        for path in ["/a", "/b"] {
            server.mock("GET", path).with_body(rss).create_async().await;
        }
        let sources =
            ["/a", "/b"].map(|path| FeedSource::Custom(format!("{}{path}", server.url())));
        let hub = FeedHub::new();
        hub.subscribe_sources(&sources).await.unwrap();
        let mut client = hub.resubscribe().await.unwrap();

        let mut received = Vec::new();
        while let Ok(Some(entry)) =
            tokio::time::timeout(Duration::from_secs(2), client.next()).await
        {
            received.push(entry.unwrap().source.clone());
        }
        received.sort();

        let mut expected = sources.each_ref().map(FeedSource::name);
        expected.sort();
        assert_eq!(received, expected);
        hub.unsubscribe_sources(&sources).await;
    }

    #[tokio::test]
    async fn a_stuck_upstream_blocks_no_other_subscribe_or_unsubscribe() {
        let hub = FeedHub::new();
        {
            let mut inner = hub.inner.lock().await;
            inner.upstream = Some(spawn_forwarder(super::stream_hub_tests::StuckUpstream));
            inner
                .source_ref_counts
                .insert(FeedSource::Bloomberg.url(), (FeedSource::Bloomberg, 1));
        }

        let timeout = Duration::from_secs(1);
        for source in [
            FeedSource::MarketWatch,
            FeedSource::Cnbc,
            FeedSource::FinancialTimes,
        ] {
            let subscribed = tokio::time::timeout(
                timeout,
                hub.subscribe_sources_via(std::slice::from_ref(&source), |_| async {
                    std::future::pending().await
                }),
            )
            .await;
            assert!(matches!(subscribed, Ok(Ok(()))), "{}", source.url());
        }
        assert!(
            tokio::time::timeout(timeout, hub.unsubscribe_sources(&[FeedSource::MarketWatch]))
                .await
                .is_ok()
        );
        assert_eq!(hub.inner.lock().await.source_ref_counts.len(), 3);
    }

    #[tokio::test]
    async fn a_failed_upstream_ends_client_streams() {
        let hub = FeedHub::new();
        hub.inner.lock().await.start_pump(
            futures_util::stream::iter([Err(FinanceError::stream(
                StreamErrorKind::Connect,
                "gave up",
            ))]),
            Arc::clone(&hub.inner),
        );
        let mut client = hub.resubscribe().await.unwrap();

        assert!(matches!(client.next().await, Some(Err(_))));
        assert!(client.next().await.is_none());
        assert!(hub.resubscribe().await.is_none());
    }
}
