//! Earnings History Module
//!
//! Contains historical earnings data comparing actual vs estimated earnings.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Historical earnings data
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EarningsHistory {
    /// Default methodology (e.g., "gaap")
    #[serde(default)]
    pub default_methodology: Option<String>,

    /// List of historical earnings
    #[serde(default)]
    pub history: Vec<EarningsHistoryEntry>,
}

/// Single historical earnings entry
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EarningsHistoryEntry {
    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Quarter for this earnings report
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(date = "s"))]
    pub quarter: Option<crate::models::quote::FormattedValue<i64>>,

    /// Period identifier (e.g., "-1q", "-2q")
    #[serde(default)]
    pub period: Option<String>,

    /// Currency code
    #[serde(default)]
    pub currency: Option<String>,

    /// Actual EPS reported
    #[serde(default)]
    pub eps_actual: Option<crate::models::quote::FormattedValue<f64>>,

    /// Estimated EPS
    #[serde(default)]
    pub eps_estimate: Option<crate::models::quote::FormattedValue<f64>>,

    /// Difference between actual and estimate
    #[serde(default)]
    pub eps_difference: Option<crate::models::quote::FormattedValue<f64>>,

    /// Surprise as a percent of the estimate (`6.34` is 6.34%)
    #[serde(default)]
    pub surprise_percent: Option<crate::models::quote::FormattedValue<f64>>,
}

impl EarningsHistory {
    /// Rescales the surprise percent of every entry from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_units(self) -> Self {
        Self {
            history: self
                .history
                .into_iter()
                .map(|e| EarningsHistoryEntry {
                    surprise_percent: e
                        .surprise_percent
                        .map(crate::models::quote::FormattedValue::fraction_to_percent),
                    ..e
                })
                .collect(),
            ..self
        }
    }
}

#[cfg(feature = "dataframe")]
rows_to_dataframe!(EarningsHistory, history, EarningsHistoryEntry);
