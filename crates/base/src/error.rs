use crate::providers::{Capability, Operation, Provider};
use std::time::Duration;
use thiserror::Error;

fn join_providers(providers: &[Provider]) -> String {
    providers
        .iter()
        .map(|p| p.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Main error type for the library
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum FinanceError {
    /// Authentication failed (Yahoo Finance, SEC EDGAR, etc.)
    #[error("Authentication failed: {context}")]
    #[non_exhaustive]
    AuthenticationFailed {
        /// Provider that rejected the credential, when known
        provider: Option<Provider>,
        /// Error context
        context: String,
    },

    /// The credential is valid, but the account's plan doesn't include the
    /// requested data, such as history older than the plan allows.
    ///
    /// Distinct from [`FinanceError::AuthenticationFailed`], which means the
    /// credential itself was rejected.
    #[error("Not entitled: {context}")]
    #[non_exhaustive]
    NotEntitled {
        /// Provider whose plan lacks the data, when known
        provider: Option<Provider>,
        /// The provider's explanation
        context: String,
    },

    /// A provider is compiled in but has no credentials configured.
    ///
    /// Distinct from [`FinanceError::AuthenticationFailed`], which means a
    /// credential was supplied and rejected.
    #[error("{provider} is not configured; set {env_var}")]
    #[non_exhaustive]
    ProviderNotConfigured {
        /// Provider that needs credentials
        provider: Provider,
        /// Environment variable that supplies them
        env_var: String,
    },

    /// The requested symbol was not found
    #[error("Symbol not found: {}", symbol.as_deref().unwrap_or("unknown"))]
    #[non_exhaustive]
    SymbolNotFound {
        /// The symbol that was not found
        symbol: Option<String>,
        /// Additional context
        context: String,
        /// Provider that reported the symbol missing, when known
        provider: Option<Provider>,
    },

    /// Rate limit exceeded
    #[error("Rate limited{}", match retry_after {
        Some(d) => format!(" (retry after {}s)", d.as_secs()),
        None => String::new(),
    })]
    #[non_exhaustive]
    RateLimited {
        /// Provider that rate limited the request, when known
        provider: Option<Provider>,
        /// Time until retry is allowed
        retry_after: Option<Duration>,
    },

    /// HTTP request error
    ///
    /// The source is the underlying transport error, boxed. `From<reqwest::Error>`
    /// is implemented, so `?` on a `reqwest` call produces this variant.
    #[error("HTTP request failed: {source}")]
    #[non_exhaustive]
    Http {
        /// Provider whose request failed, when known
        provider: Option<Provider>,
        /// The transport error
        source: Box<dyn std::error::Error + Send + Sync>,
    },

    /// Transport-level failure whose source is withheld.
    ///
    /// Providers that authenticate with an API key in the query string use
    /// this instead of [`FinanceError::Http`], because a `reqwest::Error`
    /// renders the full URL and would leak the key into logs.
    #[error("Network request to {provider} failed")]
    #[non_exhaustive]
    Network {
        /// Provider whose request failed
        provider: Provider,
    },

    /// Failed to parse JSON response
    ///
    /// The source is the parser's error, boxed. `From<serde_json::Error>` is
    /// implemented, so `?` on a `serde_json` call produces this variant.
    #[error("JSON parse error: {source}")]
    #[non_exhaustive]
    Json {
        /// Provider whose response failed to parse, when known
        provider: Option<Provider>,
        /// The parser error
        source: Box<dyn std::error::Error + Send + Sync>,
    },

    /// Response structure error - missing or malformed fields
    #[error("Response structure error in '{field}': {context}")]
    #[non_exhaustive]
    ResponseStructure {
        /// Field name that caused the error
        field: String,
        /// Error context
        context: String,
        /// Provider whose response was malformed, when known
        provider: Option<Provider>,
    },

    /// Invalid parameter provided
    #[error("Invalid parameter '{param}': {reason}")]
    #[non_exhaustive]
    InvalidParameter {
        /// Parameter name
        param: String,
        /// Reason for invalidity
        reason: String,
    },

    /// Network timeout
    #[error("Request timeout after {}ms", timeout.as_millis())]
    #[non_exhaustive]
    Timeout {
        /// Provider whose request timed out, when known
        provider: Option<Provider>,
        /// Timeout duration
        timeout: Duration,
    },

    /// Server error (5xx status codes)
    #[error("Server error {status}: {context}")]
    #[non_exhaustive]
    Server {
        /// Provider that returned the error, when known
        provider: Option<Provider>,
        /// HTTP status code
        status: u16,
        /// Error context
        context: String,
    },

    /// A library invariant was violated; not tied to any provider
    #[error("Internal error: {0}")]
    Internal(String),

    /// I/O error
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Indicator calculation error
    #[cfg(feature = "indicators")]
    #[error("Indicator calculation error: {0}")]
    Indicator(#[from] crate::indicators::IndicatorError),

    /// HTTP error status, of any code, from a provider or other service API
    #[error(
        "External API error from '{}': HTTP {status}",
        provider.map(|p| p.as_str()).or(service.as_deref()).unwrap_or("unknown")
    )]
    #[non_exhaustive]
    ExternalApi {
        /// Provider whose API returned the status; `None` for a service that
        /// is not a registered provider
        provider: Option<Provider>,
        /// Name of the service when `provider` is `None`
        service: Option<String>,
        /// HTTP status code returned
        status: u16,
    },

    /// A provider failed in a way no other variant describes
    #[error("Error from '{provider}': {context}")]
    #[non_exhaustive]
    Provider {
        /// Provider that failed
        provider: Provider,
        /// Error context
        context: String,
    },

    /// Error parsing an RSS/Atom feed
    #[error("Feed parse error for '{url}': {context}")]
    #[non_exhaustive]
    FeedParse {
        /// Feed URL that failed
        url: String,
        /// Error context
        context: String,
    },

    /// The requested operation is not supported by this provider.
    #[error(
        "{provider} does not support {operation}; route it to a provider that does via Providers::builder().route(...)"
    )]
    #[non_exhaustive]
    NotSupported {
        /// Provider identifier
        provider: Provider,
        /// The specific operation that isn't implemented
        operation: Operation,
        /// Other providers whose `capabilities()` declare this operation
        /// (informational: may still need a feature flag enabled and/or routing).
        candidates: Vec<Provider>,
    },

    /// Every provider routed for the operation declined it.
    #[error(
        "no routed provider supports {operation} (declined: {}); route it to a provider that does via Providers::builder().route(...)",
        join_providers(tried)
    )]
    #[non_exhaustive]
    NoProviderSupports {
        /// The operation every routed provider declined
        operation: Operation,
        /// Providers that were tried and lack the operation
        tried: Vec<Provider>,
    },

    /// No configured provider supports this operation or all providers failed.
    #[error(
        "no provider available for {capability} (supported by: {}; route it via Providers::builder().route(...))",
        join_providers(candidates)
    )]
    #[non_exhaustive]
    NoProviderAvailable {
        /// The capability no configured provider declared
        capability: Capability,
        /// Providers whose `capabilities()` declare this capability
        /// (informational: may still need a feature flag enabled and/or routing).
        candidates: Vec<Provider>,
    },

    /// A route names a provider with no adapter registered for it.
    #[error(
        "no adapter registered for {provider}; register it with \
         ProvidersBuilder::with_adapter(..) before routing to it"
    )]
    #[non_exhaustive]
    ProviderNotRegistered {
        /// The provider id named by a route but never registered.
        provider: Provider,
    },

    /// A streaming connection failed or ended
    #[error("Stream {kind}: {context}")]
    #[non_exhaustive]
    Stream {
        /// What went wrong
        kind: StreamErrorKind,
        /// Error context
        context: String,
    },

    /// Translation backend failure (model download, load, or inference)
    #[cfg(feature = "translation")]
    #[error("Translation error: {context}")]
    #[non_exhaustive]
    Translation {
        /// Error context
        context: String,
    },
}

