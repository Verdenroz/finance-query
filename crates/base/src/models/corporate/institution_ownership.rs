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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
pub struct InstitutionOwner {
    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Name of the organization
    #[serde(default)]
    pub organization: Option<String>,

    /// Percentage of shares held
    #[serde(default)]
    pub pct_held: Option<crate::models::quote::FormattedValue<f64>>,

    /// Number of shares held
    #[serde(default)]
    pub position: Option<crate::models::quote::FormattedValue<i64>>,

    /// Total value of holdings
    #[serde(default)]
    pub value: Option<crate::models::quote::FormattedValue<i64>>,

    /// Percentage change in position
    #[serde(default)]
    pub pct_change: Option<crate::models::quote::FormattedValue<f64>>,

    /// Date of report
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(date = "s"))]
    pub report_date: Option<crate::models::quote::FormattedValue<i64>>,
}

#[cfg(feature = "dataframe")]
rows_to_dataframe!(InstitutionOwnership, ownership_list, InstitutionOwner);
