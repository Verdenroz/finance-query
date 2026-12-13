//! Sectioned filing text and risk-factor models.
//!
//! Served through the [`Capability::FILINGS`](finance_query_types::Capability::FILINGS)
//! route by EDGAR (best-effort HTML section extraction, keyless) or Massive.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Which filing form to fetch sectioned text for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum FilingSectionForm {
    /// Annual report (10-K) sections.
    TenK,
    /// Current report (8-K) text.
    EightK,
}

/// One section of an SEC filing's text.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct FilingSection {
    /// Section key/name (e.g. `"risk_factors"`, `"mdna"`).
    pub section: Option<String>,
    /// Section text content.
    pub content: Option<String>,
}

/// A risk factor extracted from SEC filings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct RiskFactor {
    /// Risk factor title.
    pub title: Option<String>,
    /// Risk factor text.
    pub text: Option<String>,
    /// Risk category.
    pub category: Option<String>,
    /// Date of the filing the factor was extracted from (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub filing_date: Option<NaiveDate>,
}