/// What went wrong on a streaming connection
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StreamErrorKind {
    /// The connection could not be established
    Connect,
    /// A message could not be sent, received or decoded
    Protocol,
    /// The peer closed the connection
    Closed,
    /// The consumer fell behind and the stream skipped updates.
    ///
    /// The only stream error that does not end the stream: the next item is
    /// the oldest update still buffered.
    Lagged,
}

impl std::fmt::Display for StreamErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Connect => "connection failed",
            Self::Protocol => "protocol error",
            Self::Closed => "connection closed",
            Self::Lagged => "consumer lagged",
        })
    }
}

/// Error category for logging and metrics
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ErrorCategory {
    /// Authentication errors
    Auth,
    /// Rate limiting errors
    RateLimit,
    /// Timeout errors
    Timeout,
    /// Server errors: a 5xx `Server` error, or an `ExternalApi` error of any status
    Server,
    /// Not found errors
    NotFound,
    /// Validation errors
    Validation,
    /// Parsing errors
    Parsing,
    /// The provider reported or returned a failure
    Provider,
    /// Transport failures: HTTP, network, stream and I/O errors
    Network,
    /// Other errors
    Other,
}

/// Result type alias for library operations
pub type Result<T> = std::result::Result<T, FinanceError>;

impl From<reqwest::Error> for FinanceError {
    fn from(error: reqwest::Error) -> Self {
        Self::http(error)
    }
}

