//! Price Module
//!
//! Contains detailed pricing data for a stock including pre/post market data,
//! exchange information, and market state.

use crate::models::format::{Both, Format};
use crate::models::quote::{FormattedValue, MarketState};
use finance_query_derive::FormatConvert;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Detailed pricing data for a stock
///
/// Includes current price, pre/post market data, volume, market cap, and exchange information.
///
/// The type parameter `F` controls how numeric fields are represented:
/// - `Price` / `Price<Both>`: default; fields hold `FormattedValue<T>`
/// - `Price<Raw>`: fields hold `T` directly (e.g. `Option<f64>`)
/// - `Price<Pretty>`: fields hold `Option<String>` (human-readable)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FormatConvert, Default, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase", bound = "")]
#[non_exhaustive]
pub struct Price<F: Format = Both> {
    /// Maximum age of the data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Pre-market change in percent (`1.23` is 1.23%)
    #[serde(default)]
    pub pre_market_change_percent: Option<F::Value<f64>>,

    /// Pre-market change value
    #[serde(default)]
    pub pre_market_change: Option<F::Value<f64>>,

    /// Pre-market time as Unix timestamp
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub pre_market_time: Option<i64>,

    /// Pre-market price
    #[serde(default)]
    pub pre_market_price: Option<F::Value<f64>>,

    /// Pre-market data source
    #[serde(default)]
    pub pre_market_source: Option<String>,

    /// Post-market change in percent (`1.23` is 1.23%)
    #[serde(default)]
    pub post_market_change_percent: Option<F::Value<f64>>,

    /// Post-market change value
    #[serde(default)]
    pub post_market_change: Option<F::Value<f64>>,

    /// Post-market time as Unix timestamp
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub post_market_time: Option<i64>,

    /// Post-market price
    #[serde(default)]
    pub post_market_price: Option<F::Value<f64>>,

    /// Post-market data source
    #[serde(default)]
    pub post_market_source: Option<String>,

    /// Regular market change in percent (`1.23` is 1.23%)
    #[serde(default)]
    pub regular_market_change_percent: Option<F::Value<f64>>,

    /// Regular market change value
    #[serde(default)]
    pub regular_market_change: Option<F::Value<f64>>,

    /// Regular market time as Unix timestamp
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub regular_market_time: Option<i64>,

    /// Price hint for decimal places
    #[serde(default)]
    pub price_hint: Option<F::Value<i64>>,

    /// Current regular market price
    #[serde(default)]
    pub regular_market_price: Option<F::Value<f64>>,

    /// Regular market day high
    #[serde(default)]
    pub regular_market_day_high: Option<F::Value<f64>>,

    /// Regular market day low
    #[serde(default)]
    pub regular_market_day_low: Option<F::Value<f64>>,

    /// Regular market volume
    #[serde(default)]
    pub regular_market_volume: Option<F::Value<f64>>,

    /// Average daily volume over 10 days
    #[serde(default)]
    #[serde(alias = "averageDailyVolume10Day")]
    pub average_daily_volume_10d: Option<F::Value<f64>>,

    /// Average daily volume over 3 months
    #[serde(default)]
    #[serde(alias = "averageDailyVolume3Month")]
    pub average_daily_volume_3m: Option<F::Value<f64>>,

    /// Regular market previous close
    #[serde(default)]
    pub regular_market_previous_close: Option<F::Value<f64>>,

    /// Regular market data source
    #[serde(default)]
    pub regular_market_source: Option<String>,

    /// Regular market open price
    #[serde(default)]
    pub regular_market_open: Option<F::Value<f64>>,

    /// Exchange code (e.g., "NMS" for NASDAQ)
    #[serde(default)]
    pub exchange: Option<String>,

    /// Exchange name (e.g., "NasdaqGS")
    #[serde(default)]
    pub exchange_name: Option<String>,

    /// Exchange data delay, in minutes
    #[serde(default)]
    pub exchange_data_delayed_by: Option<i32>,

    /// Current market state (e.g., "REGULAR", "POST", "PRE")
    #[serde(default)]
    pub market_state: Option<crate::models::quote::MarketState>,

    /// Quote type (e.g., "EQUITY", "ETF", "MUTUALFUND")
    #[serde(default)]
    pub quote_type: Option<crate::models::quote::QuoteType>,

    /// Stock symbol
    #[serde(default)]
    pub symbol: Option<String>,

    /// Underlying symbol (for derivatives)
    #[serde(default)]
    pub underlying_symbol: Option<String>,

    /// Short name of the security
    #[serde(default)]
    pub short_name: Option<String>,

    /// Long name of the security
    #[serde(default)]
    pub long_name: Option<String>,

    /// Currency code (e.g., "USD")
    #[serde(default)]
    pub currency: Option<String>,

    /// Quote source name
    #[serde(default)]
    pub quote_source_name: Option<String>,

    /// Currency symbol (e.g., "$")
    #[serde(default)]
    pub currency_symbol: Option<String>,

