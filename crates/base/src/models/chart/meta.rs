use crate::{Interval, Provider, TimeRange};
use finance_query_derive::Init;
/// Chart Metadata module
///
/// Contains metadata about chart data including symbol, exchange, timezone, and price information.
use serde::{Deserialize, Serialize};
use std::str::FromStr;

fn known_or_none<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: FromStr,
{
    Ok(Option::<String>::deserialize(deserializer)?.and_then(|s| s.parse().ok()))
}

/// Metadata for chart data
///
/// Build one with `init!`, or obtain it via `Ticker::chart()`.
#[non_exhaustive]
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
pub struct ChartMeta {
    /// Stock symbol
    pub symbol: String,
    /// Currency
    pub currency: Option<String>,
    /// Exchange name
    pub exchange_name: Option<String>,
    /// Full exchange name
    pub full_exchange_name: Option<String>,
    /// Instrument type
    pub instrument_type: Option<String>,
    /// First trade date (Unix timestamp)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub first_trade_date: Option<i64>,
    /// Regular market time (Unix timestamp)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub regular_market_time: Option<i64>,
    /// Has pre/post market data
    pub has_pre_post_market_data: Option<bool>,
    /// GMT offset
    pub gmt_offset: Option<i64>,
    /// Timezone
    pub timezone: Option<String>,
    /// Exchange timezone name
    pub exchange_timezone_name: Option<String>,
    /// Regular market price
    pub regular_market_price: Option<f64>,
    /// Fifty two week high
    pub fifty_two_week_high: Option<f64>,
    /// Fifty two week low
    pub fifty_two_week_low: Option<f64>,
    /// Regular market day high
    pub regular_market_day_high: Option<f64>,
    /// Regular market day low
    pub regular_market_day_low: Option<f64>,
    /// Regular market volume
    pub regular_market_volume: Option<f64>,
    /// Chart previous close
    pub chart_previous_close: Option<f64>,
    /// Previous close
    pub previous_close: Option<f64>,
    /// Price hint (decimal places)
    pub price_hint: Option<i32>,
    /// Data granularity
    #[serde(default, deserialize_with = "known_or_none")]
    pub data_granularity: Option<Interval>,
    /// Range
    #[serde(default, deserialize_with = "known_or_none")]
    pub range: Option<TimeRange>,

    /// Which data provider served this data (e.g., "yahoo", "massive").
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider_id: Option<Provider>,
}