impl From<serde_json::Error> for FinanceError {
    fn from(error: serde_json::Error) -> Self {
        Self::json(error)
    }
}

impl FinanceError {
    /// [`FinanceError::AuthenticationFailed`] with no provider attributed;
    /// set one with [`with_provider`](Self::with_provider).
    pub fn authentication_failed(context: impl Into<String>) -> Self {
        Self::AuthenticationFailed {
            provider: None,
            context: context.into(),
        }
    }

    /// [`FinanceError::NotEntitled`] with no provider attributed; set one
    /// with [`with_provider`](Self::with_provider).
    pub fn not_entitled(context: impl Into<String>) -> Self {
        Self::NotEntitled {
            provider: None,
            context: context.into(),
        }
    }

    /// [`FinanceError::ProviderNotConfigured`] for `provider`, naming the
    /// environment variable that supplies its credentials.
    pub fn provider_not_configured(provider: Provider, env_var: impl Into<String>) -> Self {
        Self::ProviderNotConfigured {
            provider,
            env_var: env_var.into(),
        }
    }

    /// [`FinanceError::SymbolNotFound`] for `symbol`, with no provider
    /// attributed.
    pub fn symbol_not_found(symbol: impl Into<String>, context: impl Into<String>) -> Self {
        Self::SymbolNotFound {
            symbol: Some(symbol.into()),
            context: context.into(),
            provider: None,
        }
    }

    /// [`FinanceError::SymbolNotFound`] for a response that does not name the
    /// symbol; attach it later with [`with_symbol`](Self::with_symbol).
    pub fn not_found(context: impl Into<String>) -> Self {
        Self::SymbolNotFound {
            symbol: None,
            context: context.into(),
            provider: None,
        }
    }

    /// [`FinanceError::RateLimited`] with no provider attributed; set one
    /// with [`with_provider`](Self::with_provider).
    pub fn rate_limited(retry_after: Option<Duration>) -> Self {
        Self::RateLimited {
            provider: None,
            retry_after,
        }
    }

    /// [`FinanceError::Network`] for a failed request to `provider`.
    pub fn network(provider: Provider) -> Self {
        Self::Network { provider }
    }

    /// [`FinanceError::Http`] wrapping a transport error from any HTTP
    /// client, with no provider attributed; set one with
    /// [`with_provider`](Self::with_provider).
    ///
    /// `?` on a `reqwest` call builds this variant through
    /// `From<reqwest::Error>`; use this for any other client.
    pub fn http(source: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        Self::Http {
            provider: None,
            source: source.into(),
        }
    }

