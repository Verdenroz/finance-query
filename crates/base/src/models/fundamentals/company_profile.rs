//! Company profile model.
//!
//! Served through the [`Capability::FUNDAMENTALS`](finance_query_types::Capability::FUNDAMENTALS)
//! route through Yahoo, Alpha Vantage, or FMP. Scoped to identity
//! and classification fields. Valuation ratios and earnings figures live in
//! [`KeyMetricsTtm`](super::KeyMetricsTtm), [`RatingConsensus`](super::RatingConsensus),
//! and [`EarningsSurprise`](super::EarningsSurprise) instead of being duplicated here.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A company's identity and classification profile.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct CompanyProfile {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Company name.
    pub name: Option<String>,
    /// Business description.
    pub description: Option<String>,
    /// Asset type as reported by the provider (e.g. `"Common Stock"`).
    pub asset_type: Option<String>,
    /// Listing exchange.
    pub exchange: Option<String>,
    /// Trading currency.
    pub currency: Option<String>,
    /// Country of incorporation or primary listing.
    pub country: Option<String>,
    /// GICS sector.
    pub sector: Option<String>,
    /// GICS industry.
    pub industry: Option<String>,
    /// Market capitalization.
    pub market_capitalization: Option<f64>,
    /// Provider-reported ISIN, preserving its exact text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isin: Option<String>,
    /// Provider-reported CUSIP, when supplied by this provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cusip: Option<String>,
    /// Provider-reported current trading status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// Whether the provider classifies this instrument as an ETF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_etf: Option<bool>,
    /// Whether the provider classifies this instrument as an ADR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_adr: Option<bool>,
    /// Whether the provider classifies this instrument as a fund.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_fund: Option<bool>,
    /// SEC Central Index Key, when the provider reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cik: Option<u64>,
    /// Provider-reported IPO date, in YYYY-MM-DD format.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::kit::common::dates::lenient_date"
    )]
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub ipo_date: Option<NaiveDate>,
    /// Provider that supplied this profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<crate::Provider>,
}