    /// From currency (for currency pairs)
    #[serde(default)]
    pub from_currency: Option<String>,

    /// To currency (for currency pairs)
    #[serde(default)]
    pub to_currency: Option<String>,

    /// Last market
    #[serde(default)]
    pub last_market: Option<String>,

    /// Market capitalization
    #[serde(default)]
    pub market_cap: Option<F::Value<i64>>,
}

impl Price<Both> {
    /// Rescales the change-percent fields from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_changes(self) -> Self {
        Self {
            pre_market_change_percent: self
                .pre_market_change_percent
                .map(FormattedValue::fraction_to_percent),
            post_market_change_percent: self
                .post_market_change_percent
                .map(FormattedValue::fraction_to_percent),
            regular_market_change_percent: self
                .regular_market_change_percent
                .map(FormattedValue::fraction_to_percent),
            ..self
        }
    }

    /// Returns the current price (regular market price)
    pub fn current_price(&self) -> Option<f64> {
        self.regular_market_price.as_ref()?.raw
    }

    /// Returns the day's change in price
    pub fn day_change(&self) -> Option<f64> {
        self.regular_market_change.as_ref()?.raw
    }

    /// Returns the day's change in percent (`1.23` is 1.23%)
    pub fn day_change_percent(&self) -> Option<f64> {
        self.regular_market_change_percent.as_ref()?.raw
    }

    /// Returns the day's trading range as (low, high)
    pub fn day_range(&self) -> Option<(f64, f64)> {
        let low = self.regular_market_day_low.as_ref()?.raw?;
        let high = self.regular_market_day_high.as_ref()?.raw?;
        Some((low, high))
    }

    /// Returns whether the market is currently open
    pub fn is_market_open(&self) -> bool {
        self.market_state == Some(MarketState::Regular)
    }

    /// Returns whether this is in pre-market trading
    pub fn is_pre_market(&self) -> bool {
        self.market_state == Some(MarketState::Pre)
    }

    /// Returns whether this is in post-market trading
    pub fn is_post_market(&self) -> bool {
        self.market_state == Some(MarketState::Post)
    }

    /// Returns the most relevant current price based on market state
    ///
    /// Returns the post-market price in post-market and the pre-market price in pre-market.
    /// Between sessions (`PostPost`, `PrePre`) it returns whichever of the two was quoted
    /// later, but only when that is later than the regular market price. Falls back to the
    /// regular market price.
    pub fn live_price(&self) -> Option<f64> {
        live_price(
            self.market_state.as_ref(),
            (raw(&self.regular_market_price), self.regular_market_time),
            (raw(&self.pre_market_price), self.pre_market_time),
            (raw(&self.post_market_price), self.post_market_time),
        )
    }
}

/// A price and the Unix time it was quoted at.
pub(crate) type Quoted = (Option<f64>, Option<i64>);

pub(crate) fn raw(value: &Option<FormattedValue<f64>>) -> Option<f64> {
    value.as_ref()?.raw
}

/// The live price shared by [`Price::live_price`] and `Quote::live_price`.
pub(crate) fn live_price(
    state: Option<&MarketState>,
    regular: Quoted,
    pre: Quoted,
    post: Quoted,
) -> Option<f64> {
    match state {
        Some(MarketState::Post) => post.0.or(regular.0),
        Some(MarketState::Pre) => pre.0.or(regular.0),
        Some(MarketState::PostPost) => latest_extended(regular, [pre, post]),
        Some(MarketState::PrePre) => latest_extended(regular, [post, pre]),
        _ => regular.0,
    }
}

