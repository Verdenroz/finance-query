use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// An upcoming earnings calendar entry.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
pub struct EarningsCalendarEntry {
    /// Ticker symbol.
    pub symbol: String,
    /// Company name.
    pub name: Option<String>,
    /// Report date.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub report_date: Option<String>,
    /// Fiscal date ending.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub fiscal_date_ending: Option<String>,
    /// Estimated EPS.
    pub estimate: Option<f64>,
    /// Currency.
    pub currency: Option<String>,
}
