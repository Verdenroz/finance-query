//! Net Share Purchase Activity Module
//!
//! Contains insider buying and selling activity data.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Net share purchase activity by insiders
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NetSharePurchaseActivity {
    /// Time period for this activity (e.g., "6m")
    #[serde(default)]
    pub period: Option<String>,

    /// Number of buy transactions
    #[serde(default)]
    pub buy_info_count: Option<crate::models::quote::FormattedValue<i64>>,

    /// Total shares bought
    #[serde(default)]
    pub buy_info_shares: Option<crate::models::quote::FormattedValue<i64>>,

    /// Buy amount as a percent of insider shares
    #[serde(default)]
    pub buy_percent_insider_shares: Option<crate::models::quote::FormattedValue<f64>>,

    /// Number of sell transactions
    #[serde(default)]
    pub sell_info_count: Option<crate::models::quote::FormattedValue<i64>>,

    /// Total shares sold
    #[serde(default)]
    pub sell_info_shares: Option<crate::models::quote::FormattedValue<i64>>,

    /// Sell amount as a percent of insider shares
    #[serde(default)]
    pub sell_percent_insider_shares: Option<crate::models::quote::FormattedValue<f64>>,

    /// Total transaction count (buys plus sells)
    #[serde(default)]
    pub net_info_count: Option<crate::models::quote::FormattedValue<i64>>,

    /// Net shares (bought - sold)
    #[serde(default)]
    pub net_info_shares: Option<crate::models::quote::FormattedValue<i64>>,

    /// Net amount as a percent of insider shares
    #[serde(default)]
    pub net_percent_insider_shares: Option<crate::models::quote::FormattedValue<f64>>,

    /// Total shares held by insiders
    #[serde(default)]
    pub total_insider_shares: Option<crate::models::quote::FormattedValue<i64>>,

    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,
}

impl NetSharePurchaseActivity {
    /// Rescales the insider share percents from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_units(self) -> Self {
        Self {
            buy_percent_insider_shares: self
                .buy_percent_insider_shares
                .map(crate::models::quote::FormattedValue::fraction_to_percent),
            sell_percent_insider_shares: self
                .sell_percent_insider_shares
                .map(crate::models::quote::FormattedValue::fraction_to_percent),
            net_percent_insider_shares: self
                .net_percent_insider_shares
                .map(crate::models::quote::FormattedValue::fraction_to_percent),
            ..self
        }
    }
}
