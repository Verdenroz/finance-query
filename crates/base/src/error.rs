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
    ProviderNotConfigured {
        /// Provider that needs credentials
        provider: Provider,
        /// Environment variable that supplies them
        env_var: String,
    },

    /// The requested symbol was not found
    #[error("Symbol not found: {}", symbol.as_deref().unwrap_or("unknown"))]
    SymbolNotFound {
        /// The symbol that was not found
        symbol: Option<String>,
        /// Additional context
        context: String,
    },

    /// Rate limit exceeded
    #[error("Rate limited{}", match retry_after {
        Some(d) => format!(" (retry after {}s)", d.as_secs()),
        None => String::new(),
    })]
    RateLimited {
        /// Provider that rate limited the request, when known
        provider: Option<Provider>,
        /// Time until retry is allowed
        retry_after: Option<Duration>,
    },

    /// HTTP request error
    ///
    /// The source is the underlying transport error, boxed so the HTTP
    /// client's types stay out of this crate's public API.
    #[error("HTTP request failed: {0}")]
    Http(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// Transport-level failure whose source is withheld.
    ///
    /// Providers that authenticate with an API key in the query string use
    /// this instead of [`FinanceError::Http`], because a `reqwest::Error`
    /// renders the full URL and would leak the key into logs.
    #[error("Network request to {provider} failed")]
    Network {
        /// Provider whose request failed
        provider: Provider,
    },

    /// Failed to parse JSON response
    #[error("JSON parse error: {0}")]
    Json(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// Response structure error - missing or malformed fields
    #[error("Response structure error in '{field}': {context}")]
    ResponseStructure {
        /// Field name that caused the error
        field: String,
        /// Error context
        context: String,
    },

    /// Invalid parameter provided
    #[error("Invalid parameter '{param}': {reason}")]
    InvalidParameter {
        /// Parameter name
        param: String,
        /// Reason for invalidity
        reason: String,
    },

    /// Network timeout
    #[error("Request timeout after {}ms", timeout.as_millis())]
    Timeout {
        /// Provider whose request timed out, when known
        provider: Option<Provider>,
        /// Timeout duration
        timeout: Duration,
    },

    /// Server error (5xx status codes)
    #[error("Server error {status}: {context}")]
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

    /// Error from an external (non-Yahoo) data API
    #[error(
        "External API error from '{}': HTTP {status}",
        provider.map(|p| p.as_str()).or(service.as_deref()).unwrap_or("unknown")
    )]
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
    Provider {
        /// Provider that failed
        provider: Provider,
        /// Error context
        context: String,
    },

    /// Error parsing an RSS/Atom feed
    #[error("Feed parse error for '{url}': {context}")]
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
    NotSupported {
        /// Provider identifier
        provider: Provider,
        /// The specific operation that isn't implemented
        operation: Operation,
        /// Other providers whose `capabilities()` declare this operation
        /// (informational — may still need a feature flag enabled and/or routing).
        candidates: Vec<Provider>,
    },

    /// Every provider routed for the operation declined it.
    #[error(
        "no routed provider supports {operation} (declined: {}); route it to a provider that does via Providers::builder().route(...)",
        join_providers(tried)
    )]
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
    NoProviderAvailable {
        /// The capability no configured provider declared
        capability: Capability,
        /// Providers whose `capabilities()` declare this capability
        /// (informational — may still need a feature flag enabled and/or routing).
        candidates: Vec<Provider>,
    },

    /// A route names a provider with no adapter registered for it.
    #[error(
        "no adapter registered for {provider}; register it with \
         ProvidersBuilder::with_adapter(..) before routing to it"
    )]
    ProviderNotRegistered {
        /// The provider id named by a route but never registered.
        provider: Provider,
    },

    /// A streaming connection failed or ended
    #[error("Stream {kind}: {context}")]
    Stream {
        /// What went wrong
        kind: StreamErrorKind,
        /// Error context
        context: String,
    },

    /// Translation backend failure (model download, load, or inference)
    #[cfg(feature = "translation")]
    #[error("Translation error: {context}")]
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
}

impl std::fmt::Display for StreamErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Connect => "connection failed",
            Self::Protocol => "protocol error",
            Self::Closed => "connection closed",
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
    /// Server errors (5xx)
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
        Self::Http(Box::new(error))
    }
}

impl From<serde_json::Error> for FinanceError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(Box::new(error))
    }
}

impl FinanceError {
    /// Check if this error is retriable
    pub fn is_retriable(&self) -> bool {
        matches!(
            self,
            FinanceError::Timeout { .. }
                | FinanceError::RateLimited { .. }
                | FinanceError::Http(_)
                | FinanceError::Network { .. }
                | FinanceError::AuthenticationFailed { .. }
                | FinanceError::Server { .. }
        ) || matches!(self, FinanceError::ExternalApi { status, .. } if *status >= 500)
    }

