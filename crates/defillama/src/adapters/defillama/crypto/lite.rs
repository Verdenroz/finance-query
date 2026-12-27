//! One shared download of DefiLlama's lite protocol list.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use finance_query_base::error::Result;
use tokio::sync::Mutex;

use super::super::models::LiteResponse;

/// How long one download serves every protocol lookup.
const LITE_TTL: Duration = Duration::from_secs(60);

struct Entry {
    base_url: String,
    fetched: Instant,
    list: Arc<LiteResponse>,
}

/// The newest lite list, keyed by the API origin it came from.
pub(super) struct LiteCache(Mutex<Option<Entry>>);

impl LiteCache {
    pub(super) const fn new() -> Self {
        Self(Mutex::const_new(None))
    }

    /// The cached list for `base_url`, or a fresh one from `fetch`. Holding the
    /// lock across the fetch makes concurrent lookups share one download.
    pub(super) async fn get_or_fetch<F, Fut>(
        &self,
        base_url: &str,
        fetch: F,
    ) -> Result<Arc<LiteResponse>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<LiteResponse>>,
    {
        let mut entry = self.0.lock().await;
        if let Some(cached) = entry
            .as_ref()
            .filter(|e| e.base_url == base_url && e.fetched.elapsed() < LITE_TTL)
        {
            return Ok(Arc::clone(&cached.list));
        }
        let list = Arc::new(fetch().await?);
        *entry = Some(Entry {
            base_url: base_url.to_string(),
            fetched: Instant::now(),
            list: Arc::clone(&list),
        });
        Ok(list)
    }
}

pub(super) static LITE: LiteCache = LiteCache::new();

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn empty_list() -> LiteResponse {
        serde_json::from_str(r#"{"protocols":[],"parentProtocols":[]}"#).unwrap()
    }

    #[tokio::test]
    async fn lookups_share_one_download() {
        let cache = LiteCache::new();
        let downloads = AtomicUsize::new(0);
        let fetch = || async {
            downloads.fetch_add(1, Ordering::SeqCst);
            Ok(empty_list())
        };

        cache.get_or_fetch("https://a", fetch).await.unwrap();
        cache.get_or_fetch("https://a", fetch).await.unwrap();

        assert_eq!(downloads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn another_origin_downloads_its_own_list() {
        let cache = LiteCache::new();
        let downloads = AtomicUsize::new(0);
        let fetch = || async {
            downloads.fetch_add(1, Ordering::SeqCst);
            Ok(empty_list())
        };

        cache.get_or_fetch("https://a", fetch).await.unwrap();
        cache.get_or_fetch("https://b", fetch).await.unwrap();

        assert_eq!(downloads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_failed_download_is_not_cached() {
        let cache = LiteCache::new();
        let failed = cache
            .get_or_fetch("https://a", || async {
                Err(finance_query_base::error::FinanceError::server(502, "down"))
            })
            .await;

        assert!(failed.is_err());
        assert!(
            cache
                .get_or_fetch("https://a", || async { Ok(empty_list()) })
                .await
                .is_ok()
        );
    }
}
