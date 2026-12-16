//! Financial Modeling Prep API client for financial data.
//!
//! Requires the `fmp` feature flag and an API key from
//! <https://financialmodelingprep.com/>.
//!
//! Call [`init`] once at startup before using any query functions.
//!
//! # Quick Start
//!
//! ```text
//! use finance_query::{Providers, Provider, Capability, StatementType, Frequency};
//! use finance_query::format::Raw;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // Route fundamentals and quote data to FMP with Yahoo as fallback
//! let providers = Providers::builder()
//!     .route(Capability::FUNDAMENTALS, [Provider::Fmp, Provider::Yahoo])
//!     .route(Capability::QUOTE, [Provider::Fmp, Provider::Yahoo])
//!     .build().await?;
//!
//! let ticker = providers.ticker("AAPL").build().await?;
//! let quote = ticker.quote::<Raw>().await?;
//! let income = ticker.financials(StatementType::Income, Frequency::Quarterly).await?;
//! # Ok(())
//! # }
//! ```

pub mod api;
#[cfg(feature = "bench-internals")]
pub mod bench;
mod client;
pub(crate) mod models;

// Capability-mapped subdirectory modules
pub(crate) mod commodities; // COMMODITIES
pub(crate) mod corporate; // CORPORATE
pub(crate) mod crypto; // CRYPTO
pub(crate) mod discovery; // DISCOVERY
pub(crate) mod forex; // FOREX
pub mod fundamentals; // FUNDAMENTALS
pub(crate) mod indices; // INDICES
pub(crate) mod market; // CALENDAR + MARKET
pub(crate) mod quote; // QUOTE

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::support::singleton::{
    InitOptions, provider_build_client, provider_singleton_state,
};

pub use models::*;

/// FMP sends `""` for missing text fields, so blank strings deserialize as `None`.
pub(crate) fn blank_as_none<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = <Option<String> as serde::Deserialize>::deserialize(deserializer)?;
    Ok(value.filter(|s| !s.trim().is_empty()))
}

/// Take the first row of a single-row FMP response.
///
/// FMP wraps per-symbol rollups in a single-element array; an empty one means
/// the symbol is absent from FMP's universe rather than that the call failed.
pub(crate) fn first_or_missing<T>(rows: Vec<T>, symbol: &str, field: &str) -> Result<T> {
    rows.into_iter().next().ok_or_else(|| {
        FinanceError::symbol_not_found(symbol, format!("FMP returned no {field} for {symbol}"))
    })
}

/// The first row of an FMP quote reply; an empty array means FMP does not
/// know the symbol.
pub(crate) fn first_quote(quotes: Vec<FmpQuoteDTO>, symbol: &str) -> Result<FmpQuoteDTO> {
    quotes.into_iter().next().ok_or_else(|| no_quote(symbol))
}

#[cold]
fn no_quote(symbol: &str) -> FinanceError {
    FinanceError::symbol_not_found(symbol, format!("FMP returned no quote for {symbol}"))
}

/// FMP default rate limit: 5 req/sec.
const FMP_RATE_PER_SEC: f64 = 5.0;

provider_singleton_state!(
    name = FmpSingleton,
    static_name = FMP_SINGLETON,
    rate_const = FMP_RATE_PER_SEC,
    provider_key = "fmp",
    already_init_reason = "FMP client already initialized",
);

provider_build_client!(
    name = FmpSingleton,
    static_name = FMP_SINGLETON,
    rate_const = FMP_RATE_PER_SEC,
    provider_key = "fmp",
    env_var = "FMP_API_KEY",
    env_missing_reason = "FMP_API_KEY not set. Call fmp::init(key) or set FMP_API_KEY env var.",
    builder = client::FmpClientBuilder,
    client_ty = client::FmpClient,
);

/// Initialize the global FMP client with an API key.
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

#[cfg(test)]
mod live_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::error::FinanceError;

    #[test]
    fn test_init_errors_on_double_init() {
        let _ = init("test-key-1");
        let result = init("test-key-2");
        assert!(matches!(result, Err(FinanceError::InvalidParameter { .. })));
    }
}
