use crate::adapters::yahoo::endpoints::{api, base, resolve};
use finance_query_base::config::ClientConfig;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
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
}

impl std::fmt::Debug for YahooAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YahooAuth")
            .field("crumb", &&*self.crumb())
            .finish()
    }
}

fn urls(origin: Option<&str>) -> Result<(Cow<'static, str>, Cow<'static, str>)> {
    Ok((
        resolve(origin, base::YAHOO_FC)?,
        resolve(origin, api::CRUMB_QUERY1)?,
    ))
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
            .map_err(|e| FinanceError::Provider {
                provider: Provider::Yahoo,
                context: format!("Failed to establish session: {}", e),
            })?;
        let crumb = get_crumb(&self.http_client, &crumb_url)
            .await
            .map_err(|e| FinanceError::AuthenticationFailed {
                provider: Some(Provider::Yahoo),
                context: format!("Failed to refresh crumb: {}", e),
            })?;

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

        // Apply proxy if configured
        if let Some(proxy_url) = &config.proxy {
            debug!(target: log_target!(), "Configuring proxy: {}", proxy_url);
            let proxy = Proxy::all(proxy_url).map_err(|e| FinanceError::InvalidParameter {
                param: "proxy".to_string(),
                reason: format!("Invalid proxy URL: {}", e),
            })?;
            builder = builder.proxy(proxy);
        }

        let client = builder
            .build()
            .map_err(|e| FinanceError::Internal(format!("Failed to create HTTP client: {}", e)))?;

        // Visit fc.yahoo.com to establish session
        let (fc, crumb_url) = urls(config.origin.as_deref())?;
        debug!(target: log_target!(), "Visiting {} to establish session", fc);
        client
            .get(fc.as_ref())
            .send()
            .await
            .map_err(|e| FinanceError::Provider {
                provider: Provider::Yahoo,
                context: format!("Failed to establish session: {}", e),
            })?;

        // Try to get crumb from query1
        debug!(target: log_target!(), "Attempting to fetch crumb from query1");
        let crumb = get_crumb(&client, &crumb_url).await.map_err(|e| {
            warn!(target: log_target!(), "Failed to fetch crumb: {}", e);
            FinanceError::AuthenticationFailed {
                provider: Some(Provider::Yahoo),
                context: format!("Failed to fetch crumb: {}", e),
            }
        })?;

        info!(target: log_target!(), "Successfully authenticated with Yahoo Finance");
        Ok(Self {
            crumb: RwLock::new(crumb.into()),
            refresh_guard: tokio::sync::Mutex::new(()),
            http_client: client,
            origin: config.origin.clone(),
        })
    }
}

/// Fetch crumb token from Yahoo Finance
async fn get_crumb(client: &reqwest::Client, crumb_url: &str) -> Result<String> {
    let response = client
        .get(crumb_url)
        .send()
        .await
        .map_err(|e| FinanceError::Provider {
            provider: Provider::Yahoo,
            context: format!("Crumb request failed: {}", e),
        })?;

    if !response.status().is_success() {
        return Err(FinanceError::Provider {
            provider: Provider::Yahoo,
            context: format!("Crumb request returned status {}", response.status()),
        });
    }

    let crumb = response.text().await.map_err(|e| FinanceError::Provider {
        provider: Provider::Yahoo,
        context: format!("Failed to read crumb response: {}", e),
    })?;

    // Validate crumb (should not contain HTML)
    if crumb.contains("<html") || crumb.contains("<!DOCTYPE") {
        return Err(FinanceError::Provider {
            provider: Provider::Yahoo,
            context: "Crumb response contains HTML instead of token".to_string(),
        });
    }

    debug!(target: log_target!(),
        "Successfully fetched crumb: {}",
        &crumb[..10.min(crumb.len())]
    );
    Ok(crumb)
}

#[cfg(test)]
mod tests {
    use super::*;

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
