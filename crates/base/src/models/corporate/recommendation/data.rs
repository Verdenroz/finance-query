//! Recommendation aggregate module
//!
//! Contains the fully typed Recommendation structure for similar/recommended symbols.

use super::SimilarSymbol;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Fully typed recommendation data
///
/// Aggregates the queried symbol and its recommendations into a single
/// convenient structure. This is the recommended type for serialization
/// and API responses.
///
/// Obtain via `Ticker::recommendations()`, or build one with `init!`.
#[non_exhaustive]
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    /// Symbol that was queried
    pub symbol: String,

    /// Recommended/similar symbols with scores
    pub recommendations: Vec<SimilarSymbol>,

    /// Which provider supplied this data (None = Yahoo Finance default)
    pub provider_id: Option<finance_query_types::Provider>,
}

impl Recommendation {
    /// Get just the symbol strings
    pub fn symbols(&self) -> Vec<&str> {
        self.recommendations
            .iter()
            .map(|s| s.symbol.as_str())
            .collect()
    }

    /// Get the number of recommendations
    pub fn count(&self) -> usize {
        self.recommendations.len()
    }
}

#[cfg(feature = "dataframe")]
impl Recommendation {
    /// Converts the recommendations to a polars DataFrame.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        SimilarSymbol::vec_to_dataframe(&self.recommendations)
    }
}
