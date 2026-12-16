//! Massive API client for financial data.
//!
//! Requires the `massive` feature flag and an API key from
//! <https://massive.com/>.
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
//! // Route chart and quote data to Massive with Yahoo as fallback
//! let providers = Providers::builder()
//!     .route(Capability::CHART, [Provider::Massive, Provider::Yahoo])
//!     .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
//!     .build().await?;
//!
//! let ticker = providers.ticker("AAPL").build().await?;
//! let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
//! let quote = ticker.quote::<Raw>().await?;
//! # Ok(())
//! # }
//! ```

#[cfg(feature = "bench-internals")]
pub mod bench;
mod client;
pub(crate) mod models;

// Capability-mapped subdirectory modules
pub(crate) mod chart; // CHART
mod corporate; // CORPORATE
mod discovery; // DISCOVERY
mod economic; // ECONOMIC
mod filings; // FILINGS
mod fundamentals; // FUNDAMENTALS
mod quote; // QUOTE

// Asset-class subdirectory modules
mod crypto; // CRYPTO
mod forex; // FOREX
mod futures; // FUTURES
mod indices; // INDICES
pub(crate) mod options; // OPTIONS

pub(crate) mod websocket;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::support::common::encode_path_segment;
use finance_query_base::support::singleton::{
    InitOptions, provider_build_client, provider_singleton_state,
};

fn invalid_page(field: &str) -> FinanceError {
    FinanceError::response_structure(field, "invalid stock provider response")
}

/// Encode a ticker for a URL path, keeping the `:` of a market prefix such
/// as `X:BTCUSD` literal.
fn encode_ticker(ticker: &str) -> String {
    ticker
        .split(':')
        .map(encode_path_segment)
        .collect::<Vec<_>>()
        .join(":")
}

// Capability modules
pub use chart::*;
pub use corporate::*;
pub use discovery::*;
pub use fundamentals::*;
pub use options::snapshots::fetch_options_response;
pub use quote::*;

// Asset-class modules
pub use crypto::aggregates::fetch_crypto_grouped_daily_response;
pub use crypto::snapshots::*;
pub use forex::aggregates::fetch_forex_grouped_daily_response;
pub use forex::quotes::*;
pub use futures::snapshots::*;
pub use indices::snapshots::*;

// Other capability modules
pub use economic::*;
pub use filings::*;

// Paid plans are unmetered; a free-plan key sets `requests_per_minute(Massive, 5)`.
const PG_RATE_PER_SEC: f64 = 5.0;

provider_singleton_state!(
    name = MassiveSingleton,
    static_name = PG_SINGLETON,
    rate_const = PG_RATE_PER_SEC,
    provider_key = "massive",
    already_init_reason = "Massive client already initialized",
);

provider_build_client!(
    name = MassiveSingleton,
    static_name = PG_SINGLETON,
    rate_const = PG_RATE_PER_SEC,
    provider_key = "massive",
    env_var = "MASSIVE_API_KEY",
    env_var_fallback = "POLYGON_API_KEY",
    env_missing_reason =
        "MASSIVE_API_KEY not set. Call massive::init(key) or set MASSIVE_API_KEY env var.",
    builder = client::MassiveClientBuilder,
    client_ty = client::MassiveClient,
);

/// Initialize the global Massive client with an API key.
///
/// Must be called before using any query functions. A repeat call with the
/// same key and timeout succeeds; a different key or timeout is an error.
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] if the key is empty, or if the
/// client is already initialized with a different key or timeout.
pub fn init(api_key: impl Into<String>) -> Result<()> {
    init_with(api_key, InitOptions::default())
}

/// Initialize the global client with an API key and custom settings.
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] if the key is empty, or if the
/// client is already initialized with a different key or timeout.
pub fn init_with(api_key: impl Into<String>, options: InitOptions) -> Result<()> {
    set_singleton(api_key, options.request_timeout())
}

/// Internal: read the configured API key, preferring one scoped to a
/// `Providers` instance. Used by the websocket module.
pub(crate) fn api_key() -> Result<String> {
    if let Some(scoped) = finance_query_base::support::keys::scoped_key("massive") {
        return Ok(scoped.api_key);
    }
    if PG_SINGLETON.get().is_none() {
        let _ = build_client()?;
    }
    PG_SINGLETON
        .get()
        .map(|s| s.api_key.clone())
        .ok_or_else(|| {
            FinanceError::invalid_parameter(
                "massive",
                "Massive not initialized. Call massive::init(api_key) first.",
            )
        })
}

#[cfg(test)]
mod live_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_ticker_keeps_the_market_prefix() {
        assert_eq!(encode_ticker("X:BTCUSD"), "X:BTCUSD");
        assert_eq!(encode_ticker("AAPL"), "AAPL");
        assert_eq!(encode_ticker("X:../v3?a"), "X:..%2Fv3%3Fa");
        assert_eq!(encode_ticker(".."), "%252E%252E");
    }

    #[test]
    fn test_init_errors_on_double_init() {
        let _ = init("test-key-1");
        let result = init("test-key-2");
        assert!(matches!(result, Err(FinanceError::InvalidParameter { .. })));
    }
}
