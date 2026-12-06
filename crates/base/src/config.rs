use std::sync::Arc;
use std::time::Duration;

/// Default HTTP request timeout
#[doc(hidden)]
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Default language for API requests
pub(crate) const DEFAULT_LANG: &str = "en-US";

/// Default region for API requests
pub(crate) const DEFAULT_REGION: &str = "US";

/// Configuration for Yahoo Finance client
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// HTTP request timeout
    pub timeout: Duration,
    /// Optional proxy URL
    pub proxy: Option<String>,
    /// Language code for API requests (e.g., "en-US", "ja-JP", "de-DE")
    pub lang: String,
    /// Region code for API requests (e.g., "US", "JP", "DE")
    pub region: String,
    /// Origin that replaces every Yahoo host, set by a provider endpoint override.
    pub origin: Option<Arc<str>>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            proxy: None,
            lang: DEFAULT_LANG.to_string(),
            region: DEFAULT_REGION.to_string(),
            origin: None,
        }
    }
}

impl ClientConfig {
    /// The default config plus the endpoint of the enclosing
    /// `Providers::scope` for `provider_key`, when there is one.
    #[doc(hidden)]
    pub fn scoped(provider_key: &str) -> Self {
        Self {
            origin: crate::adapters::keys::scoped_key(provider_key)
                .and_then(|key| key.base_url)
                .map(Arc::from),
            ..Self::default()
        }
    }
}
