use finance_query_types::Provider;

use crate::kit::keys::scoped_key;

/// The API key, endpoint and request budget a `ProvidersBuilder` holds for one
/// provider.
///
/// A custom provider reads its own options with [`ProviderOptions::current`]
/// inside a fetch method; the builder's `api_key`, `endpoint` and
/// `requests_per_minute` calls are visible there for the provider's id.
#[non_exhaustive]
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProviderOptions {
    /// Key set with `ProvidersBuilder::api_key`.
    pub api_key: Option<String>,
    /// Origin set with `ProvidersBuilder::endpoint`, without a trailing slash.
    pub endpoint: Option<String>,
    /// Budget set with `ProvidersBuilder::requests_per_minute`. Enforcing it is
    /// up to the provider.
    pub requests_per_minute: Option<u32>,
}

impl ProviderOptions {
    /// The options configured for `provider` on the `Providers` running the
    /// current fetch. Every field is `None` outside a fetch or when the
    /// builder set none.
    pub fn current(provider: Provider) -> Self {
        scoped_key(provider.as_str()).map_or_else(Self::default, |scoped| Self {
            api_key: Some(scoped.api_key).filter(|key| !key.is_empty()),
            endpoint: scoped.base_url,
            requests_per_minute: scoped.rpm,
        })
    }
}

impl std::fmt::Debug for ProviderOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderOptions")
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("endpoint", &self.endpoint)
            .field("requests_per_minute", &self.requests_per_minute)
            .finish()
    }
}
