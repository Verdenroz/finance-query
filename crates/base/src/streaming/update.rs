//! Provider-neutral stream update types

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Quote type enumeration
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[allow(missing_docs)]
#[non_exhaustive]
pub enum QuoteType {
    #[default]
    None,
    AltSymbol,
    Heartbeat,
    Equity,
    Index,
    MutualFund,
    MoneyMarket,
    Option,
    Currency,
    Warrant,
    Bond,
    Future,
    Etf,
    Commodity,
    EcnQuote,
    Cryptocurrency,
    Indicator,
    Industry,
}

impl From<i32> for QuoteType {
    fn from(value: i32) -> Self {
        match value {
            0 => QuoteType::None,
            5 => QuoteType::AltSymbol,
            7 => QuoteType::Heartbeat,
            8 => QuoteType::Equity,
            9 => QuoteType::Index,
            11 => QuoteType::MutualFund,
            12 => QuoteType::MoneyMarket,
            13 => QuoteType::Option,
            14 => QuoteType::Currency,
            15 => QuoteType::Warrant,
            17 => QuoteType::Bond,
            18 => QuoteType::Future,
            20 => QuoteType::Etf,
            23 => QuoteType::Commodity,
            28 => QuoteType::EcnQuote,
            41 => QuoteType::Cryptocurrency,
            42 => QuoteType::Indicator,
            1000 => QuoteType::Industry,
            _ => QuoteType::None,
        }
    }
}

impl std::fmt::Display for QuoteType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "NONE",
            Self::AltSymbol => "ALT_SYMBOL",
            Self::Heartbeat => "HEARTBEAT",
            Self::Equity => "EQUITY",
            Self::Index => "INDEX",
            Self::MutualFund => "MUTUAL_FUND",
            Self::MoneyMarket => "MONEY_MARKET",
            Self::Option => "OPTION",
            Self::Currency => "CURRENCY",
            Self::Warrant => "WARRANT",
            Self::Bond => "BOND",
            Self::Future => "FUTURE",
            Self::Etf => "ETF",
            Self::Commodity => "COMMODITY",
            Self::EcnQuote => "ECN_QUOTE",
            Self::Cryptocurrency => "CRYPTOCURRENCY",
            Self::Indicator => "INDICATOR",
            Self::Industry => "INDUSTRY",
        })
    }
}

finance_query_types::impl_frame_enum!(QuoteType {
    None => "none",
    AltSymbol => "alt_symbol",
    Heartbeat => "heartbeat",
    Equity => "equity",
    Index => "index",
    MutualFund => "mutual_fund",
    MoneyMarket => "money_market",
    Option => "option",
    Currency => "currency",
    Warrant => "warrant",
    Bond => "bond",
    Future => "future",
    Etf => "etf",
    Commodity => "commodity",
    EcnQuote => "ecn_quote",
    Cryptocurrency => "cryptocurrency",
    Indicator => "indicator",
    Industry => "industry",
});

/// Option type enumeration
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[allow(missing_docs)]
pub enum OptionType {
    #[default]
    Call,
    Put,
}

