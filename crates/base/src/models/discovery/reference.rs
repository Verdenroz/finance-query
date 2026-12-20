//! Provider-routed symbol reference models.
//!
//! Returned by the [`Capability::DISCOVERY`](finance_query_types::Capability::DISCOVERY)
//! route via `Providers::discovery`. These are
//! provider-neutral shapes, unlike [`SearchResults`](crate::SearchResults),
//! which mirrors Yahoo's response for the `finance::search` shortcut.

use chrono::NaiveDate;
use finance_query_derive::Init;
use finance_query_types::constants::sectors::Sector;
use serde::{Deserialize, Serialize};

/// A symbol matched by a search or listing query.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct SymbolMatch {
    /// Ticker symbol, uppercased.
    pub symbol: String,
    /// Provider-native identifier, when the provider uses one distinct from
    /// the ticker, e.g. the CoinGecko coin id (`"bitcoin"`), which is what
    /// `Providers::crypto` accepts. `None` for
    /// providers whose ticker *is* the identifier.
    pub id: Option<String>,
    /// Security or company name.
    pub name: Option<String>,
    /// Listing exchange, as reported by the provider.
    pub exchange: Option<String>,
    /// Asset type (e.g. `"CS"` for common stock, `"ETF"`).
    pub asset_type: Option<String>,
    /// Quote currency.
    pub currency: Option<String>,
    /// Whether the symbol is currently active/tradable.
    pub active: Option<bool>,
    /// Rank within the provider's universe by market cap (1 = largest).
    pub market_cap_rank: Option<u32>,
    /// Small logo/icon URL.
    pub thumbnail: Option<String>,
    /// Full-size logo URL.
    pub image: Option<String>,
    /// Provider-reported IPO date, when available.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::kit::common::dates::lenient_date"
    )]
    pub ipo_date: Option<NaiveDate>,
    /// Provider-reported delisting date, when available.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::kit::common::dates::lenient_date"
    )]
    pub delisted_date: Option<NaiveDate>,
}

/// Detailed reference data for a single symbol.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct SymbolDetails {
    /// Ticker symbol.
    pub symbol: String,
    /// Company name.
    pub name: Option<String>,
    /// Business description.
    pub description: Option<String>,
    /// Primary listing exchange.
    pub exchange: Option<String>,
    /// Asset type.
    pub asset_type: Option<String>,
    /// SEC Central Index Key, when the provider reports one.
    pub cik: Option<u64>,
    /// SIC classification code.
    pub sic_code: Option<String>,
    /// SIC classification description.
    pub sic_description: Option<String>,
    /// Company homepage.
    pub homepage_url: Option<String>,
    /// Total employees.
    pub employees: Option<u64>,
    /// Market capitalisation.
    pub market_cap: Option<f64>,
    /// Date the security was listed (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub list_date: Option<NaiveDate>,
    /// Shares outstanding, weighted across share classes.
    pub shares_outstanding: Option<i64>,
    /// Composite security identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composite_figi: Option<String>,
    /// Share-class identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_class_figi: Option<String>,
    /// Provider-reported listing status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// Provider-reported delisting instant, Unix epoch seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub delisted_at: Option<i64>,
    /// Provider that supplied these details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<crate::Provider>,
}

/// A tradable exchange.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct ExchangeInfo {
    /// Provider-assigned exchange ID.
    pub id: Option<i64>,
    /// Exchange name.
    pub name: Option<String>,
    /// ISO 10383 Market Identifier Code.
    pub mic: Option<String>,
    /// Operating MIC of the parent venue.
    pub operating_mic: Option<String>,
    /// Asset class traded (e.g. `"stocks"`, `"options"`).
    pub asset_class: Option<String>,
    /// Locale (e.g. `"us"`).
    pub locale: Option<String>,
    /// Venue type (e.g. `"exchange"`, `"TRF"`).
    pub exchange_type: Option<String>,
    /// Exchange homepage.
    pub url: Option<String>,
}

/// A symbol matched by a routed screen.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct ScreenMatch {
    /// Ticker symbol.
    pub symbol: String,
    /// Company name.
    pub name: Option<String>,
    /// Latest price.
    pub price: Option<f64>,
    /// Market capitalisation.
    pub market_cap: Option<f64>,
    /// GICS-style sector.
    pub sector: Option<String>,
    /// Industry classification.
    pub industry: Option<String>,
    /// Beta against the broad market.
    pub beta: Option<f64>,
    /// Trading volume.
    pub volume: Option<f64>,
    /// Listing exchange.
    pub exchange: Option<String>,
    /// Country of domicile.
    pub country: Option<String>,
    /// Whether the symbol is an ETF.
    pub is_etf: Option<bool>,
    /// Whether the symbol is actively trading.
    pub is_actively_trading: Option<bool>,
    /// Whether the symbol is a fund.
    pub is_fund: Option<bool>,
}

/// One page of a provider-routed screen.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ScreenResults {
    /// Matches on this page.
    pub rows: Vec<ScreenMatch>,
    /// Matches across all pages, when the provider reports them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// Index of the first row of this page.
    pub offset: u32,
}

