use crate::models::quote::QuoteType;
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
    struct Known<T>(std::marker::PhantomData<T>);

    impl<'de, T: FromStr> serde::de::Visitor<'de> for Known<T> {
        type Value = Option<T>;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a string or null")
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
            Ok(value.parse().ok())
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D: serde::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_str(self)
        }
    }

    deserializer.deserialize_option(Known(std::marker::PhantomData))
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
    pub instrument_type: Option<QuoteType>,
    /// First trade date (Unix timestamp)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub first_trade_date: Option<i64>,
    /// Regular market time (Unix timestamp)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub regular_market_time: Option<i64>,
    /// Has pre/post market data
    pub has_pre_post_market_data: Option<bool>,
    /// Exchange UTC offset in seconds
    #[serde(alias = "gmtoffset")]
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

impl ChartMeta {
    /// Bars of `interval` in a trading year of this instrument's calendar:
    /// 365 days of 24 hours for crypto, 260 for currency pairs, 252 days of 23
    /// hours for futures and commodities, else 252 days of 6.5 hours. Use it as
    /// `BacktestConfig::bars_per_year`.
    ///
    /// The calendar comes from [`instrument_type`](Self::instrument_type), and
    /// an unknown instrument type uses the exchange calendar. Yahoo, Binance,
    /// Kraken and CoinGecko charts set it, as do Massive charts of `X:`, `C:`
    /// and `I:` tickers and every chart from a crypto or forex handle. Alpha
    /// Vantage and FMP serve every symbol from one endpoint and leave it unset.
    pub fn bars_per_year(&self, interval: Interval) -> f64 {
        crate::trading_calendar::periods_per_year(
            interval,
            crate::trading_calendar::TradingCalendar::of(self.instrument_type),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::ChartMeta;

    #[test]
    fn reads_yahoo_gmtoffset() {
        let meta: ChartMeta =
            serde_json::from_str(r#"{"symbol": "SAP.DE", "gmtoffset": 3600}"#).unwrap();
        assert_eq!(meta.gmt_offset, Some(3600));
        assert_eq!(serde_json::to_value(&meta).unwrap()["gmtOffset"], 3600);
    }
}