impl From<i32> for OptionType {
    fn from(value: i32) -> Self {
        match value {
            0 => OptionType::Call,
            1 => OptionType::Put,
            _ => OptionType::Call,
        }
    }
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
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[allow(missing_docs)]
#[non_exhaustive]
pub enum MarketHoursType {
    #[default]
    PreMarket,
    RegularMarket,
    PostMarket,
    ExtendedHoursMarket,
}

impl From<i32> for MarketHoursType {
    fn from(value: i32) -> Self {
        match value {
            0 => MarketHoursType::PreMarket,
            1 => MarketHoursType::RegularMarket,
            2 => MarketHoursType::PostMarket,
            3 => MarketHoursType::ExtendedHoursMarket,
            _ => MarketHoursType::PreMarket,
        }
    }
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

/// Real-time price update from Yahoo Finance WebSocket.
///
/// This is the user-facing struct with properly typed enum fields
/// that serialize to readable strings like `"EQUITY"` or `"CRYPTOCURRENCY"`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PriceUpdate {
    /// Ticker symbol (e.g., "AAPL", "NVDA").
    pub symbol: String,
    /// Current price.
    pub price: f64,
    /// Milliseconds since the Unix epoch, absent when not provided.
    #[cfg_attr(
        feature = "dataframe",
        dataframe(datetime = "ms", rename = "timestamp")
    )]
    pub timestamp_ms: Option<i64>,
    /// Currency code (e.g., "USD"), absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// Exchange code (e.g., "NMS", "NYQ"), absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<String>,
    /// Asset type of the instrument.
    pub quote_type: QuoteType,
    /// Trading session the update belongs to.
    pub market_hours: MarketHoursType,
    /// Percent change from the previous close.
    pub change_percent: f64,
    /// Day's trading volume.
    pub day_volume: f64,
    /// Day's high price.
    pub day_high: f64,
    /// Day's low price.
    pub day_low: f64,
    /// Price change from the previous close.
    pub change: f64,
    /// Short name or description, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    /// Expiry as Unix seconds, absent when not provided.
    #[cfg_attr(
        feature = "dataframe",
        dataframe(date = "s", only_if = "is_option_tick")
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expiration: Option<i64>,
    /// Opening price.
    pub open_price: f64,
    /// Previous close price.
    pub previous_close: f64,
    /// Option strike price, absent when not provided.
    #[cfg_attr(feature = "dataframe", dataframe(only_if = "is_option_tick"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike_price: Option<f64>,
    /// Underlying symbol of an option or derivative, absent when not provided.
    #[cfg_attr(feature = "dataframe", dataframe(only_if = "is_option_tick"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying_symbol: Option<String>,
    /// Option open interest. A zero on the wire is `Some(0.0)` on an option tick and `None` on any other.
    #[cfg_attr(feature = "dataframe", dataframe(only_if = "is_option_tick"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_interest: Option<f64>,
    /// Call or put, meaningful on option ticks.
    #[cfg_attr(feature = "dataframe", dataframe(only_if = "is_option_tick"))]
    pub option_type: OptionType,
    /// Whether the option is a mini contract.
    pub mini_option: bool,
    /// Size of the last trade.
    pub last_size: f64,
    /// Bid price.
    pub bid: f64,
    /// Bid size.
    pub bid_size: f64,
    /// Ask price.
    pub ask: f64,
    /// Ask size.
    pub ask_size: f64,
    /// Decimal places Yahoo quotes the price to.
    pub price_hint: u8,
    /// 24-hour volume, meaningful on crypto ticks.
    #[cfg_attr(feature = "dataframe", dataframe(only_if = "is_crypto_tick"))]
    pub vol_24hr: f64,
    /// Volume across all currencies, meaningful on crypto ticks.
    #[cfg_attr(feature = "dataframe", dataframe(only_if = "is_crypto_tick"))]
    pub vol_all_currencies: f64,
    /// Base currency of a forex or crypto pair, absent when not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_currency: Option<String>,
    /// Venue of the last crypto trade, absent when not provided.
    #[cfg_attr(feature = "dataframe", dataframe(only_if = "is_crypto_tick"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_market: Option<String>,
    /// Circulating supply, meaningful on crypto ticks.
    #[cfg_attr(feature = "dataframe", dataframe(unset, only_if = "is_crypto_tick"))]
    pub circulating_supply: f64,
    /// Market capitalization, meaningful on crypto ticks.
    #[cfg_attr(feature = "dataframe", dataframe(unset, only_if = "is_crypto_tick"))]
    pub market_cap: f64,
}

impl PriceUpdate {
    pub(crate) fn is_option_tick(&self) -> bool {
        self.quote_type == QuoteType::Option
    }

    #[cfg(feature = "dataframe")]
    fn is_crypto_tick(&self) -> bool {
        self.quote_type == QuoteType::Cryptocurrency
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quote_type_from_i32() {
        assert_eq!(QuoteType::from(8), QuoteType::Equity);
        assert_eq!(QuoteType::from(41), QuoteType::Cryptocurrency);
        assert_eq!(QuoteType::from(20), QuoteType::Etf);
        assert_eq!(QuoteType::from(999), QuoteType::None);
    }

    #[test]
    fn test_market_hours_from_i32() {
        assert_eq!(MarketHoursType::from(0), MarketHoursType::PreMarket);
        assert_eq!(MarketHoursType::from(1), MarketHoursType::RegularMarket);
        assert_eq!(MarketHoursType::from(2), MarketHoursType::PostMarket);
    }
}
