//! GraphQL types for chart / OHLCV candle data.

use super::batch::GqlBatchError;
use super::events::{GqlCapitalGain, GqlDividend, GqlSplit};
use crate::graphql::pagination::{self, Page};
use async_graphql::{ComplexObject, Result, SimpleObject};
use serde::Deserialize;

/// A single OHLCV candle / price bar.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlCandle {
    pub timestamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub adj_close: Option<f64>,
}

/// Metadata associated with a chart response.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlChartMeta {
    pub symbol: String,
    pub currency: Option<String>,
    pub exchange_name: Option<String>,
    pub full_exchange_name: Option<String>,
    pub instrument_type: Option<String>,
    pub first_trade_date: Option<i64>,
    pub regular_market_time: Option<i64>,
    pub has_pre_post_market_data: Option<bool>,
    pub gmt_offset: Option<i64>,
    pub timezone: Option<String>,
    pub exchange_timezone_name: Option<String>,
    pub regular_market_price: Option<f64>,
    pub fifty_two_week_high: Option<f64>,
    pub fifty_two_week_low: Option<f64>,
    pub regular_market_day_high: Option<f64>,
    pub regular_market_day_low: Option<f64>,
    pub regular_market_volume: Option<f64>,
    pub chart_previous_close: Option<f64>,
    pub previous_close: Option<f64>,
    pub price_hint: Option<i32>,
    pub data_granularity: Option<String>,
    pub range: Option<String>,
}

/// Historical chart data for a single symbol.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase", complex)]
#[serde(rename_all = "camelCase")]
pub struct GqlChart {
    pub symbol: String,
    pub meta: GqlChartMeta,
    #[graphql(skip)]
    pub candles: Vec<GqlCandle>,
    /// Time interval used for this chart (e.g. "1d").
    pub interval: Option<String>,
    /// Time range used for this chart (e.g. "1mo").
    pub range: Option<String>,
    /// Candlestick pattern per candle (e.g. "Doji"), aligned 1:1 with the full
    /// candle list; `null` where no pattern was detected. Filled only when the
    /// chart is requested with `patterns: true`.
    #[serde(default)]
    pub patterns: Option<Vec<Option<String>>>,
    /// Dividends paid over the chart's range. Filled only with `events: true`.
    #[serde(default)]
    pub dividends: Option<Vec<GqlDividend>>,
    /// Stock splits over the chart's range. Filled only with `events: true`.
    #[serde(default)]
    pub splits: Option<Vec<GqlSplit>>,
    /// Capital gain distributions over the chart's range. Filled only with
    /// `events: true`.
    #[serde(default)]
    pub capital_gains: Option<Vec<GqlCapitalGain>>,
}

#[ComplexObject(rename_fields = "camelCase")]
impl GqlChart {
    /// OHLCV candles for the requested interval/range.
    async fn candles(
        &self,
        #[graphql(desc = "Max candles to return; omitted = every matching candle in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlCandle>> {
        pagination::paginate(&self.candles, first, after).await
    }
}

/// Wraps a symbol name with its chart data, used by the batch `charts` root field.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlSymbolChart {
    pub symbol: String,
    pub chart: GqlChart,
}

/// Result of the batch `charts` root field: successfully fetched charts plus
/// any per-symbol fetch errors.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(rename_fields = "camelCase", complex)]
pub struct GqlChartsBatch {
    #[graphql(skip)]
    pub charts: Vec<GqlSymbolChart>,
    pub errors: Vec<GqlBatchError>,
}

#[ComplexObject(rename_fields = "camelCase")]
impl GqlChartsBatch {
    /// Successfully fetched per-symbol charts.
    async fn charts(
        &self,
        #[graphql(desc = "Max symbols to return; omitted = every matching symbol in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlSymbolChart>> {
        pagination::paginate(&self.charts, first, after).await
    }
}

/// Lightweight sparkline data for a single symbol (close prices only).
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlSpark {
    pub symbol: String,
    pub meta: GqlChartMeta,
    pub timestamps: Vec<i64>,
    pub closes: Vec<f64>,
    pub interval: Option<String>,
    pub range: Option<String>,
}

/// Result of the batch `spark` root field: successfully fetched sparklines
/// plus any per-symbol fetch errors.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlSparkBatch {
    pub sparks: Vec<GqlSpark>,
    pub errors: Vec<GqlBatchError>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_with_patterns_and_events_keeps_them() {
        let json = serde_json::json!({
            "symbol": "AAPL",
            "meta": { "symbol": "AAPL" },
            "candles": [],
            "patterns": ["Doji", null],
            "dividends": [{ "timestamp": 1_700_000_000, "amount": 0.24 }],
            "splits": [{
                "timestamp": 1_598_832_000,
                "numerator": 4.0,
                "denominator": 1.0,
                "ratio": "4:1"
            }],
            "capitalGains": [{ "timestamp": 1_700_000_000, "amount": 1.5 }]
        });
        let chart: GqlChart = serde_json::from_value(json).unwrap();
        assert_eq!(chart.patterns, Some(vec![Some("Doji".to_string()), None]));
        assert_eq!(chart.dividends.unwrap()[0].amount, 0.24);
        assert_eq!(chart.splits.unwrap()[0].ratio, "4:1");
        assert_eq!(chart.capital_gains.unwrap()[0].amount, 1.5);
    }

    #[test]
    fn a_chart_without_them_leaves_them_null() {
        let json = serde_json::json!({
            "symbol": "AAPL",
            "meta": { "symbol": "AAPL" },
            "candles": []
        });
        let chart: GqlChart = serde_json::from_value(json).unwrap();
        assert!(chart.patterns.is_none() && chart.dividends.is_none());
    }
}
