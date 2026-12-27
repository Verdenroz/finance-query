//! One shared download of DefiLlama's lite protocol list.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use finance_query_base::error::{ErrorCategory, FinanceError, Result};
use finance_query_types::Provider;
use futures::FutureExt;
use futures::future::{BoxFuture, WeakShared};

use super::super::DEFAULT_TIMEOUT;
use super::super::models::LiteResponse;

/// How long one download serves every protocol lookup.
const LITE_TTL: Duration = Duration::from_secs(60);

type Outcome = std::result::Result<Arc<LiteResponse>, Arc<FinanceError>>;
type Download = BoxFuture<'static, Outcome>;

struct Entry {
    base_url: String,
    fetched: Instant,
    list: Arc<LiteResponse>,
}

struct InFlight {
    id: u64,
    base_url: String,
    download: WeakShared<Download>,
}

struct State {
    entry: Option<Entry>,
    in_flight: Option<InFlight>,
    next_id: u64,
}

/// The newest lite list, keyed by the API origin it came from. Lookups that
/// arrive while a download runs share its result, failure included; a download
/// every lookup abandoned is dropped with the last of them.
pub(super) struct LiteCache(Mutex<State>);

impl LiteCache {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(State {
            entry: None,
            in_flight: None,
            next_id: 0,
        }))
    }

    /// The cached list for `base_url`, or the result of the download in flight
    /// for it, or a fresh download from `fetch`.
    pub(super) async fn get_or_fetch<F, Fut>(
        &self,
        base_url: &str,
        fetch: F,
    ) -> Result<Arc<LiteResponse>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<LiteResponse>> + Send + 'static,
    {
        let (id, download) = {
            let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(cached) = state
                .entry
                .as_ref()
                .filter(|e| e.base_url == base_url && e.fetched.elapsed() < LITE_TTL)
            {
                return Ok(Arc::clone(&cached.list));
            }
            let running = state
                .in_flight
                .as_ref()
                .filter(|f| f.base_url == base_url)
                .and_then(|f| Some((f.id, f.download.upgrade()?)))
                .filter(|(_, download)| !matches!(download.peek(), Some(Err(_))));
            match running {
                Some(running) => running,
                None => {
                    let id = state.next_id;
                    state.next_id += 1;
                    let download = fetch()
                        .map(|r| r.map(Arc::new).map_err(Arc::new))
                        .boxed()
                        .shared();
                    state.in_flight = download.downgrade().map(|weak| InFlight {
                        id,
                        base_url: base_url.to_string(),
                        download: weak,
                    });
                    (id, download)
                }
            }
        };

        let result = download.await;
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.in_flight.as_ref().is_some_and(|f| f.id == id) {
            state.in_flight = None;
            if let Ok(list) = &result {
                state.entry = Some(Entry {
                    base_url: base_url.to_string(),
                    fetched: Instant::now(),
                    list: Arc::clone(list),
                });
            }
        }
        result.map_err(|err| Arc::try_unwrap(err).unwrap_or_else(|shared| replay(&shared)))
    }
}

/// A copy of a shared download failure for each lookup that waited on it,
/// with the same category and retriability.
fn replay(err: &FinanceError) -> FinanceError {
    let copy = match err {
        FinanceError::Timeout { timeout, .. } => FinanceError::timeout(*timeout),
        FinanceError::Server {
            status, context, ..
        } => FinanceError::server(*status, context.clone()),
        FinanceError::ExternalApi { status, .. } => FinanceError::external_api(*status),
        _ => match err.category() {
            ErrorCategory::Timeout => FinanceError::timeout(DEFAULT_TIMEOUT),
            ErrorCategory::RateLimit => FinanceError::rate_limited(err.retry_after()),
            ErrorCategory::Network => FinanceError::network(Provider::DefiLlama),
            ErrorCategory::Parsing => FinanceError::response_structure("lite", err.to_string()),
            ErrorCategory::NotFound => FinanceError::not_found(err.to_string()),
            _ => FinanceError::provider_error(Provider::DefiLlama, err.to_string()),
        },
    };
    copy.with_provider(err.provider().unwrap_or(Provider::DefiLlama))
}

