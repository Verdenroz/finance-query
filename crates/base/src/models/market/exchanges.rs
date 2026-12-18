//! Exchange models for Yahoo Finance supported exchanges.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Information about a supported exchange.
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct Exchange {
    /// Country or region where the exchange operates.
    pub country: String,
    /// Name of the market or index.
    pub market: String,
    /// Symbol suffix used for this exchange (e.g., ".L" for London), or
    /// `None` when its symbols take no suffix.
    pub suffix: Option<String>,
    /// Data delay (e.g., "Real-time", "15 min", "20 min").
    pub delay: String,
    /// Data provider (e.g., "ICE Data Services").
    pub data_provider: String,
}
