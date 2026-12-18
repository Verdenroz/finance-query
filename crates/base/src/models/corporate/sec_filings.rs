//! SEC Filings Module
//!
//! Contains recent SEC filing information (10-K, 10-Q, 8-K, etc.).

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// SEC filings data
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SecFilings {
    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// List of SEC filings
    #[serde(default)]
    pub filings: Vec<SecFiling>,
}

/// Individual SEC filing
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SecFiling {
    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Filing date (string format)
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub date: Option<NaiveDate>,

    /// Filing date (epoch timestamp)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(skip))]
    pub epoch_date: Option<i64>,

    /// Type of filing (e.g., "10-K", "10-Q", "8-K")
    #[serde(default)]
    #[serde(rename = "type")]
    pub filing_type: Option<String>,

    /// Title of the filing
    #[serde(default)]
    pub title: Option<String>,

    /// URL to the Edgar filing
    #[serde(default)]
    pub edgar_url: Option<String>,

    /// List of exhibits associated with this filing
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub exhibits: Vec<SecExhibit>,
}

/// SEC filing exhibit
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SecExhibit {
    /// Type/number of exhibit (e.g., "EX-21.1", "10-K")
    #[serde(default)]
    #[serde(rename = "type")]
    pub exhibit_type: Option<String>,

    /// URL to the exhibit document
    #[serde(default)]
    pub url: Option<String>,
}

#[cfg(feature = "dataframe")]
rows_to_dataframe!(SecFilings, filings, SecFiling);