pub(super) static LITE: LiteCache = LiteCache::new();

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn counting(
        downloads: &Arc<AtomicUsize>,
        outcome: fn() -> Result<LiteResponse>,
    ) -> impl FnOnce() -> BoxFuture<'static, Result<LiteResponse>> {
        let downloads = Arc::clone(downloads);
        move || {
            async move {
                downloads.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(20)).await;
                outcome()
            }
            .boxed()
        }
    }

    fn listed() -> Result<LiteResponse> {
        Ok(serde_json::from_str(r#"{"protocols":[],"parentProtocols":[]}"#).unwrap())
    }

    fn timed_out() -> Result<LiteResponse> {
        Err(FinanceError::timeout(Duration::from_secs(45)))
    }

    #[tokio::test]
    async fn sequential_lookups_share_one_download() {
        let cache = LiteCache::new();
        let downloads = Arc::new(AtomicUsize::new(0));

        for _ in 0..2 {
            cache
                .get_or_fetch("https://a", counting(&downloads, listed))
                .await
                .unwrap();
        }

        assert_eq!(downloads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn concurrent_lookups_share_one_download() {
        let cache = LiteCache::new();
        let downloads = Arc::new(AtomicUsize::new(0));

        let results = futures::future::join_all(
            (0..8).map(|_| cache.get_or_fetch("https://a", counting(&downloads, listed))),
        )
        .await;

        assert!(results.iter().all(Result::is_ok));
        assert_eq!(downloads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn concurrent_lookups_share_one_failure_and_the_next_retries() {
        let cache = LiteCache::new();
        let downloads = Arc::new(AtomicUsize::new(0));

        let results = futures::future::join_all(
            (0..8).map(|_| cache.get_or_fetch("https://a", counting(&downloads, timed_out))),
        )
        .await;

        assert_eq!(downloads.load(Ordering::SeqCst), 1);
        for result in results {
            let err = result.unwrap_err();
            assert_eq!(err.category(), ErrorCategory::Timeout);
            assert!(err.is_retriable());
        }

        cache
            .get_or_fetch("https://a", counting(&downloads, listed))
            .await
            .unwrap();
        assert_eq!(downloads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn an_abandoned_download_is_not_joined() {
        let cache = LiteCache::new();
        let downloads = Arc::new(AtomicUsize::new(0));
        let stalled = Arc::clone(&downloads);

        let abandoned = cache.get_or_fetch("https://a", move || {
            async move {
                stalled.fetch_add(1, Ordering::SeqCst);
                futures::future::pending::<Result<LiteResponse>>().await
            }
            .boxed()
        });
        assert!(abandoned.now_or_never().is_none());

        cache
            .get_or_fetch("https://a", counting(&downloads, listed))
            .await
            .unwrap();
        assert_eq!(downloads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn another_origin_downloads_its_own_list() {
        let cache = LiteCache::new();
        let downloads = Arc::new(AtomicUsize::new(0));

        for origin in ["https://a", "https://b"] {
            cache
                .get_or_fetch(origin, counting(&downloads, listed))
                .await
                .unwrap();
        }

        assert_eq!(downloads.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_replayed_failure_keeps_its_kind() {
        let cases = [
            FinanceError::timeout(Duration::from_secs(45)),
            FinanceError::server(503, "down"),
            FinanceError::rate_limited(Some(Duration::from_secs(5))),
            FinanceError::external_api(502),
            FinanceError::network(Provider::DefiLlama),
        ];
        for original in cases {
            let copy = replay(&original);
            assert_eq!(copy.category(), original.category(), "{original}");
            assert_eq!(copy.is_retriable(), original.is_retriable(), "{original}");
            assert_eq!(copy.retry_after(), original.retry_after(), "{original}");
            assert_eq!(copy.provider(), Some(Provider::DefiLlama), "{original}");
        }
    }
}
