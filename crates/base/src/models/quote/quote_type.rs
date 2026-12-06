/// Quote Type module data
///
/// Contains metadata about the symbol including exchange, type, and timezone information.
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Response wrapper for the quote type endpoint.
///
/// Deliberately minimal: the only consumer is transcript lookup
/// (`adapters::yahoo::corporate::transcripts::get_quartr_id`), and serde
/// ignores the many response fields nothing reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct QuoteTypeResponse {
    /// Quote type container
    pub quote_type: QuoteTypeContainer,
}

/// Container for quote type results
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct QuoteTypeContainer {
    /// Quote type results
    pub result: Vec<QuoteTypeResult>,
}

/// Quote type result for a symbol
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct QuoteTypeResult {
    /// Quartr ID (company ID for earnings transcripts)
    #[serde(rename = "quartrId")]
    pub quartr_id: Option<String>,
}

/// Quote type metadata for a symbol (used in quoteSummary module)
///
/// Contains exchange information, company names, timezone data, and other metadata.
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct QuoteTypeData {
    /// Exchange code (e.g., "NMS", "NYQ")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<String>,

    /// First trade date as Unix epoch UTC
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    #[serde(alias = "firstTradeDateEpochUtc")]
    pub first_trade_date: Option<i64>,

    /// GMT offset in milliseconds
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(alias = "gmtOffSetMilliseconds")]
    pub gmt_offset_ms: Option<i64>,

    /// Full company name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_name: Option<String>,

    /// Maximum age of data in seconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age: Option<i64>,

    /// Message board ID for discussions
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_board_id: Option<String>,

    /// Quote type (e.g., "EQUITY", "ETF", "MUTUALFUND")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_type: Option<crate::models::quote::QuoteType>,

    /// Short company name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,

    /// Stock symbol
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,

    /// Full timezone name (e.g., "America/New_York")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_zone_full_name: Option<String>,

    /// Short timezone name (e.g., "EST", "PST")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_zone_short_name: Option<String>,

    /// Underlying symbol (for derivatives, usually same as symbol for stocks)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying_symbol: Option<String>,

    /// Unique identifier UUID
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_quote_type() {
        let json = r#"{
            "exchange": "NMS",
            "firstTradeDateEpochUtc": 345479400,
            "gmtOffSetMilliseconds": -18000000,
            "longName": "Apple Inc.",
            "maxAge": 1,
            "messageBoardId": "finmb_24937",
            "quoteType": "EQUITY",
            "shortName": "Apple Inc.",
            "symbol": "AAPL",
            "timeZoneFullName": "America/New_York",
            "timeZoneShortName": "EST",
            "underlyingSymbol": "AAPL",
            "uuid": "8b10e4ae-9eeb-3684-921a-9ab27e4d87aa"
        }"#;

        let quote_type: QuoteTypeData = serde_json::from_str(json).unwrap();
        assert_eq!(quote_type.symbol.as_deref(), Some("AAPL"));
        assert_eq!(quote_type.exchange.as_deref(), Some("NMS"));
        assert_eq!(
            quote_type.quote_type,
            Some(crate::models::quote::QuoteType::Equity)
        );
        assert_eq!(quote_type.long_name.as_deref(), Some("Apple Inc."));
    }
}
