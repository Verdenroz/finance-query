//! Search Quote Model
//!
//! Represents individual stock/symbol search results

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};
use std::ops::Deref;

/// A collection of search quotes with DataFrame support.
///
/// This wrapper allows `search_results.quotes.to_dataframe()` syntax while still
/// acting like a `Vec<SearchQuote>` for iteration, indexing, etc.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SearchQuotes(pub Vec<SearchQuote>);

impl Deref for SearchQuotes {
    type Target = Vec<SearchQuote>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl IntoIterator for SearchQuotes {
    type Item = SearchQuote;
    type IntoIter = std::vec::IntoIter<SearchQuote>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a SearchQuotes {
    type Item = &'a SearchQuote;
    type IntoIter = std::slice::Iter<'a, SearchQuote>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[cfg(feature = "dataframe")]
impl SearchQuotes {
    /// Converts the quotes to a polars DataFrame.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        SearchQuote::vec_to_dataframe(&self.0)
    }
}

fn null_as_empty<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

/// A quote result from symbol search
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
#[serde(rename_all = "camelCase")]
pub struct SearchQuote {
    /// Stock symbol. Reads as empty when the source sends none or null, which
    /// a provider adapter leaves out of its results.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub symbol: String,
    /// Short name
    #[serde(alias = "shortname", skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    /// Long name
    #[serde(alias = "longname", skip_serializing_if = "Option::is_none")]
    pub long_name: Option<String>,
    /// Quote type (EQUITY, ETF, OPTION, etc.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_type: Option<crate::models::quote::QuoteType>,
    /// Exchange code
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<String>,
    /// Exchange display name
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(alias = "exchDisp")]
    pub exchange_display: Option<String>,
    /// Type display name
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(alias = "typeDisp")]
    pub type_display: Option<String>,
    /// Industry classification
    #[serde(skip_serializing_if = "Option::is_none")]
    pub industry: Option<String>,
    /// Industry display name
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(alias = "industryDisp")]
    pub industry_display: Option<String>,
    /// Sector classification
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sector: Option<String>,
    /// Sector display name
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(alias = "sectorDisp")]
    pub sector_display: Option<String>,
    /// Company logo URL (requires enableLogoUrl=true in search request)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo_url: Option<String>,
    /// Previous company name (for recent name changes)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowercase_upstream_name_keys_populate_the_names() {
        let quote: SearchQuote = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "shortname": "Apple Inc.",
            "longname": "Apple Inc."
        }))
        .unwrap();
        assert_eq!(quote.short_name.as_deref(), Some("Apple Inc."));
        assert_eq!(quote.long_name.as_deref(), Some("Apple Inc."));
    }

    #[test]
    fn a_search_hit_keeps_only_its_data_fields() {
        let quote: SearchQuote = serde_json::from_value(serde_json::json!({
            "exchange": "NMS", "shortname": "Meta Platforms, Inc.", "quoteType": "EQUITY",
            "symbol": "META", "index": "quotes", "score": 1855675520.0, "typeDisp": "Equity",
            "dispSecIndFlag": true, "isYahooFinance": true,
            "prevName": "Facebook, Inc.", "nameChangeDate": "2026-12-17"
        }))
        .unwrap();
        assert_eq!(quote.prev_name.as_deref(), Some("Facebook, Inc."));

        let serialized = serde_json::to_value(&quote).unwrap();
        for wire_only in [
            "index",
            "score",
            "dispSecIndFlag",
            "isYahooFinance",
            "nameChangeDate",
        ] {
            assert!(serialized.get(wire_only).is_none(), "{wire_only}");
        }
    }
}
