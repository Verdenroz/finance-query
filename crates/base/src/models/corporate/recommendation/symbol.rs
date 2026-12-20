//! Similar Symbol module
//!
//! Contains the SimilarSymbol type representing a recommended symbol.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A similar/recommended symbol with score
///
/// Obtain via `Ticker::similar_symbols()`, or build one with `init!`.
#[non_exhaustive]
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
pub struct SimilarSymbol {
    /// Stock symbol
    pub symbol: String,
    /// Recommendation score (higher = more similar), or `None` when the
    /// provider lists peers without scoring them
    pub score: Option<f64>,
}
