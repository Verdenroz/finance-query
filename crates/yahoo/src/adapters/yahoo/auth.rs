use crate::adapters::yahoo::client::YahooClient;
use crate::adapters::yahoo::endpoints::{api, base, resolve};
use finance_query_base::config::ClientConfig;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::check_status;
use reqwest::Proxy;
use std::borrow::Cow;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tracing::{debug, info, warn};

// ============================================================================
// Authentication Constants
// ============================================================================

/// User agent to use for requests (Chrome on Windows)
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// Timeout for authentication requests
const AUTH_TIMEOUT: Duration = Duration::from_secs(15);

/// Yahoo Finance authentication data
pub struct YahooAuth {
    /// CSRF crumb token. Swappable so a long-lived session can re-auth in
    /// place when Yahoo expires the crumb.
    crumb: RwLock<Arc<str>>,
    refresh_guard: tokio::sync::Mutex<()>,
    /// HTTP client with cookies
    pub(crate) http_client: reqwest::Client,
    origin: Option<Arc<str>>,
    /// The request timeout `http_client` was built with.
    timeout: Duration,
}

impl std::fmt::Debug for YahooAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YahooAuth")
            .field("crumb", &"<redacted>")
            .finish()
    }
}

fn urls(origin: Option<&str>) -> Result<(Cow<'static, str>, Cow<'static, str>)> {
    Ok((
        resolve(origin, base::YAHOO_FC)?,
        resolve(origin, api::CRUMB_QUERY1)?,
    ))
}

/// `builder` routed through the configured proxy, if any.
pub(crate) fn with_proxy(
    builder: reqwest::ClientBuilder,
    config: &ClientConfig,
) -> Result<reqwest::ClientBuilder> {
    let Some(proxy_url) = &config.proxy else {
        return Ok(builder);
    };
    debug!(target: log_target!(), "Configuring proxy");
    let proxy = Proxy::all(proxy_url).map_err(|e| {
        FinanceError::invalid_parameter("proxy", format!("Invalid proxy URL: {}", e))
    })?;
    Ok(builder.proxy(proxy))
}