    /// [`FinanceError::Json`] wrapping a response parse error from any
    /// parser, with no provider attributed; set one with
    /// [`with_provider`](Self::with_provider).
    ///
    /// `?` on a `serde_json` call builds this variant through
    /// `From<serde_json::Error>`; use this for any other parser.
    pub fn json(source: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        Self::Json {
            provider: None,
            source: source.into(),
        }
    }

    /// [`FinanceError::ResponseStructure`] for a missing or malformed
    /// `field`, with no provider attributed.
    pub fn response_structure(field: impl Into<String>, context: impl Into<String>) -> Self {
        Self::ResponseStructure {
            field: field.into(),
            context: context.into(),
            provider: None,
        }
    }

    /// [`FinanceError::InvalidParameter`] for `param`, rejected for `reason`.
    pub fn invalid_parameter(param: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::InvalidParameter {
            param: param.into(),
            reason: reason.into(),
        }
    }

    /// [`FinanceError::Timeout`] with no provider attributed; set one with
    /// [`with_provider`](Self::with_provider).
    pub fn timeout(timeout: Duration) -> Self {
        Self::Timeout {
            provider: None,
            timeout,
        }
    }

    /// [`FinanceError::Server`] with no provider attributed; set one with
    /// [`with_provider`](Self::with_provider).
    pub fn server(status: u16, context: impl Into<String>) -> Self {
        Self::Server {
            provider: None,
            status,
            context: context.into(),
        }
    }

    /// [`FinanceError::ExternalApi`] with neither provider nor service set.
    ///
    /// Attribute it with [`with_provider`](Self::with_provider), or with
    /// [`with_service`](Self::with_service) for a service that is not a
    /// registered provider.
    pub fn external_api(status: u16) -> Self {
        Self::ExternalApi {
            provider: None,
            service: None,
            status,
        }
    }

    /// [`FinanceError::Provider`] for a failure of `provider` that no other
    /// variant describes.
    pub fn provider_error(provider: Provider, context: impl Into<String>) -> Self {
        Self::Provider {
            provider,
            context: context.into(),
        }
    }

    /// [`FinanceError::FeedParse`] for the feed at `url`.
    pub fn feed_parse(url: impl Into<String>, context: impl Into<String>) -> Self {
        Self::FeedParse {
            url: url.into(),
            context: context.into(),
        }
    }

    /// [`FinanceError::NotSupported`]: `provider` does not implement
    /// `operation`, which `candidates` declare.
    pub fn not_supported(
        provider: Provider,
        operation: Operation,
        candidates: Vec<Provider>,
    ) -> Self {
        Self::NotSupported {
            provider,
            operation,
            candidates,
        }
    }

    /// [`FinanceError::NoProviderSupports`]: every provider in `tried`
    /// declined `operation`.
    pub fn no_provider_supports(operation: Operation, tried: Vec<Provider>) -> Self {
        Self::NoProviderSupports { operation, tried }
    }

    /// [`FinanceError::NoProviderAvailable`]: no configured provider declares
    /// `capability`, which `candidates` do.
    pub fn no_provider_available(capability: Capability, candidates: Vec<Provider>) -> Self {
        Self::NoProviderAvailable {
            capability,
            candidates,
        }
    }

    /// [`FinanceError::ProviderNotRegistered`] for a route naming `provider`.
    pub fn provider_not_registered(provider: Provider) -> Self {
        Self::ProviderNotRegistered { provider }
    }

    /// [`FinanceError::Stream`] of the given `kind`.
    pub fn stream(kind: StreamErrorKind, context: impl Into<String>) -> Self {
        Self::Stream {
            kind,
            context: context.into(),
        }
    }

    /// [`FinanceError::Translation`] for a translation backend failure.
    #[cfg(feature = "translation")]
    pub fn translation(context: impl Into<String>) -> Self {
        Self::Translation {
            context: context.into(),
        }
    }

