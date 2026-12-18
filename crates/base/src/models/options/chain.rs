use super::contract::OptionContract;
use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Options chain data for a specific expiration
///
/// Note: This struct has no `Default`, so construct via serde or `init!` with a `..base`.
/// Obtain it via `Ticker::options()`.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
pub struct OptionChain {
    /// Expiration date; `None` groups contracts from providers that do not supply an
    /// expiration
    #[serde(default, deserialize_with = "crate::kit::common::dates::iso_date_opt")]
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub expiration_date: Option<NaiveDate>,

    /// Call options
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub calls: Vec<OptionContract>,

    /// Put options
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub puts: Vec<OptionContract>,
}
