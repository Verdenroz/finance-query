//! Company press-release model.
//!
//! Served through the [`Capability::CORPORATE`](finance_query_types::Capability::CORPORATE)
//! route; FMP is currently the only provider. Distinct from
//! [`News`](super::news::News): these are the company's own releases, not
//! press coverage.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A company press release.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct PressRelease {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Publication instant, Unix epoch seconds.
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub published_at: Option<i64>,
    /// Release title.
    pub title: Option<String>,
    /// Full release text.
    pub text: Option<String>,
}