    /// Check if this error is retriable
    ///
    /// A rejected credential is not: retrying a bad API key or an undeclared
    /// User-Agent fails the same way. Yahoo is the exception, since its cookie
    /// + crumb session expires and a new handshake recovers it.
    pub fn is_retriable(&self) -> bool {
        matches!(
            self,
            FinanceError::Timeout { .. }
                | FinanceError::RateLimited { .. }
                | FinanceError::Network { .. }
                | FinanceError::AuthenticationFailed {
                    provider: Some(Provider::Yahoo),
                    ..
                }
                | FinanceError::Server { .. }
        ) || matches!(self, FinanceError::ExternalApi { status, .. } if *status >= 500)
            || matches!(self, FinanceError::Http { .. } if !self.is_body_decode())
    }

    /// Check if this error indicates an authentication issue
    pub fn is_auth_error(&self) -> bool {
        matches!(self, FinanceError::AuthenticationFailed { .. })
    }

    /// Whether every provider tried lacks the operation, so the data is not
    /// served rather than failed to load. [`FinanceError::NoProviderAvailable`]
    /// is not counted: it also covers every provider failing or being skipped.
    pub fn is_not_served(&self) -> bool {
        matches!(
            self,
            FinanceError::NotSupported { .. } | FinanceError::NoProviderSupports { .. }
        )
    }

    /// Check if this error indicates a not found issue
    pub fn is_not_found(&self) -> bool {
        matches!(self, FinanceError::SymbolNotFound { .. })
    }

