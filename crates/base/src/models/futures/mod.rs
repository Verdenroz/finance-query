//! Futures market data models.
//!
//! Canonical public types for futures contracts and quotes,
//! shared across Yahoo, Massive, and other futures data providers.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Commitments of Traders weekly positioning models (CFTC).
pub mod cot;

/// A futures contract quote.
///
/// Obtain via `Providers::futures``(symbol).quote()`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct FuturesQuote {
    /// Contract symbol in the serving provider's format (e.g., Yahoo `"ES=F"`
    /// for the E-mini S&P 500; Massive `"ESZ6"`)
    pub symbol: String,
    /// Human-readable contract name
    pub name: Option<String>,
    /// Product code of the underlying (e.g., `"ES"`, `"CL"`). Massive sets it;
    /// Yahoo leaves it `None`.
    pub underlying: Option<String>,
    /// Exchange where the contract trades
    pub exchange: Option<String>,
    /// Contract expiration date as YYYY-MM-DD
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub expiration_date: Option<NaiveDate>,
    /// Current contract price
    pub price: Option<f64>,
    /// Price change
    pub change: Option<f64>,
    /// Price change as a percentage (e.g. `9.62` for 9.62%)
    pub change_percent: Option<f64>,
    /// Open interest (number of outstanding contracts)
    pub open_interest: Option<f64>,
    /// Session volume in contracts
    pub volume: Option<f64>,
    /// Unix timestamp of the last update, in seconds
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub timestamp: Option<i64>,
}

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;
