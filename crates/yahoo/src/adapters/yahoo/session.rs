//! Process-wide, runtime-keyed Yahoo session cache.
//!
//! `reqwest::Client` spawns its connection-pool tasks on whichever tokio
//! runtime first drives it; if that runtime is dropped, later use from another
//! runtime fails with `DispatchGone`. Keying on the runtime id means a session
//! is only ever handed back to the runtime that created it.

use super::client::YahooClient;
use finance_query_base::config::ClientConfig;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::{Capability, Provider, ProviderSet};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Maximum cached sessions before the map is cleared wholesale.
const SESSION_CAP: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SessionKey {
    runtime: tokio::runtime::Id,
    timeout: Duration,
    proxy: Option<String>,
    lang: String,
    region: String,
    origin: Option<Arc<str>>,
}

pub(crate) fn key_for(config: &ClientConfig) -> SessionKey {
    SessionKey {
        runtime: tokio::runtime::Handle::current().id(),
        timeout: config.timeout,
        proxy: config.proxy.clone(),
        lang: config.lang.clone(),
        region: config.region.clone(),
        origin: config.origin.clone(),
    }
}

fn sessions() -> &'static Mutex<HashMap<SessionKey, Arc<YahooClient>>> {
    static SESSIONS: OnceLock<Mutex<HashMap<SessionKey, Arc<YahooClient>>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cached(key: &SessionKey) -> Option<Arc<YahooClient>> {
    sessions().lock().unwrap().get(key).map(Arc::clone)
}

/// Return the cached session for this runtime and config, authenticating once
/// if there isn't one yet.
pub async fn get_or_auth(config: &ClientConfig) -> Result<Arc<YahooClient>> {
    let key = key_for(config);

    if let Some(client) = cached(&key) {
        return Ok(client);
    }

    let client = Arc::new(
        YahooClient::new(config.clone())
            .await?
            .with_session_key(key.clone()),
    );

    let mut map = sessions().lock().unwrap();
    if map.len() >= SESSION_CAP {
        // Drop only sessions nobody else holds: clearing the whole map would
        // force every live runtime to redo the cookie + crumb handshake, which
        // is the cost this cache exists to avoid.
        map.retain(|_, c| Arc::strong_count(c) > 1);
        if map.len() >= SESSION_CAP {
            map.clear();
        }
    }
    // A concurrent caller may have inserted while we authenticated; prefer
    // theirs so every caller on this runtime shares one session.
    Ok(Arc::clone(
        map.entry(key).or_insert_with(|| Arc::clone(&client)),
    ))
}

/// A Yahoo session that authenticates on first use rather than at construction.
///
/// Every call resolves the client through the runtime-keyed cache, so a handle
/// used from a new runtime gets a client that runtime owns, and a session
/// dropped by [`invalidate_key`] is replaced instead of reused. Holding one
/// client for the handle's whole life failed every request once its runtime
/// was gone. Concurrent first calls on a handle share one handshake.
pub struct LazySession {
    config: ClientConfig,
    handshake: tokio::sync::Mutex<()>,
}

impl LazySession {
    pub fn new(config: ClientConfig) -> Self {
        Self {
            config,
            handshake: tokio::sync::Mutex::new(()),
        }
    }

    pub(crate) fn config(&self) -> &ClientConfig {
        &self.config
    }

    pub(crate) async fn client(&self) -> Result<Arc<YahooClient>> {
        if let Some(client) = cached(&key_for(&self.config)) {
            return Ok(client);
        }
        // Callers that miss together wait here, then find the first one's
        // session in the cache instead of each authenticating.
        let _handshake = self.handshake.lock().await;
        get_or_auth(&self.config).await
    }
}

pub fn session_of(providers: &ProviderSet) -> Result<Arc<LazySession>> {
    providers.extension::<LazySession>().ok_or_else(|| {
        FinanceError::no_provider_available(Capability::QUOTE, vec![Provider::Yahoo])
    })
}

pub async fn client_of(providers: &ProviderSet) -> Result<Arc<YahooClient>> {
    session_of(providers)?.client().await
}

/// Drop the cached session for this runtime and config.
#[cfg(test)]
pub(crate) fn invalidate(config: &ClientConfig) {
    invalidate_key(&key_for(config));
}

/// Drop the session cached under `key`.
///
/// Callers pass the key the client was stored under rather than recomputing it:
/// [`key_for`] reads `Handle::current()`, so a client driven from a second
/// runtime would otherwise evict a different entry (or none) and leave the
/// broken session cached for its own runtime.
pub(crate) fn invalidate_key(key: &SessionKey) {
    sessions().lock().unwrap().remove(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn key_includes_runtime_and_config() {
        let a = ClientConfig::default();
        let b = ClientConfig {
            lang: "ja-JP".to_string(),
            ..ClientConfig::default()
        };

        assert_eq!(key_for(&a), key_for(&a));
        assert_ne!(key_for(&a), key_for(&b));
    }

    #[tokio::test]
    async fn key_includes_origin() {
        let live = ClientConfig::default();
        let mock = ClientConfig {
            origin: Some(Arc::from("http://127.0.0.1:9")),
            ..ClientConfig::default()
        };
        assert_ne!(key_for(&live), key_for(&mock));
    }

    #[test]
    fn keys_differ_across_runtimes() {
        let config = ClientConfig::default();
        let rt1 = tokio::runtime::Runtime::new().unwrap();
        let rt2 = tokio::runtime::Runtime::new().unwrap();
        let k1 = rt1.block_on(async { key_for(&config) });
        let k2 = rt2.block_on(async { key_for(&config) });
        assert_ne!(k1, k2);
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn same_runtime_reuses_one_client() {
        let config = ClientConfig::default();
        let a = get_or_auth(&config).await.unwrap();
        let b = get_or_auth(&config).await.unwrap();
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn invalidate_forces_a_new_client() {
        let config = ClientConfig::default();
        let a = get_or_auth(&config).await.unwrap();
        invalidate(&config);
        let b = get_or_auth(&config).await.unwrap();
        assert!(!Arc::ptr_eq(&a, &b));
    }

    fn mock_yahoo() -> (mockito::ServerGuard, ClientConfig) {
        let mut server = mockito::Server::new();
        server
            .mock("GET", mockito::Matcher::Any)
            .with_body("crumb")
            .expect_at_least(1)
            .create();
        let config = ClientConfig {
            origin: Some(Arc::from(server.url())),
            ..ClientConfig::default()
        };
        (server, config)
    }

    #[test]
    fn a_session_used_from_a_new_runtime_gets_that_runtimes_client() {
        let (_server, config) = mock_yahoo();
        let session = LazySession::new(config);
        let first = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(session.client())
            .unwrap();
        let second = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(session.client())
            .unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_invalidated_session_is_replaced() {
        let (_server, config) = tokio::task::spawn_blocking(mock_yahoo).await.unwrap();
        let session = LazySession::new(config.clone());
        let first = session.client().await.unwrap();
        assert!(Arc::ptr_eq(&first, &session.client().await.unwrap()));
        invalidate(&config);
        let second = session.client().await.unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
    }
}