    /// Suggested delay before retrying (for exponential backoff).
    ///
    /// A rate limit's own `retry_after` is passed through unrounded. A timeout,
    /// including an `Http` transport timeout, gets 2 seconds, a `Server` error
    /// with status 500 or above 5 seconds, and a retriable
    /// `AuthenticationFailed` 1 second. Every other error returns `None`, even
    /// a retriable one such as `Network`.
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::RateLimited { retry_after, .. } => *retry_after,
            Self::Timeout { .. } => Some(Duration::from_secs(2)),
            Self::Http { .. } if self.is_transport_timeout() => Some(Duration::from_secs(2)),
            Self::Server { status, .. } if *status >= 500 => Some(Duration::from_secs(5)),
            Self::AuthenticationFailed { .. } if self.is_retriable() => {
                Some(Duration::from_secs(1))
            }
            _ => None,
        }
    }

    /// Categorize errors for logging/metrics
    pub fn category(&self) -> ErrorCategory {
        match self {
            Self::AuthenticationFailed { .. } | Self::NotEntitled { .. } => ErrorCategory::Auth,
            Self::RateLimited { .. } => ErrorCategory::RateLimit,
            Self::Timeout { .. } => ErrorCategory::Timeout,
            Self::Http { .. } if self.is_transport_timeout() => ErrorCategory::Timeout,
            Self::Server { .. } => ErrorCategory::Server,
            Self::SymbolNotFound { .. } => ErrorCategory::NotFound,
            Self::InvalidParameter { .. } => ErrorCategory::Validation,
            #[cfg(feature = "indicators")]
            Self::Indicator(_) => ErrorCategory::Validation,
            Self::Http { .. } if self.is_body_decode() => ErrorCategory::Parsing,
            Self::Json { .. } | Self::ResponseStructure { .. } | Self::FeedParse { .. } => {
                ErrorCategory::Parsing
            }
            Self::Http { .. } | Self::Network { .. } | Self::Stream { .. } | Self::Io(_) => {
                ErrorCategory::Network
            }
            Self::Provider { .. } => ErrorCategory::Provider,
            Self::NotSupported { .. }
            | Self::NoProviderSupports { .. }
            | Self::NoProviderAvailable { .. }
            | Self::ProviderNotConfigured { .. }
            | Self::ProviderNotRegistered { .. } => ErrorCategory::Validation,
            Self::ExternalApi { .. } => ErrorCategory::Server,
            _ => ErrorCategory::Other,
        }
    }

    fn reqwest_source(&self) -> Option<&reqwest::Error> {
        match self {
            Self::Http { source, .. } => source.downcast_ref(),
            _ => None,
        }
    }

    fn is_transport_timeout(&self) -> bool {
        self.reqwest_source()
            .is_some_and(reqwest::Error::is_timeout)
    }

    fn is_body_decode(&self) -> bool {
        self.reqwest_source().is_some_and(reqwest::Error::is_decode)
    }

    /// The provider that raised this error, when the variant records one
    pub fn provider(&self) -> Option<Provider> {
        match self {
            Self::AuthenticationFailed { provider, .. }
            | Self::NotEntitled { provider, .. }
            | Self::RateLimited { provider, .. }
            | Self::Timeout { provider, .. }
            | Self::Server { provider, .. }
            | Self::SymbolNotFound { provider, .. }
            | Self::ResponseStructure { provider, .. }
            | Self::Http { provider, .. }
            | Self::Json { provider, .. }
            | Self::ExternalApi { provider, .. } => *provider,
            Self::Network { provider }
            | Self::Provider { provider, .. }
            | Self::NotSupported { provider, .. }
            | Self::ProviderNotConfigured { provider, .. }
            | Self::ProviderNotRegistered { provider } => Some(*provider),
            _ => None,
        }
    }

    /// Attribute the error to `provider` when its variant carries one and none is set yet
    pub fn with_provider(mut self, provider: Provider) -> Self {
        if let Self::AuthenticationFailed { provider: p, .. }
        | Self::NotEntitled { provider: p, .. }
        | Self::RateLimited { provider: p, .. }
        | Self::Timeout { provider: p, .. }
        | Self::Server { provider: p, .. }
        | Self::SymbolNotFound { provider: p, .. }
        | Self::ResponseStructure { provider: p, .. }
        | Self::Http { provider: p, .. }
        | Self::Json { provider: p, .. }
        | Self::ExternalApi {
            provider: p,
            service: None,
            ..
        } = &mut self
        {
            p.get_or_insert(provider);
        }
        self
    }

    /// Name the service on a [`FinanceError::ExternalApi`] that has no
    /// provider attributed, for a service that is not a registered provider
    pub fn with_service(mut self, service: impl Into<String>) -> Self {
        if let Self::ExternalApi {
            provider: None,
            service: s,
            ..
        } = &mut self
        {
            *s = Some(service.into());
        }
        self
    }

    /// Name the requested symbol on a [`FinanceError::SymbolNotFound`] that
    /// does not already carry one (fluent API)
    pub fn with_symbol(mut self, symbol: impl Into<String>) -> Self {
        if let Self::SymbolNotFound {
            symbol: ref mut s @ None,
            ..
        } = self
        {
            *s = Some(symbol.into());
        }
        self
    }

    /// Add context to error (fluent API)
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        match self {
            Self::AuthenticationFailed {
                context: ref mut c, ..
            } => {
                *c = context.into();
            }
            Self::SymbolNotFound {
                context: ref mut c, ..
            } => {
                *c = context.into();
            }
            Self::ResponseStructure {
                context: ref mut c, ..
            } => {
                *c = context.into();
            }
            Self::Server {
                context: ref mut c, ..
            } => {
                *c = context.into();
            }
            Self::Provider {
                context: ref mut c, ..
            } => {
                *c = context.into();
            }
            Self::FeedParse {
                context: ref mut c, ..
            } => {
                *c = context.into();
            }
            _ => {}
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_variants_share_the_network_category() {
        let io = FinanceError::Io(std::io::Error::other("boom"));
        assert_eq!(io.category(), ErrorCategory::Network);
        let network = FinanceError::network(Provider::Yahoo);
        assert_eq!(network.category(), ErrorCategory::Network);
        assert_eq!(
            serde_json::to_string(&ErrorCategory::Network).unwrap(),
            "\"network\""
        );
    }

    #[test]
    fn with_provider_keeps_an_existing_attribution() {
        let error = FinanceError::rate_limited(None)
            .with_provider(Provider::Fmp)
            .with_provider(Provider::Massive);
        assert_eq!(error.provider(), Some(Provider::Fmp));
    }

    #[test]
    fn with_provider_attributes_not_found_and_structure_errors() {
        let not_found = FinanceError::not_found("").with_provider(Provider::Fmp);
        assert_eq!(not_found.provider(), Some(Provider::Fmp));
        let structure =
            FinanceError::response_structure("data", "missing").with_provider(Provider::Fred);
        assert_eq!(structure.provider(), Some(Provider::Fred));
    }

    #[test]
    fn with_provider_attributes_transport_and_json_errors() {
        let json = serde_json::from_str::<u32>("nope").unwrap_err();
        let error = FinanceError::from(json).with_provider(Provider::Fred);
        assert_eq!(error.provider(), Some(Provider::Fred));
        let http = reqwest::Client::new().get("not a url").build().unwrap_err();
        let error = FinanceError::from(http).with_provider(Provider::Fmp);
        assert_eq!(error.provider(), Some(Provider::Fmp));
    }

    #[test]
    fn with_provider_attributes_an_external_api_error_without_a_service() {
        let unnamed = FinanceError::external_api(502).with_provider(Provider::Fmp);
        assert_eq!(unnamed.provider(), Some(Provider::Fmp));
        let named = FinanceError::external_api(502)
            .with_service("logo host")
            .with_provider(Provider::Fmp);
        assert_eq!(named.provider(), None);
    }

    #[test]
    fn test_error_is_retriable() {
        assert!(FinanceError::timeout(Duration::from_secs(5)).is_retriable());
        assert!(FinanceError::rate_limited(None).is_retriable());
        assert!(!FinanceError::authentication_failed("test").is_retriable());
        assert!(
            !FinanceError::authentication_failed("bad key")
                .with_provider(Provider::Fmp)
                .is_retriable()
        );
        assert!(
            FinanceError::authentication_failed("HTTP 401")
                .with_provider(Provider::Yahoo)
                .is_retriable()
        );
        assert!(FinanceError::server(500, "test").is_retriable());
        assert!(!FinanceError::symbol_not_found("AAPL", "test").is_retriable());
        assert!(!FinanceError::invalid_parameter("test", "invalid").is_retriable());
    }

    #[test]
    fn with_symbol_names_the_symbol_in_the_message() {
        let err = FinanceError::not_found("HTTP 404 Not Found");
        assert_eq!(err.to_string(), "Symbol not found: unknown");
        assert_eq!(
            err.with_symbol("ZZZZNOTREAL").to_string(),
            "Symbol not found: ZZZZNOTREAL"
        );
    }

    #[test]
    fn with_symbol_keeps_an_existing_symbol() {
        let err = FinanceError::symbol_not_found("AAPL", "");
        assert_eq!(
            err.with_symbol("MSFT").to_string(),
            "Symbol not found: AAPL"
        );
    }

    #[test]
    fn not_supported_never_lists_supporters() {
        let err = FinanceError::not_supported(
            Provider::Edgar,
            Operation::PriceTargetSummary,
            vec![Provider::Edgar, Provider::Yahoo],
        );
        assert_eq!(
            err.to_string(),
            "edgar does not support price_target_summary; route it to a provider that does via Providers::builder().route(...)"
        );
    }

    #[test]
    fn no_provider_supports_names_the_decliners() {
        let err = FinanceError::no_provider_supports(
            Operation::PriceTargetSummary,
            vec![Provider::Edgar, Provider::Yahoo],
        );
        assert!(err.to_string().starts_with(
            "no routed provider supports price_target_summary (declined: edgar, yahoo)"
        ));
    }

    #[test]
    fn test_error_is_auth_error() {
        assert!(FinanceError::authentication_failed("test").is_auth_error());
        assert!(!FinanceError::timeout(Duration::from_secs(5)).is_auth_error());
    }

    #[test]
    fn test_error_is_not_found() {
        assert!(FinanceError::symbol_not_found("AAPL", "test").is_not_found());
        assert!(!FinanceError::timeout(Duration::from_secs(5)).is_not_found());
    }

    #[test]
    fn test_retry_after() {
        assert_eq!(
            FinanceError::rate_limited(Some(Duration::from_secs(10))).retry_after(),
            Some(Duration::from_secs(10))
        );
        assert_eq!(
            FinanceError::timeout(Duration::from_secs(5)).retry_after(),
            Some(Duration::from_secs(2))
        );
        assert_eq!(
            FinanceError::server(503, "test").retry_after(),
            Some(Duration::from_secs(5))
        );
        assert_eq!(FinanceError::not_found("test").retry_after(), None);
        let auth =
            |provider| FinanceError::authentication_failed("HTTP 401").with_provider(provider);
        assert_eq!(auth(Provider::Fmp).retry_after(), None);
        assert_eq!(
            auth(Provider::Yahoo).retry_after(),
            Some(Duration::from_secs(1))
        );
    }

    #[test]
    fn test_error_category() {
        assert_eq!(
            FinanceError::authentication_failed("test").category(),
            ErrorCategory::Auth
        );
        assert_eq!(
            FinanceError::rate_limited(None).category(),
            ErrorCategory::RateLimit
        );
        assert_eq!(
            FinanceError::timeout(Duration::from_secs(5)).category(),
            ErrorCategory::Timeout
        );
        assert_eq!(
            FinanceError::not_found("test").category(),
            ErrorCategory::NotFound
        );
        assert_eq!(
            FinanceError::provider_error(Provider::Yahoo, "test").category(),
            ErrorCategory::Provider
        );
    }

    #[test]
    fn configuration_errors_are_validation() {
        let not_configured = FinanceError::provider_not_configured(Provider::Fred, "FRED_API_KEY");
        assert_eq!(not_configured.category(), ErrorCategory::Validation);
        let not_registered = FinanceError::provider_not_registered(Provider::Yahoo);
        assert_eq!(not_registered.category(), ErrorCategory::Validation);
    }

    #[cfg(feature = "indicators")]
    #[test]
    fn indicator_errors_are_validation() {
        let error = FinanceError::from(crate::indicators::IndicatorError::LengthMismatch);
        assert_eq!(error.category(), ErrorCategory::Validation);
    }

    #[tokio::test]
    async fn a_transport_timeout_is_a_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _held = listener.accept().await;
            std::future::pending::<()>().await;
        });
        let timed_out = reqwest::Client::builder()
            .timeout(Duration::from_millis(50))
            .build()
            .unwrap()
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap_err();
        let error = FinanceError::from(timed_out);
        assert_eq!(error.category(), ErrorCategory::Timeout);
        assert!(error.is_retriable());
        assert_eq!(error.retry_after(), Some(Duration::from_secs(2)));
    }

    #[tokio::test]
    async fn a_body_that_is_not_json_is_a_parse_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 1024]).await;
            let response = "HTTP/1.1 200 OK\r\ncontent-length: 8\r\n\r\nnot json";
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let undecodable = reqwest::get(format!("http://{addr}/"))
            .await
            .unwrap()
            .json::<u32>()
            .await
            .unwrap_err();
        let error = FinanceError::from(undecodable);
        assert_eq!(error.category(), ErrorCategory::Parsing);
        assert!(!error.is_retriable());
        assert_eq!(error.retry_after(), None);
    }

    #[test]
    fn test_with_symbol() {
        let error = FinanceError::not_found("test").with_symbol("AAPL");

        if let FinanceError::SymbolNotFound { symbol, .. } = error {
            assert_eq!(symbol, Some("AAPL".to_string()));
        } else {
            panic!("Expected SymbolNotFound");
        }
    }

    #[test]
    fn test_with_context() {
        let error = FinanceError::authentication_failed("old").with_context("new context");

        if let FinanceError::AuthenticationFailed { context, .. } = error {
            assert_eq!(context, "new context");
        } else {
            panic!("Expected AuthenticationFailed");
        }
    }
}