/// The later-quoted extended-hours price when it postdates the regular price; on equal or
/// missing times the last entry of `extended` wins.
fn latest_extended((regular, regular_time): Quoted, extended: [Quoted; 2]) -> Option<f64> {
    extended
        .into_iter()
        .filter_map(|(price, time)| Some((price?, time)))
        .filter(|(_, time)| {
            regular.is_none() || time.is_some_and(|t| regular_time.is_none_or(|r| t > r))
        })
        .max_by_key(|(_, time)| *time)
        .map(|(price, _)| price)
        .or(regular)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_price_deserialize() {
        let json = json!({
            "maxAge": 1,
            "regularMarketPrice": {"raw": 150.25, "fmt": "150.25"},
            "regularMarketChange": {"raw": 2.50, "fmt": "2.50"},
            "regularMarketChangePercent": {"raw": 0.0169, "fmt": "1.69%"},
            "regularMarketDayHigh": {"raw": 151.00, "fmt": "151.00"},
            "regularMarketDayLow": {"raw": 148.50, "fmt": "148.50"},
            "regularMarketVolume": {"raw": 50000000, "fmt": "50M"},
            "marketCap": {"raw": 2500000000000i64, "fmt": "2.5T"},
            "symbol": "AAPL",
            "shortName": "Apple Inc.",
            "longName": "Apple Inc.",
            "currency": "USD",
            "exchange": "NMS",
            "marketState": "REGULAR"
        });

        let price: Price = serde_json::from_value(json).unwrap();
        assert_eq!(
            price.regular_market_price.as_ref().and_then(|v| v.raw),
            Some(150.25)
        );
        assert_eq!(price.symbol, Some("AAPL".to_string()));
        assert_eq!(price.current_price(), Some(150.25));
        assert_eq!(price.day_change(), Some(2.50));
        assert!(price.is_market_open());
    }

    #[test]
    fn test_price_helpers() {
        use super::super::FormattedValue;

        let price = Price {
            regular_market_price: Some(FormattedValue::new(100.0)),
            regular_market_day_low: Some(FormattedValue::new(98.0)),
            regular_market_day_high: Some(FormattedValue::new(102.0)),
            market_state: Some(MarketState::Regular),
            post_market_price: Some(FormattedValue::new(101.0)),
            pre_market_price: Some(FormattedValue::new(99.0)),
            ..Default::default()
        };

        assert_eq!(price.day_range(), Some((98.0, 102.0)));
        assert_eq!(price.live_price(), Some(100.0));
        assert!(price.is_market_open());
    }

    #[test]
    fn test_live_price_post_market() {
        use super::super::FormattedValue;

        let price = Price {
            regular_market_price: Some(FormattedValue::new(100.0)),
            post_market_price: Some(FormattedValue::new(101.0)),
            market_state: Some(MarketState::Post),
            ..Default::default()
        };

        assert_eq!(price.live_price(), Some(101.0));
        assert!(price.is_post_market());
    }

    #[test]
    fn live_price_after_hours_keeps_a_later_regular_price() {
        use super::super::FormattedValue;

        let price = Price {
            regular_market_price: Some(FormattedValue::new(100.0)),
            regular_market_time: Some(1_784_232_000),
            pre_market_price: Some(FormattedValue::new(99.0)),
            pre_market_time: Some(1_784_203_200),
            market_state: Some(MarketState::PostPost),
            ..Default::default()
        };
        assert_eq!(price.live_price(), Some(100.0));
    }

    #[test]
    fn live_price_without_times_breaks_ties_by_session() {
        use super::super::FormattedValue;

        let price = |state| Price {
            post_market_price: Some(FormattedValue::new(101.0)),
            pre_market_price: Some(FormattedValue::new(99.0)),
            market_state: Some(state),
            ..Default::default()
        };
        assert_eq!(price(MarketState::PostPost).live_price(), Some(101.0));
        assert_eq!(price(MarketState::PrePre).live_price(), Some(99.0));
    }

    #[test]
    fn live_price_between_sessions_takes_the_later_extended_price() {
        use super::super::FormattedValue;

        let price = |state, post_time, pre_time| Price {
            regular_market_price: Some(FormattedValue::new(100.0)),
            post_market_price: Some(FormattedValue::new(101.0)),
            post_market_time: post_time,
            pre_market_price: Some(FormattedValue::new(99.0)),
            pre_market_time: pre_time,
            market_state: Some(state),
            ..Default::default()
        };

        assert_eq!(
            price(MarketState::PostPost, Some(200), Some(100)).live_price(),
            Some(101.0)
        );
        assert_eq!(
            price(MarketState::PrePre, Some(100), Some(200)).live_price(),
            Some(99.0)
        );
        assert_eq!(
            price(MarketState::PrePre, Some(100), None).live_price(),
            Some(101.0)
        );
        let regular_only = Price {
            regular_market_price: Some(FormattedValue::new(100.0)),
            market_state: Some(MarketState::PostPost),
            ..Default::default()
        };
        assert_eq!(regular_only.live_price(), Some(100.0));
    }

    #[test]
    fn test_into_raw() {
        use super::super::FormattedValue;

        let price = Price {
            regular_market_price: Some(FormattedValue::new(100.0)),
            market_state: Some(MarketState::Regular),
            ..Default::default()
        };

        let raw = price.into_raw();
        assert_eq!(raw.regular_market_price, Some(100.0));
        assert_eq!(raw.market_state, Some(MarketState::Regular));
    }

    #[test]
    fn with_percent_changes_scales_raw_and_keeps_fmt() {
        let price: Price = serde_json::from_value(json!({
            "regularMarketChangePercent": {"raw": 0.003916772, "fmt": "0.39%"},
            "postMarketChangePercent": {"raw": -0.0024843556, "fmt": "-0.25%"},
            "preMarketChangePercent": {}
        }))
        .unwrap();

        let price = price.with_percent_changes();
        let regular = price.regular_market_change_percent.unwrap();
        assert!((regular.raw.unwrap() - 0.3916772).abs() < 1e-9);
        assert_eq!(regular.fmt.as_deref(), Some("0.39%"));
        let post = price.post_market_change_percent.unwrap();
        assert!((post.raw.unwrap() + 0.24843556).abs() < 1e-9);
        assert_eq!(price.pre_market_change_percent.unwrap().raw, None);
    }
}
