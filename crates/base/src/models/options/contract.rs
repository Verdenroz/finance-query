use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};
use std::ops::Deref;

/// A collection of option contracts with DataFrame support.
///
/// This wrapper allows `options.calls().to_dataframe()` syntax while still
/// acting like a `Vec<OptionContract>` for iteration, indexing, etc.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Contracts(pub Vec<OptionContract>);

impl Deref for Contracts {
    type Target = Vec<OptionContract>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl IntoIterator for Contracts {
    type Item = OptionContract;
    type IntoIter = std::vec::IntoIter<OptionContract>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a Contracts {
    type Item = &'a OptionContract;
    type IntoIter = std::slice::Iter<'a, OptionContract>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[cfg(feature = "dataframe")]
impl Contracts {
    /// Converts the contracts to a polars DataFrame.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        OptionContract::vec_to_dataframe(&self.0)
    }
}

/// An options contract (call or put)
///
/// Obtain via `Ticker::options()`, or build one with `init!`.
#[non_exhaustive]
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
pub struct OptionContract {
    /// Contract symbol (e.g., "AAPL250117C00150000")
    pub contract_symbol: String,

    /// Strike price
    pub strike: f64,

    /// Contract currency
    pub currency: Option<String>,

    /// Last trade price
    pub last_price: Option<f64>,

    /// Price change
    pub change: Option<f64>,

    /// Percent change
    pub change_percent: Option<f64>,

    /// Trading volume
    pub volume: Option<f64>,

    /// Open interest
    pub open_interest: Option<f64>,

    /// Bid price
    pub bid: Option<f64>,

    /// Ask price
    pub ask: Option<f64>,

    /// Contract size (usually 100)
    pub contract_size: Option<String>,

    /// Expiration date (serialized as UTC-midnight Unix seconds)
    #[serde(default, with = "crate::kit::common::dates::epoch_day_opt")]
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub expiration: Option<NaiveDate>,

    /// Last trade date (Unix timestamp)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub last_trade_date: Option<i64>,

    /// Implied volatility
    pub implied_volatility: Option<f64>,

    /// Whether the option is in the money
    pub in_the_money: Option<bool>,
}
