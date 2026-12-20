//! Complete listing identity.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Provider-reported stock identity and listing lifecycle.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct StockListing {
    /// Stock symbol.
    pub symbol: String,
    /// Company or security name.
    pub name: Option<String>,
    /// Primary exchange code.
    pub exchange: Option<String>,
    /// Provider stock-type code.
    pub stock_type: Option<String>,
    /// Market locale.
    pub locale: Option<String>,
    /// Provider-reported listing status.
    pub active: Option<bool>,
    /// SEC Central Index Key, when the provider reports one.
    pub cik: Option<u64>,
    /// Composite security identifier.
    pub composite_figi: Option<String>,
    /// Share-class identifier.
    pub share_class_figi: Option<String>,
    /// Provider-reported listing date.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub list_date: Option<NaiveDate>,
    /// Provider-reported delisting instant, Unix epoch seconds.
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub delisted_at: Option<i64>,
}

/// A ticker a security started trading under on a date.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct TickerChange {
    /// First day under this ticker (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub date: NaiveDate,
    /// The ticker from that day.
    pub ticker: String,
}

/// An open-ended provider stock-type code.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct StockType {
    /// Provider code; unknown future codes are retained.
    pub code: String,
    /// Human-readable description.
    pub description: Option<String>,
    /// Asset class.
    pub asset_class: Option<String>,
    /// Market locale.
    pub locale: Option<String>,
}
