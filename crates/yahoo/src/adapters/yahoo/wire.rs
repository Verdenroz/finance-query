//! Response envelopes of the Yahoo chart, spark, recommendation and quote-type endpoints.

use finance_query_base::init;
use finance_query_base::models::chart::spark::Spark;
use finance_query_base::models::chart::{ChartMeta, result::ChartResult};
use finance_query_base::models::corporate::recommendation::result::RecommendationResult;
use finance_query_base::{Interval, TimeRange};
use serde::{Deserialize, Serialize};

/// Response wrapper for chart endpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartResponse {
    /// Chart container
    pub chart: ChartContainer,
}

/// Container for chart results
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartContainer {
    /// Chart results
    pub result: Option<Vec<ChartResult>>,
    /// Error if any
    pub error: Option<serde_json::Value>,
}

impl ChartResponse {
    /// Parse from JSON value
    pub fn from_json(value: serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value)
    }
}

/// Response wrapper for recommendations endpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationResponse {
    /// Finance container
    pub finance: RecommendationFinance,
}

/// Finance container for recommendations
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationFinance {
    /// Recommendation results
    pub result: Vec<RecommendationResult>,
    /// Error if any
    pub error: Option<serde_json::Value>,
}

/// Response wrapper for the quote type endpoint.
///
/// Deliberately minimal: the only consumer is transcript lookup
/// (`adapters::yahoo::corporate::transcripts::get_quartr_id`), and serde
/// ignores the many response fields nothing reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteTypeResponse {
    /// Quote type container
    pub quote_type: QuoteTypeContainer,
}

/// Container for quote type results
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteTypeContainer {
    /// Quote type results
    pub result: Vec<QuoteTypeResult>,
}

/// Quote type result for a symbol
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteTypeResult {
    /// Quartr ID (company ID for earnings transcripts)
    #[serde(rename = "quartrId")]
    pub quartr_id: Option<String>,
}

/// Response wrapper for spark endpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkResponse {
    /// Spark container
    pub spark: SparkContainer,
}

/// Container for spark results
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkContainer {
    /// Spark results per symbol
    pub result: Option<Vec<SparkSymbolResult>>,
    /// Error if any
    pub error: Option<serde_json::Value>,
}

/// Spark result for a single symbol
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkSymbolResult {
    /// Symbol
    pub symbol: String,
    /// Response data (array of chart-like responses)
    pub response: Vec<SparkData>,
}

/// Spark data (similar to chart result but with minimal indicators)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkData {
    /// Metadata about the chart
    pub meta: ChartMeta,
    /// Timestamps for each data point
    pub timestamp: Option<Vec<i64>>,
    /// Price indicators (only close by default)
    pub indicators: SparkIndicators,
}

/// Spark indicators containing only close prices
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkIndicators {
    /// Quote data (close prices only)
    pub quote: Vec<SparkQuote>,
}

/// Spark quote with only close prices
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkQuote {
    /// Close prices
    pub close: Option<Vec<Option<f64>>>,
}

impl SparkResponse {
    /// Parse from JSON value
    pub fn from_json(value: serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value)
    }
}

impl SparkSymbolResult {
    /// Builds the public [`Spark`], pairing each timestamp with its close.
    pub fn into_spark(
        &self,
        interval: Option<Interval>,
        range: Option<TimeRange>,
    ) -> Option<Spark> {
        let data = self.response.first()?;

        let prices = data
            .indicators
            .quote
            .first()
            .and_then(|q| q.close.as_deref())
            .unwrap_or_default();
        let (timestamps, closes) = match data.timestamp.as_deref() {
            Some(timestamps) => timestamps
                .iter()
                .zip(prices)
                .filter_map(|(&timestamp, &close)| Some((timestamp, close?)))
                .unzip(),
            None => (Vec::new(), prices.iter().flatten().copied().collect()),
        };

        Some(init!(Spark {
            symbol: self.symbol.clone(),
            meta: data.meta.clone(),
            timestamps,
            closes,
            interval,
            range,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result(value: serde_json::Value) -> SparkSymbolResult {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn spark_pairs_each_timestamp_with_its_close() {
        let spark = result(json!({
            "symbol": "AAPL",
            "response": [{
                "meta": {"symbol": "AAPL"},
                "timestamp": [1, 2, 3],
                "indicators": {"quote": [{"close": [1.5, null, 3.5]}]}
            }]
        }))
        .into_spark(None, None)
        .unwrap();
        assert_eq!(spark.timestamps, [1, 3]);
        assert_eq!(spark.closes, [1.5, 3.5]);
    }

    #[test]
    fn spark_without_timestamps_keeps_its_closes() {
        let spark = result(json!({
            "symbol": "AAPL",
            "response": [{
                "meta": {"symbol": "AAPL"},
                "indicators": {"quote": [{"close": [1.0, null, 2.0]}]}
            }]
        }))
        .into_spark(None, None)
        .unwrap();
        assert!(spark.timestamps.is_empty());
        assert_eq!(spark.closes, [1.0, 2.0]);
        assert_eq!(spark.percent_change(), Some(100.0));
    }
}
