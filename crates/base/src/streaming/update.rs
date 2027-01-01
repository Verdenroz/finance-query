//! Provider-neutral stream update types

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

pub use crate::models::quote::QuoteType;

/// Option type enumeration
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OptionType {
    /// The right to buy the underlying.
    Call,
    /// The right to sell the underlying.
    Put,
}

impl std::fmt::Display for OptionType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Call => "CALL",
            Self::Put => "PUT",
        })
    }
}

finance_query_types::impl_frame_enum!(OptionType {
    Call => "call",
    Put => "put",
});

/// Market hours type enumeration
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[non_exhaustive]
pub enum MarketHoursType {
    /// Before the regular session opens.
    PreMarket,
    /// The regular trading session.
    RegularMarket,
    /// After the regular session closes.
    PostMarket,
    /// Extended-hours trading outside the regular session.
    ExtendedHoursMarket,
}

impl std::fmt::Display for MarketHoursType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PreMarket => "PRE_MARKET",
            Self::RegularMarket => "REGULAR_MARKET",
            Self::PostMarket => "POST_MARKET",
            Self::ExtendedHoursMarket => "EXTENDED_HOURS_MARKET",
        })
    }
}

finance_query_types::impl_frame_enum!(MarketHoursType {
    PreMarket => "pre_market",
    RegularMarket => "regular_market",
    PostMarket => "post_market",
    ExtendedHoursMarket => "extended_hours_market",
});

/// Real-time price update from a price stream.
///
/// Enum fields serialize to readable strings like `"EQUITY"` or
/// `"CRYPTOCURRENCY"`. A field the stream's provider does not supply is `None`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PriceUpdate {
    /// Ticker symbol (e.g., "AAPL", "NVDA").
    pub symbol: String,
    /// Last traded price, absent when the tick carries none. On a Massive stream a symbol that has
    /// not traded yet takes the midpoint of each two-sided quote instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    /// Milliseconds since the Unix epoch, absent when not provided.
    #[cfg_attr(
        feature = "dataframe",
        dataframe(datetime = "ms", rename = "timestamp")
    )]
    pub timestamp_ms: Option<i64>,
    /// Currency code (e.g., "USD"), absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// Exchange code (e.g., "NMS", "NYQ"), absent when not provided. On a Massive stream it is
    /// Massive's numeric exchange id as a string (e.g., "4").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<String>,
    /// Asset type of the instrument.
    pub quote_type: QuoteType,
    /// Trading session the update belongs to, absent when the feed does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_hours: Option<MarketHoursType>,
    /// Percent change from the previous close, absent when not provided. Massive price streams
    /// never set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_percent: Option<f64>,
    /// Day's trading volume, absent when not provided. Massive price streams never set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_volume: Option<f64>,
    /// Day's high price, absent when not provided. On a Massive forex stream it is the highest
    /// aggregate high since the stream last connected, so a reconnect resets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_high: Option<f64>,
    /// Day's low price, absent when not provided. On a Massive forex stream it is the lowest
    /// aggregate low since the stream last connected, so a reconnect resets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_low: Option<f64>,
    /// Price change from the previous close, absent when not provided. Massive price streams
    /// never set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<f64>,
    /// Short name or description, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    /// Expiry date (serialized as UTC-midnight Unix seconds), absent when not provided.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::kit::common::dates::epoch_day_opt"
    )]
    pub expiration: Option<NaiveDate>,
    /// Opening price, absent when not provided. Massive price streams never set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_price: Option<f64>,
    /// Previous close price, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_close: Option<f64>,
    /// Option strike price, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<f64>,
    /// Underlying symbol of an option or derivative, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying_symbol: Option<String>,
    /// Option open interest. A zero on the wire is `Some(0.0)` on an option tick and `None` on any other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_interest: Option<f64>,
    /// Call or put, present only on option ticks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_type: Option<OptionType>,
    /// Whether the option is a mini contract, present only on option ticks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mini_option: Option<bool>,
    /// Size of the last trade, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_size: Option<f64>,
    /// Bid price, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bid: Option<f64>,
    /// Bid size, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bid_size: Option<f64>,
    /// Ask price, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask: Option<f64>,
    /// Ask size, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask_size: Option<f64>,
    /// Decimal places the price is quoted to, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_hint: Option<u8>,
    /// 24-hour traded volume in the quote currency (`currency`), `None` when the provider
    /// reports only base-asset volume. A zero on the wire is `Some(0.0)` on a crypto tick and
    /// `None` on any other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_24h: Option<f64>,
    /// Volume across all currencies. A zero on the wire is `Some(0.0)` on a crypto tick and `None` on any other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_all_currencies: Option<f64>,
    /// Base currency of a forex or crypto pair, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_currency: Option<String>,
    /// Venue of the last crypto trade, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_market: Option<String>,
    /// Circulating supply, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circulating_supply: Option<f64>,
    /// Market capitalization, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_cap: Option<f64>,
}