/// Criteria for a provider-routed screen.
///
/// All fields are optional; unset filters are omitted from the request. Build
/// with [`ScreenCriteria::new`] and the chainable setters.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct ScreenCriteria {
    /// Minimum market capitalisation.
    market_cap_min: Option<f64>,
    /// Maximum market capitalisation.
    market_cap_max: Option<f64>,
    /// Minimum price.
    price_min: Option<f64>,
    /// Maximum price.
    price_max: Option<f64>,
    /// Minimum trading volume.
    volume_min: Option<f64>,
    /// Minimum beta.
    beta_min: Option<f64>,
    /// Maximum beta.
    beta_max: Option<f64>,
    /// Sector filter.
    sector: Option<Sector>,
    /// Industry name filter, in the routed provider's own spelling.
    industry: Option<String>,
    /// Exchange filter, in the routed provider's own code.
    exchange: Option<String>,
    /// Country filter.
    country: Option<String>,
    /// Restrict to actively trading symbols.
    actively_trading: Option<bool>,
    /// Maximum number of results.
    limit: Option<u32>,
    /// Restrict to ETFs or exclude them.
    is_etf: Option<bool>,
    /// Restrict to funds or exclude them.
    is_fund: Option<bool>,
}

impl ScreenCriteria {
    /// An empty filter set: matches the provider's default universe.
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict market capitalisation to `[min, max]`.
    pub fn market_cap(mut self, min: Option<f64>, max: Option<f64>) -> Self {
        self.market_cap_min = min;
        self.market_cap_max = max;
        self
    }

    /// Restrict price to `[min, max]`.
    pub fn price(mut self, min: Option<f64>, max: Option<f64>) -> Self {
        self.price_min = min;
        self.price_max = max;
        self
    }

    /// Restrict beta to `[min, max]`.
    pub fn beta(mut self, min: Option<f64>, max: Option<f64>) -> Self {
        self.beta_min = min;
        self.beta_max = max;
        self
    }

    /// Require at least `min` traded volume.
    pub fn volume_min(mut self, min: f64) -> Self {
        self.volume_min = Some(min);
        self
    }

    /// Restrict to a sector.
    pub fn sector(mut self, sector: Sector) -> Self {
        self.sector = Some(sector);
        self
    }

    /// Restrict to an industry.
    pub fn industry(mut self, industry: impl Into<String>) -> Self {
        self.industry = Some(industry.into());
        self
    }

    /// Restrict to an exchange.
    pub fn exchange(mut self, exchange: impl Into<String>) -> Self {
        self.exchange = Some(exchange.into());
        self
    }

    /// Restrict to a country of domicile.
    pub fn country(mut self, country: impl Into<String>) -> Self {
        self.country = Some(country.into());
        self
    }

    /// Restrict to symbols that are actively trading.
    pub fn actively_trading(mut self, actively_trading: bool) -> Self {
        self.actively_trading = Some(actively_trading);
        self
    }

    /// Restrict to ETFs, or exclude them.
    pub fn is_etf(mut self, is_etf: bool) -> Self {
        self.is_etf = Some(is_etf);
        self
    }

    /// Restrict to funds, or exclude them.
    pub fn is_fund(mut self, is_fund: bool) -> Self {
        self.is_fund = Some(is_fund);
        self
    }

    /// Cap the number of results returned.
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }
}

impl ScreenCriteria {
    /// Minimum market capitalisation.
    #[doc(hidden)]
    pub fn get_market_cap_min(&self) -> Option<f64> {
        self.market_cap_min
    }

    /// Maximum market capitalisation.
    #[doc(hidden)]
    pub fn get_market_cap_max(&self) -> Option<f64> {
        self.market_cap_max
    }

    /// Minimum price.
    #[doc(hidden)]
    pub fn get_price_min(&self) -> Option<f64> {
        self.price_min
    }

    /// Maximum price.
    #[doc(hidden)]
    pub fn get_price_max(&self) -> Option<f64> {
        self.price_max
    }

    /// Minimum trading volume.
    #[doc(hidden)]
    pub fn get_volume_min(&self) -> Option<f64> {
        self.volume_min
    }

    /// Minimum beta.
    #[doc(hidden)]
    pub fn get_beta_min(&self) -> Option<f64> {
        self.beta_min
    }

    /// Maximum beta.
    #[doc(hidden)]
    pub fn get_beta_max(&self) -> Option<f64> {
        self.beta_max
    }

    /// Sector filter.
    #[doc(hidden)]
    pub fn get_sector(&self) -> Option<Sector> {
        self.sector
    }

    /// Industry name filter, in the routed provider's own spelling.
    #[doc(hidden)]
    pub fn get_industry(&self) -> Option<&str> {
        self.industry.as_deref()
    }

    /// Exchange filter, in the routed provider's own code.
    #[doc(hidden)]
    pub fn get_exchange(&self) -> Option<&str> {
        self.exchange.as_deref()
    }

    /// Country filter.
    #[doc(hidden)]
    pub fn get_country(&self) -> Option<&str> {
        self.country.as_deref()
    }

    /// Restrict to actively trading symbols.
    #[doc(hidden)]
    pub fn get_actively_trading(&self) -> Option<bool> {
        self.actively_trading
    }

    /// Maximum number of results.
    #[doc(hidden)]
    pub fn get_limit(&self) -> Option<u32> {
        self.limit
    }

    /// Restrict to ETFs or exclude them.
    #[doc(hidden)]
    pub fn get_is_etf(&self) -> Option<bool> {
        self.is_etf
    }

    /// Restrict to funds or exclude them.
    #[doc(hidden)]
    pub fn get_is_fund(&self) -> Option<bool> {
        self.is_fund
    }
}