impl YahooAuth {
    /// The current CSRF crumb token.
    pub(crate) fn crumb(&self) -> Arc<str> {
        Arc::clone(&self.crumb.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// Re-run the handshake on the existing HTTP client, swapping in a new
    /// crumb. Concurrent callers collapse to one refresh.
    pub(crate) async fn refresh(&self) -> Result<()> {
        let before = self.crumb();
        let _g = self.refresh_guard.lock().await;
        if !Arc::ptr_eq(&before, &self.crumb()) {
            return Ok(());
        }

        let (fc, crumb_url) = urls(self.origin.as_deref())?;
        self.http_client
            .get(fc.as_ref())
            .send()
            .await
            .map_err(|e| YahooClient::map_request_error(self.timeout, e))?;
        let crumb = get_crumb(&self.http_client, &crumb_url, self.timeout)
            .await
            .map_err(|e| crumb_failure("Failed to refresh crumb", e))?;

        *self.crumb.write().unwrap_or_else(|e| e.into_inner()) = crumb.into();
        Ok(())
    }
}

impl YahooAuth {
    /// Authenticate with Yahoo Finance using custom configuration
    ///
    /// Allows specifying timeout and proxy settings for the HTTP client.
    pub async fn authenticate_with_config(config: &ClientConfig) -> Result<Self> {
        info!(target: log_target!(), "Starting Yahoo Finance authentication");

        // Create HTTP client with configuration
        let mut builder = reqwest::Client::builder()
            .cookie_store(true)
            .timeout(config.timeout)
            .connect_timeout(AUTH_TIMEOUT)
            .user_agent(USER_AGENT);
        if config.origin.is_some() {
            builder = builder.redirect(reqwest::redirect::Policy::none());
        }

        let client = with_proxy(builder, config)?
            .build()
            .map_err(|e| FinanceError::Internal(format!("Failed to create HTTP client: {}", e)))?;

        // Visit fc.yahoo.com to establish session
        let (fc, crumb_url) = urls(config.origin.as_deref())?;
        debug!(target: log_target!(), "Visiting {} to establish session", fc);
        client
            .get(fc.as_ref())
            .send()
            .await
            .map_err(|e| YahooClient::map_request_error(config.timeout, e))?;

        // Try to get crumb from query1
        debug!(target: log_target!(), "Attempting to fetch crumb from query1");
        let crumb = get_crumb(&client, &crumb_url, config.timeout)
            .await
            .map_err(|e| {
                warn!(target: log_target!(), "Failed to fetch crumb: {}", e);
                crumb_failure("Failed to fetch crumb", e)
            })?;

        info!(target: log_target!(), "Successfully authenticated with Yahoo Finance");
        Ok(Self {
            crumb: RwLock::new(crumb.into()),
            refresh_guard: tokio::sync::Mutex::new(()),
            http_client: client,
            origin: config.origin.clone(),
            timeout: config.timeout,
        })
    }
}

/// A retriable failure (rate limit, 5xx, timeout, transport) passes through;
/// any other crumb failure means the session handshake was refused.
fn crumb_failure(context: &str, e: FinanceError) -> FinanceError {
    if e.is_retriable() {
        return e;
    }
    FinanceError::authentication_failed(format!("{context}: {e}")).with_provider(Provider::Yahoo)
}

/// Fetch crumb token from Yahoo Finance
async fn get_crumb(client: &reqwest::Client, crumb_url: &str, timeout: Duration) -> Result<String> {
    let response = client
        .get(crumb_url)
        .send()
        .await
        .map_err(|e| YahooClient::map_request_error(timeout, e))?;

    check_status(Provider::Yahoo, response.status())?;

    let crumb = response
        .text()
        .await
        .map_err(|e| YahooClient::map_request_error(timeout, e))?;

    // Validate crumb (should not contain HTML)
    if crumb.contains("<html") || crumb.contains("<!DOCTYPE") {
        return Err(FinanceError::provider_error(
            Provider::Yahoo,
            "Crumb response contains HTML instead of token",
        ));
    }

    debug!(target: log_target!(), "Successfully fetched crumb");
    Ok(crumb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_omits_the_crumb() {
        let auth = YahooAuth {
            crumb: RwLock::new("crumb-secret".into()),
            refresh_guard: tokio::sync::Mutex::new(()),
            http_client: reqwest::Client::new(),
            origin: None,
            timeout: Duration::from_secs(5),
        };
        assert!(!format!("{auth:?}").contains("crumb-secret"));
    }

    #[tokio::test]
    async fn a_non_ascii_crumb_is_accepted_with_debug_logging_on() {
        let _guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_max_level(tracing::Level::DEBUG)
                .with_writer(std::io::sink)
                .finish(),
        );
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/crumb")
            .with_body("aéééééé")
            .create_async()
            .await;
        let crumb = get_crumb(
            &reqwest::Client::new(),
            &format!("{}/crumb", server.url()),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        assert_eq!(crumb, "aéééééé");
    }

    async fn crumb_rate_limited_server() -> mockito::ServerGuard {
        let mut server = mockito::Server::new_async().await;
        server.mock("GET", "/").create_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_status(429)
            .create_async()
            .await;
        server
    }

    #[tokio::test]
    async fn a_rate_limited_crumb_fetch_is_not_an_authentication_failure() {
        let server = crumb_rate_limited_server().await;
        let config = ClientConfig {
            origin: Some(Arc::from(server.url())),
            ..ClientConfig::default()
        };
        let err = YahooAuth::authenticate_with_config(&config)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::RateLimited { .. }),
            "got {err:?}"
        );
    }

    #[tokio::test]
    async fn a_rate_limited_crumb_refresh_is_not_an_authentication_failure() {
        let server = crumb_rate_limited_server().await;
        let auth = YahooAuth {
            crumb: RwLock::new("old".into()),
            refresh_guard: tokio::sync::Mutex::new(()),
            http_client: reqwest::Client::new(),
            origin: Some(Arc::from(server.url())),
            timeout: Duration::from_secs(5),
        };
        let err = auth.refresh().await.unwrap_err();
        assert!(
            matches!(err, FinanceError::RateLimited { .. }),
            "got {err:?}"
        );
    }

    async fn crumb_status_error(status: usize) -> FinanceError {
        let mut server = mockito::Server::new_async().await;
        server.mock("GET", "/").create_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_status(status)
            .create_async()
            .await;
        let config = ClientConfig {
            origin: Some(Arc::from(server.url())),
            ..ClientConfig::default()
        };
        YahooAuth::authenticate_with_config(&config)
            .await
            .unwrap_err()
    }

    #[tokio::test]
    async fn a_crumb_server_error_stays_a_retriable_server_error() {
        let err = crumb_status_error(503).await;
        assert!(
            matches!(err, FinanceError::ExternalApi { status: 503, .. }) && err.is_retriable(),
            "got {err:?}"
        );
    }

    #[tokio::test]
    async fn a_refused_crumb_is_an_authentication_failure() {
        for status in [401, 403] {
            let err = crumb_status_error(status).await;
            assert!(
                matches!(err, FinanceError::AuthenticationFailed { .. }),
                "{status}: got {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_crumb_timeout_is_a_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/crumb", listener.local_addr().unwrap());
        let _held = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(5)).await;
            drop(socket);
        });
        let timeout = Duration::from_millis(100);
        let client = reqwest::Client::builder().timeout(timeout).build().unwrap();

