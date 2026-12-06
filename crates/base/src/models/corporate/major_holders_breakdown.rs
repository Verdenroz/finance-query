//! Major Holders Breakdown Module
//!
//! Contains data about insider and institutional ownership percentages.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Breakdown of ownership by different types of holders
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct MajorHoldersBreakdown {
    /// Share of shares held by insiders, in percent (`7.79` is 7.79%)
    #[serde(default)]
    pub insiders_percent_held: Option<crate::models::quote::FormattedValue<f64>>,

    /// Number of institutions holding shares
    #[serde(default)]
    pub institutions_count: Option<crate::models::quote::FormattedValue<i64>>,

    /// Share of the float held by institutions, in percent
    #[serde(default)]
    pub institutions_float_percent_held: Option<crate::models::quote::FormattedValue<f64>>,

    /// Share of total shares held by institutions, in percent
    #[serde(default)]
    pub institutions_percent_held: Option<crate::models::quote::FormattedValue<f64>>,

    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,
}

impl MajorHoldersBreakdown {
    /// Rescales the held percents from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_units(self) -> Self {
        Self {
            insiders_percent_held: self
                .insiders_percent_held
                .map(crate::models::quote::FormattedValue::fraction_to_percent),
            institutions_float_percent_held: self
                .institutions_float_percent_held
                .map(crate::models::quote::FormattedValue::fraction_to_percent),
            institutions_percent_held: self
                .institutions_percent_held
                .map(crate::models::quote::FormattedValue::fraction_to_percent),
            ..self
        }
    }
}
