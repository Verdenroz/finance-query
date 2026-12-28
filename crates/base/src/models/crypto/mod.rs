//! Cryptocurrency data models.
//!
//! Canonical public types for cryptocurrency quotes from multiple providers.

/// DeFi protocol and chain models. DefiLlama.
pub mod defi;

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A provider-agnostic cryptocurrency quote.
///
/// Obtain via `Providers::crypto` then
/// `.quote()`. Supported providers:
/// Alpha Vantage, Binance, CoinGecko, FMP, Kraken, Massive.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct CryptoQuote {
    /// Coin identifier the quote was requested with (e.g., `"bitcoin"`,
    /// `"BTC"`). CoinGecko accepts only its own coin IDs.
    pub id: String,
    /// Base ticker in uppercase (e.g., `"BTC"`, `"ETH"`), without the quote
    /// currency
    pub symbol: String,
    /// Full coin name (e.g., `"Bitcoin"`), or `None` when the provider
    /// publishes no name for the coin
    pub name: Option<String>,
    /// Current price in the requested currency
    pub price: Option<f64>,
    /// Market capitalisation
    pub market_cap: Option<f64>,
    /// Traded volume in the quote currency. Trailing 24 hours from Binance,
    /// CoinGecko and Kraken; the current UTC day from Massive, and as its
    /// quote endpoint reports it from FMP. `None` when the provider reports
    /// only base-asset volume.
    pub volume_24h: Option<f64>,
    /// Absolute price change. Binance and CoinGecko measure it over the
    /// trailing 24 hours, Kraken from the 00:00 UTC open, Massive against the
    /// previous day's close, Alpha Vantage from the previous daily close to
    /// the latest, and FMP as its quote endpoint reports it.
    pub change: Option<f64>,
    /// Price change in percent points, over the same window as `change`
    pub change_percent: Option<f64>,
    /// Highest price. Trailing 24 hours from Binance, CoinGecko and Kraken;
    /// the latest daily range from Massive, Alpha Vantage and FMP.
    pub high_24h: Option<f64>,
    /// Lowest price, over the same window as `high_24h`
    pub low_24h: Option<f64>,
    /// Circulating supply
    pub circulating_supply: Option<f64>,
}

/// A cryptocurrency quote from CoinGecko.
///
/// Obtain via `coingecko::coins` or `coingecko::coin`.
#[cfg(feature = "coingecko")]
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct CoinQuote {
    /// CoinGecko coin ID (e.g., `"bitcoin"`, `"ethereum"`)
    pub id: String,
    /// Ticker symbol in uppercase (e.g., `"BTC"`, `"ETH"`)
    pub symbol: String,
    /// Full coin name (e.g., `"Bitcoin"`)
    pub name: String,
    /// Current price in the requested currency
    pub price: Option<f64>,
    /// Market capitalisation
    pub market_cap: Option<f64>,
    /// 24-hour price change percentage
    pub change_percent_24h: Option<f64>,
    /// 24-hour trading volume, in the requested quote currency
    pub volume_24h: Option<f64>,
    /// Circulating supply
    pub circulating_supply: Option<f64>,
    /// URL to the coin's logo image
    pub image: Option<String>,
    /// Market cap rank (1 = highest market cap)
    pub market_cap_rank: Option<u32>,
}

/// A coin trending in the last 24h, from CoinGecko's `/search/trending`.
///
/// Obtain via `Market::crypto_trending`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct TrendingCoin {
    /// CoinGecko coin ID (e.g., `"bitcoin"`)
    pub id: Option<String>,
    /// Ticker symbol in uppercase (e.g., `"BTC"`)
    pub symbol: Option<String>,
    /// Full coin name (e.g., `"Bitcoin"`)
    pub name: Option<String>,
    /// Market cap rank (1 = highest market cap)
    pub market_cap_rank: Option<u32>,
    /// Price denominated in BTC
    pub price_btc: Option<f64>,
    /// Trending rank (0 = most trending)
    pub score: Option<u32>,
}

/// Aggregate global cryptocurrency market statistics, from CoinGecko's `/global`.
///
/// Obtain via `Market::crypto_global`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct GlobalCryptoStats {
    /// Number of active cryptocurrencies tracked
    pub active_cryptocurrencies: Option<u32>,
    /// Number of markets tracked
    pub markets: Option<u32>,
    /// Total market capitalisation in USD across all tracked coins
    pub total_market_cap_usd: Option<f64>,
    /// Total 24-hour trading volume in USD across all tracked coins
    pub total_volume_usd: Option<f64>,
    /// Bitcoin's percentage of total market cap
    pub btc_dominance: Option<f64>,
    /// Ethereum's percentage of total market cap
    pub eth_dominance: Option<f64>,
    /// 24-hour percentage change in total market cap (USD)
    pub market_cap_change_percent_24h_usd: Option<f64>,
}

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;
