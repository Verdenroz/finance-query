//! ETF profile and holdings models.
//!
//! Served through the [`Capability::FUNDAMENTALS`](finance_query_types::Capability::FUNDAMENTALS)
//! route. Alpha Vantage, FMP, and Yahoo all implement it; coverage is ragged
//! (Alpha Vantage serves fuller profile-level fields, FMP additionally serves
//! sector/country breakdowns, Yahoo serves fee/holdings/sector data but no
//! country breakdown or inception date) so gaps default rather than
//! widening per-provider.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Profile and composition of an exchange-traded fund.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct EtfProfile {
    /// Fund ticker symbol.
    pub symbol: Option<String>,
    /// Fund name.
    pub name: Option<String>,
    /// Asset type as reported by the provider.
    pub asset_type: Option<String>,
    /// Total net assets.
    pub net_assets: Option<f64>,
    /// Net expense ratio, as a fraction (0.0003 = 3 bps).
    pub net_expense_ratio: Option<f64>,
    /// Annual portfolio turnover, as a fraction.
    pub portfolio_turnover: Option<f64>,
    /// Dividend yield as the provider reports it, as a fraction. Yahoo's is the
    /// forward yield.
    pub dividend_yield: Option<f64>,
    /// Inception date (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub inception_date: Option<NaiveDate>,
    /// Portfolio holdings, heaviest first.
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub holdings: Vec<EtfHolding>,
    /// Portfolio weight by sector.
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub sector_weightings: Vec<EtfSectorWeighting>,
    /// Portfolio weight by country.
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub country_weightings: Vec<EtfCountryWeighting>,
}

/// One position inside an ETF's portfolio.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct EtfHolding {
    /// Ticker symbol of the held security.
    pub symbol: Option<String>,
    /// Security description.
    pub description: Option<String>,
    /// Portfolio weight, as a fraction of net assets.
    pub weight: Option<f64>,
}

/// One sector's weight inside an ETF's portfolio.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct EtfSectorWeighting {
    /// Sector name.
    pub sector: Option<String>,
    /// Portfolio weight, as a fraction of net assets.
    pub weight: Option<f64>,
}

/// One country's weight inside an ETF's portfolio.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct EtfCountryWeighting {
    /// Country name.
    pub country: Option<String>,
    /// Portfolio weight, as a fraction of net assets.
    pub weight: Option<f64>,
}
