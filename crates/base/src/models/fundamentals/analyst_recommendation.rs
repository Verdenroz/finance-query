use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// An analyst stock recommendation (buy/hold/sell counts).
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
pub struct AnalystRecommendation {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Recommendation date.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub date: Option<NaiveDate>,
    /// Number of buy ratings.
    pub analyst_ratings_buy: Option<i32>,
    /// Number of hold ratings.
    pub analyst_ratings_hold: Option<i32>,
    /// Number of sell ratings.
    pub analyst_ratings_sell: Option<i32>,
    /// Number of strong buy ratings.
    pub analyst_ratings_strong_buy: Option<i32>,
    /// Number of strong sell ratings.
    pub analyst_ratings_strong_sell: Option<i32>,
}
