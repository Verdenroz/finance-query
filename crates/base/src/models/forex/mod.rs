//! Forex (foreign exchange) market data models.
//!
//! Canonical public types for currency pair quotes and exchange rates,
//! shared across Massive, FMP, and Alpha Vantage providers.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A forex currency pair quote (e.g., EUR/USD).
///
/// Obtain via `Providers::forex` then
/// `.quote()`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct ForexQuote {
    /// Currency pair symbol (e.g., `"EURUSD"`, `"BTCUSD"`)
    pub symbol: String,
    /// Base currency code (e.g., `"EUR"`)
    pub base_currency: Option<String>,
    /// Quote currency code (e.g., `"USD"`)
    pub quote_currency: Option<String>,
    /// Current exchange rate (bid)
    pub bid: Option<f64>,
    /// Ask price
    pub ask: Option<f64>,
    /// Midpoint or last traded price
    pub price: Option<f64>,
    /// Price change
    pub change: Option<f64>,
    /// Price change percentage
    pub change_percent: Option<f64>,
    /// Unix timestamp of the last update
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub timestamp: Option<i64>,
}

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;
