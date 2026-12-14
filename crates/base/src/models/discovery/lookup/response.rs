//! Lookup Response Model
//!
//! Top-level wrapper for symbol lookup results

use super::LookupQuote;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Response wrapper for lookup endpoint
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[non_exhaustive]
#[serde(rename_all = "camelCase")]
pub struct LookupResults {
    /// Quote/document results
    #[serde(default)]
    pub quotes: Vec<LookupQuote>,
    /// Starting index
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<i32>,
    /// Total result count
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i32>,
}

impl LookupResults {
    /// Get all quote results
    pub fn quotes(&self) -> &[LookupQuote] {
        &self.quotes
    }

    /// Get total result count
    pub fn result_count(&self) -> i32 {
        self.count.unwrap_or(0)
    }

    /// Check if any results were found
    pub fn is_empty(&self) -> bool {
        self.quotes.is_empty()
    }
}

#[cfg(feature = "dataframe")]
impl LookupResults {
    /// Converts the quotes to a polars DataFrame.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        LookupQuote::vec_to_dataframe(&self.quotes)
    }
}
