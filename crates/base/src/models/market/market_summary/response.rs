//! Market Summary Response Model
//!
//! Represents market summary quotes from Yahoo Finance

use crate::models::quote::FormattedValue;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A single market summary quote (index, currency, commodity, etc.)
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct MarketSummaryQuote {
    /// Stock symbol
    pub symbol: String,
    /// Full market name
    pub full_exchange_name: Option<String>,
    /// Exchange code
    pub exchange: Option<String>,
    /// Short name
    pub short_name: Option<String>,
    /// Quote type (INDEX, CURRENCY, FUTURE, etc.)
    pub quote_type: Option<crate::models::quote::QuoteType>,
    /// Market state (REGULAR, PRE, POST, CLOSED)
    pub market_state: Option<crate::models::quote::MarketState>,
    /// Regular market price
    #[serde(default)]
    pub regular_market_price: Option<FormattedValue<f64>>,
    /// Regular market change
    #[serde(default)]
    pub regular_market_change: Option<FormattedValue<f64>>,
    /// Regular market change in percent points (`1.2` is 1.2%)
    #[serde(default)]
    pub regular_market_change_percent: Option<FormattedValue<f64>>,
    /// Regular market previous close
    #[serde(default)]
    pub regular_market_previous_close: Option<FormattedValue<f64>>,
    /// Time of the last regular-session price, Unix epoch seconds
    #[serde(default, deserialize_with = "raw_seconds")]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub regular_market_time: Option<i64>,
}

/// Reads Yahoo's `{raw, fmt}` wrapper or a bare number as epoch seconds.
fn raw_seconds<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Seconds {
        Formatted { raw: Option<i64> },
        Plain(i64),
    }
    Ok(
        Option::<Seconds>::deserialize(deserializer)?.and_then(|seconds| match seconds {
            Seconds::Formatted { raw } => raw,
            Seconds::Plain(seconds) => Some(seconds),
        }),
    )
}

/// Raw response from market summary endpoint
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct RawMarketSummaryResponse {
    pub market_summary_response: Option<MarketSummaryResult>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct MarketSummaryResult {
    pub result: Option<Vec<MarketSummaryQuote>>,
}

impl MarketSummaryQuote {
    /// Parse market summary quotes from the raw JSON response
    #[doc(hidden)]
    pub fn from_response(value: serde_json::Value) -> Result<Vec<Self>, serde_json::Error> {
        let raw: RawMarketSummaryResponse = serde_json::from_value(value)?;
        Ok(raw
            .market_summary_response
            .and_then(|r| r.result)
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_market_time_reads_the_raw_epoch_seconds() {
        let quotes = MarketSummaryQuote::from_response(serde_json::json!({
            "marketSummaryResponse": {"result": [{
                "symbol": "ES=F",
                "regularMarketTime": {"raw": 1797559633, "fmt": "9:07PM EST"}
            }]}
        }))
        .unwrap();
        assert_eq!(quotes[0].regular_market_time, Some(1_797_559_633));

        let serialized = serde_json::to_value(&quotes[0]).unwrap();
        assert_eq!(serialized["regularMarketTime"], 1_797_559_633);
        let back: MarketSummaryQuote = serde_json::from_value(serialized).unwrap();
        assert_eq!(back.regular_market_time, Some(1_797_559_633));
    }
}
