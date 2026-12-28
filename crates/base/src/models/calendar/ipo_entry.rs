use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// An upcoming IPO calendar entry.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
pub struct IpoCalendarEntry {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Company name.
    pub name: Option<String>,
    /// IPO date.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub ipo_date: Option<NaiveDate>,
    /// Offer price range as plain numbers (e.g., `"15.00-17.00"`), or a
    /// single price (e.g., `"17.50"`) when both bounds are equal or only one
    /// is set.
    pub price_range: Option<String>,
    /// Exchange.
    pub exchange: Option<String>,
}