    /// Check if this error indicates an authentication issue
    pub fn is_auth_error(&self) -> bool {
        matches!(self, FinanceError::AuthenticationFailed { .. })
    }

    /// Check if this error indicates a not found issue
    pub fn is_not_found(&self) -> bool {
        matches!(self, FinanceError::SymbolNotFound { .. })
    }

    /// Suggested delay before retrying (for exponential backoff).
    ///
    /// A rate limit's own `retry_after` is passed through unrounded; other
    /// retriable errors get a fixed default.
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::RateLimited { retry_after, .. } => *retry_after,
            Self::Timeout { .. } => Some(Duration::from_secs(2)),
            Self::Server { status, .. } if *status >= 500 => Some(Duration::from_secs(5)),
            Self::AuthenticationFailed { .. } => Some(Duration::from_secs(1)),
            _ => None,
        }
    }

    /// Categorize errors for logging/metrics
    pub fn category(&self) -> ErrorCategory {
        match self {
            Self::AuthenticationFailed { .. } | Self::NotEntitled { .. } => ErrorCategory::Auth,
            Self::RateLimited { .. } => ErrorCategory::RateLimit,
            Self::Timeout { .. } => ErrorCategory::Timeout,
            Self::Server { .. } => ErrorCategory::Server,
            Self::SymbolNotFound { .. } => ErrorCategory::NotFound,
            Self::InvalidParameter { .. } => ErrorCategory::Validation,
            Self::Json(_) | Self::ResponseStructure { .. } | Self::FeedParse { .. } => {
                ErrorCategory::Parsing
            }
            Self::Http(_) | Self::Network { .. } | Self::Stream { .. } | Self::Io(_) => {
                ErrorCategory::Network
            }
            Self::Provider { .. } => ErrorCategory::Provider,
            Self::NotSupported { .. }
            | Self::NoProviderSupports { .. }
            | Self::NoProviderAvailable { .. } => ErrorCategory::Validation,
            Self::ExternalApi { .. } => ErrorCategory::Server,
            _ => ErrorCategory::Other,
        }
    }

    /// The provider that raised this error, when the variant records one
    pub fn provider(&self) -> Option<Provider> {
        match self {
            Self::AuthenticationFailed { provider, .. }
            | Self::NotEntitled { provider, .. }
            | Self::RateLimited { provider, .. }
            | Self::Timeout { provider, .. }
            | Self::Server { provider, .. }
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
        let network = FinanceError::Network {
            provider: Provider::Yahoo,
        };
        assert_eq!(network.category(), ErrorCategory::Network);
        assert_eq!(
            serde_json::to_string(&ErrorCategory::Network).unwrap(),
            "\"network\""
        );
    }

    #[test]
    fn with_provider_keeps_an_existing_attribution() {
        let error = FinanceError::RateLimited {
            provider: None,
            retry_after: None,
        }
        .with_provider(Provider::Fmp)
        .with_provider(Provider::Massive);
        assert_eq!(error.provider(), Some(Provider::Fmp));
    }

    #[test]
    fn with_provider_attributes_an_external_api_error_without_a_service() {
        let unnamed = FinanceError::ExternalApi {
            provider: None,
            service: None,
            status: 502,
        }
        .with_provider(Provider::Fmp);
        assert_eq!(unnamed.provider(), Some(Provider::Fmp));
        let named = FinanceError::ExternalApi {
            provider: None,
            service: Some("logo host".into()),
            status: 502,
        }
        .with_provider(Provider::Fmp);
        assert_eq!(named.provider(), None);
    }

    #[test]
    fn test_error_is_retriable() {
        assert!(
            FinanceError::Timeout {
                provider: None,
                timeout: Duration::from_secs(5)
            }
            .is_retriable()
        );
        assert!(
            FinanceError::RateLimited {
                provider: None,
                retry_after: None
            }
            .is_retriable()
        );
        assert!(
            FinanceError::AuthenticationFailed {
                provider: None,
                context: "test".to_string()
            }
            .is_retriable()
        );
        assert!(
            FinanceError::Server {
                provider: None,
                status: 500,
                context: "test".to_string()
            }
            .is_retriable()
        );
        assert!(
            !FinanceError::SymbolNotFound {
                symbol: Some("AAPL".to_string()),
                context: "test".to_string()
            }
            .is_retriable()
        );
        assert!(
            !FinanceError::InvalidParameter {
                param: "test".to_string(),
                reason: "invalid".to_string()
            }
            .is_retriable()
        );
    }

    #[test]
    fn with_symbol_names_the_symbol_in_the_message() {
        let err = FinanceError::SymbolNotFound {
            symbol: None,
            context: "HTTP 404 Not Found".to_string(),
        };
        assert_eq!(err.to_string(), "Symbol not found: unknown");
        assert_eq!(
            err.with_symbol("ZZZZNOTREAL").to_string(),
            "Symbol not found: ZZZZNOTREAL"
        );
    }

    #[test]
    fn with_symbol_keeps_an_existing_symbol() {
        let err = FinanceError::SymbolNotFound {
            symbol: Some("AAPL".to_string()),
            context: String::new(),
        };
        assert_eq!(
            err.with_symbol("MSFT").to_string(),
            "Symbol not found: AAPL"
        );
    }

    #[test]
    fn not_supported_never_lists_supporters() {
        let err = FinanceError::NotSupported {
            provider: Provider::Edgar,
            operation: Operation::PriceTargetSummary,
            candidates: vec![Provider::Edgar, Provider::Yahoo],
        };
        assert_eq!(
            err.to_string(),
            "edgar does not support price_target_summary; route it to a provider that does via Providers::builder().route(...)"
        );
    }

    #[test]
    fn no_provider_supports_names_the_decliners() {
        let err = FinanceError::NoProviderSupports {
            operation: Operation::PriceTargetSummary,
            tried: vec![Provider::Edgar, Provider::Yahoo],
        };
        assert!(err.to_string().starts_with(
            "no routed provider supports price_target_summary (declined: edgar, yahoo)"
        ));
    }

    #[test]
    fn test_error_is_auth_error() {
        assert!(
            FinanceError::AuthenticationFailed {
                provider: None,
                context: "test".to_string()
            }
            .is_auth_error()
        );
        assert!(
            !FinanceError::Timeout {
                provider: None,
                timeout: Duration::from_secs(5)
            }
            .is_auth_error()
        );
    }

    #[test]
    fn test_error_is_not_found() {
        assert!(
            FinanceError::SymbolNotFound {
                symbol: Some("AAPL".to_string()),
                context: "test".to_string()
            }
            .is_not_found()
        );
        assert!(
            !FinanceError::Timeout {
                provider: None,
                timeout: Duration::from_secs(5)
            }
            .is_not_found()
        );
    }

    #[test]
    fn test_retry_after() {
        assert_eq!(
            FinanceError::RateLimited {
                provider: None,
                retry_after: Some(Duration::from_secs(10))
            }
            .retry_after(),
            Some(Duration::from_secs(10))
        );
        assert_eq!(
            FinanceError::Timeout {
                provider: None,
                timeout: Duration::from_secs(5)
            }
            .retry_after(),
            Some(Duration::from_secs(2))
        );
        assert_eq!(
            FinanceError::Server {
                provider: None,
                status: 503,
                context: "test".to_string()
            }
            .retry_after(),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            FinanceError::SymbolNotFound {
                symbol: None,
                context: "test".to_string()
            }
            .retry_after(),
            None
        );
    }

    #[test]
    fn test_error_category() {
        assert_eq!(
            FinanceError::AuthenticationFailed {
                provider: None,
                context: "test".to_string()
            }
            .category(),
            ErrorCategory::Auth
        );
        assert_eq!(
            FinanceError::RateLimited {
                provider: None,
                retry_after: None
            }
            .category(),
            ErrorCategory::RateLimit
        );
        assert_eq!(
            FinanceError::Timeout {
                provider: None,
                timeout: Duration::from_secs(5)
            }
            .category(),
            ErrorCategory::Timeout
        );
        assert_eq!(
            FinanceError::SymbolNotFound {
                symbol: None,
                context: "test".to_string()
            }
            .category(),
            ErrorCategory::NotFound
        );
        assert_eq!(
            FinanceError::Provider {
                provider: Provider::Yahoo,
                context: "test".to_string()
            }
            .category(),
            ErrorCategory::Provider
        );
    }

    #[test]
    fn test_with_symbol() {
        let error = FinanceError::SymbolNotFound {
            symbol: None,
            context: "test".to_string(),
        }
        .with_symbol("AAPL");

        if let FinanceError::SymbolNotFound { symbol, .. } = error {
            assert_eq!(symbol, Some("AAPL".to_string()));
        } else {
            panic!("Expected SymbolNotFound");
        }
    }

    #[test]
    fn test_with_context() {
        let error = FinanceError::AuthenticationFailed {
            provider: None,
            context: "old".to_string(),
        }
        .with_context("new context");

        if let FinanceError::AuthenticationFailed { context, .. } = error {
            assert_eq!(context, "new context");
        } else {
            panic!("Expected AuthenticationFailed");
        }
    }
}