        let err = crumb_failure(
            "Failed to fetch crumb",
            get_crumb(&client, &url, timeout).await.unwrap_err(),
        );

        assert!(matches!(err, FinanceError::Timeout { .. }), "got {err:?}");
    }

    async fn silent_origin() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(5)).await;
            drop(socket);
        });
        origin
    }

    #[tokio::test]
    async fn a_session_visit_timeout_is_a_retriable_timeout() {
        let config = ClientConfig {
            origin: Some(Arc::from(silent_origin().await)),
            timeout: Duration::from_millis(50),
            ..ClientConfig::default()
        };
        let err = YahooAuth::authenticate_with_config(&config)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::Timeout { .. }) && err.is_retriable(),
            "got {err:?}"
        );
    }

    #[tokio::test]
    async fn a_session_visit_timeout_on_refresh_is_a_retriable_timeout() {
        let timeout = Duration::from_millis(50);
        let auth = YahooAuth {
            crumb: RwLock::new("old".into()),
            refresh_guard: tokio::sync::Mutex::new(()),
            http_client: reqwest::Client::builder().timeout(timeout).build().unwrap(),
            origin: Some(Arc::from(silent_origin().await)),
            timeout,
        };
        let err = auth.refresh().await.unwrap_err();
        assert!(
            matches!(err, FinanceError::Timeout { .. }) && err.is_retriable(),
            "got {err:?}"
        );
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_authenticate() {
        let auth = YahooAuth::authenticate_with_config(&ClientConfig::default()).await;
        assert!(auth.is_ok());

        let auth = auth.unwrap();
        let crumb = auth.crumb();
        assert!(!crumb.is_empty());
        assert!(!crumb.contains("<html"));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn refresh_replaces_the_crumb() {
        let auth = YahooAuth::authenticate_with_config(&ClientConfig::default())
            .await
            .unwrap();
        let before = auth.crumb();
        auth.refresh().await.unwrap();
        let after = auth.crumb();
        assert!(!after.is_empty());
        assert!(!Arc::ptr_eq(&before, &after));
    }
}
