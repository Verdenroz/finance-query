//! Alpha Vantage API client for financial data.
//!
//! Requires the `alphavantage` feature flag and a free API key from
//! <https://www.alphavantage.co/support/#api-key>.
//!
//! Call [`init`] once at startup before using any query functions.
//!
//! # Quick Start
//!
//! ```text
//! use finance_query::{Providers, Provider, Capability, Interval, TimeRange};
//! use finance_query::format::Raw;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // Route capabilities to Alpha Vantage with Yahoo as fallback
//! let providers = Providers::builder()
//!     .route(Capability::QUOTE, [Provider::AlphaVantage, Provider::Yahoo])
//!     .route(Capability::CHART, [Provider::AlphaVantage, Provider::Yahoo])
//!     .route(Capability::ECONOMIC, [Provider::AlphaVantage])
//!     .build().await?;
//!
//! let ticker = providers.ticker("AAPL").build().await?;
//! let quote = ticker.quote::<Raw>().await?;
//! let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
//!
//! let gdp = providers.economic("REAL_GDP").series().await?;
//! # Ok(())
//! # }
//! ```

pub mod api;
mod client;
pub(crate) mod models;

pub(crate) mod commodities;
pub(crate) mod corporate;
pub(crate) mod crypto;
pub(crate) mod discovery;
pub(crate) mod economic;
pub(crate) mod forex;
pub(crate) mod fundamentals;
pub(crate) mod options;
pub(crate) mod quote;

use finance_query_base::error::Result;
use finance_query_base::support::singleton::{
    InitOptions, provider_build_client, provider_singleton_state,
};

// Re-export public query functions (used by alphavantage provider)
pub use commodities::*;
pub use corporate::*;
pub use crypto::*;
pub use economic::*;
pub use forex::*;
pub use fundamentals::*;
pub use options::*;
pub use quote::*;

/// Alpha Vantage free-tier rate limit: 25 requests/day.
/// Premium: 75 req/min = 1.25 req/sec.
/// Default to a conservative 1.0 req/sec.
const AV_RATE_PER_SEC: f64 = 1.0;

provider_singleton_state!(
    name = AlphaVantageSingleton,
    static_name = AV_SINGLETON,
    rate_const = AV_RATE_PER_SEC,
    provider_key = "alphavantage",
    already_init_reason = "Alpha Vantage client already initialized",
);

provider_build_client!(
    name = AlphaVantageSingleton,
    static_name = AV_SINGLETON,
    rate_const = AV_RATE_PER_SEC,
    provider_key = "alphavantage",
    env_var = "ALPHAVANTAGE_API_KEY",
    provider = finance_query_base::Provider::AlphaVantage,
    builder = client::AlphaVantageClientBuilder,
    client_ty = client::AlphaVantageClient,
);

/// Initialize the global Alpha Vantage client with an API key.
///
/// Optional when `ALPHAVANTAGE_API_KEY` is set. Calling it again, or after a
/// provider has read the key from the environment, succeeds when the key and
/// timeout match the ones already in use.
///
/// # Arguments
///
/// * `api_key` - Your Alpha Vantage API key (free at <https://www.alphavantage.co/support/#api-key>)
///
/// # Errors
///
/// Returns [`finance_query_base::FinanceError::InvalidParameter`] if the key is
/// empty, or if the client is already initialized with a different key or timeout.
pub fn init(api_key: impl Into<String>) -> Result<()> {
    init_with(api_key, InitOptions::default())
}

/// Initialize the global client with an API key and custom settings.
///
/// # Errors
///
/// Returns [`finance_query_base::FinanceError::InvalidParameter`] if the key is
/// empty, or if the client is already initialized with a different key or timeout.
pub fn init_with(api_key: impl Into<String>, options: InitOptions) -> Result<()> {
    set_singleton(api_key, options.request_timeout())
}

/// Symbol-keyed functions answer an unknown symbol with an "Error Message",
/// which the client reads as a bad parameter; report it as `SymbolNotFound`.
pub(crate) fn unknown_symbol(
    symbol: &str,
    error: finance_query_base::FinanceError,
) -> finance_query_base::FinanceError {
    match error {
        finance_query_base::FinanceError::InvalidParameter { reason, .. } => {
            finance_query_base::FinanceError::symbol_not_found(symbol, reason)
                .with_provider(finance_query_base::Provider::AlphaVantage)
        }
        other => other,
    }
}

/// Run `f` with the Alpha Vantage key scoped to a mock server at `url`.
#[cfg(test)]
pub(crate) async fn with_mock_server<F: std::future::Future>(url: &str, f: F) -> F::Output {
    use finance_query_base::support::keys::{ScopedKey, scope};

    let mut key = ScopedKey::new("test-key".into(), std::time::Duration::from_secs(5));
    key.base_url = Some(url.into());
    key.rpm = Some(600_000);
    scope(
        std::sync::Arc::new([("alphavantage", key)].into_iter().collect()),
        f,
    )
    .await
}

/// A mock server answering every request with the "Invalid API call" error
/// Alpha Vantage sends for an unknown symbol.
#[cfg(test)]
pub(crate) async fn invalid_api_call_server() -> (mockito::ServerGuard, mockito::Mock) {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("GET", "/query")
        .match_query(mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"Error Message": "Invalid API call. Please retry or visit the documentation (https://www.alphavantage.co/documentation/) for TIME_SERIES_DAILY."}"#)
        .create_async()
        .await;
    (server, mock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::error::FinanceError;

    #[test]
    fn init_accepts_the_held_key_and_rejects_a_different_one() {
        let _ = init("test-key-1");
        assert!(init("test-key-1").is_ok());

        let other_key = init("test-key-2").unwrap_err();
        assert!(matches!(other_key, FinanceError::InvalidParameter { .. }));
        assert!(
            format!("{other_key}").contains("different API key"),
            "{other_key}"
        );

        let other_timeout = init_with(
            "test-key-1",
            InitOptions::new().timeout(std::time::Duration::from_secs(5)),
        )
        .unwrap_err();
        assert!(
            format!("{other_timeout}").contains("different timeout"),
            "{other_timeout}"
        );
    }
}
