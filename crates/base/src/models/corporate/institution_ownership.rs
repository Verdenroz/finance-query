//! Institution Ownership Module
//!
//! Contains data about institutional ownership (mutual funds, pension funds, etc.).

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Institutional ownership data
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct InstitutionOwnership {
    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// List of institutional owners
    #[serde(default)]
    pub ownership_list: Vec<InstitutionOwner>,
}

/// Individual institutional owner
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct InstitutionOwner {
    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Name of the organization
    #[serde(default)]
    pub organization: Option<String>,

    /// Share of the company held, in percent (`7.79` is 7.79%)
    #[serde(default, alias = "pctHeld")]
    pub held_percent: Option<crate::models::quote::FormattedValue<f64>>,

    /// Number of shares held
    #[serde(default)]
    pub position: Option<crate::models::quote::FormattedValue<i64>>,

    /// Total value of holdings
    #[serde(default)]
    pub value: Option<crate::models::quote::FormattedValue<i64>>,

    /// Change in position, in percent (`-1.5` is a 1.5% reduction)
    #[serde(default, alias = "pctChange")]
    pub change_percent: Option<crate::models::quote::FormattedValue<f64>>,

    /// Date of report
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(date = "s"))]
    pub report_date: Option<crate::models::quote::FormattedValue<i64>>,
}

impl InstitutionOwnership {
    /// Rescales the held and change percents from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_units(self) -> Self {
        Self {
            ownership_list: self
                .ownership_list
                .into_iter()
                .map(|o| InstitutionOwner {
                    held_percent: o
                        .held_percent
                        .map(crate::models::quote::FormattedValue::fraction_to_percent),
                    change_percent: o
                        .change_percent
                        .map(crate::models::quote::FormattedValue::fraction_to_percent),
                    ..o
                })
                .collect(),
            ..self
        }
    }
}

#[cfg(feature = "dataframe")]
rows_to_dataframe!(InstitutionOwnership, ownership_list, InstitutionOwner);
