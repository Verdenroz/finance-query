//! Earnings Trend Module
//!
//! Contains earnings trend and analyst estimate data.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Earnings trend and estimates
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EarningsTrend {
    /// Default methodology (e.g., "gaap")
    #[serde(default)]
    pub default_methodology: Option<String>,

    /// Maximum age of this data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// List of trend periods
    #[serde(default)]
    pub trend: Vec<EarningsTrendPeriod>,
}

/// Earnings trend for a specific period
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EarningsTrendPeriod {
    /// Period relative to the current fiscal period (e.g., "0q", "+1q", "0y", "+1y")
    #[serde(default)]
    pub period: Option<String>,

    /// End date for this period
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub end_date: Option<NaiveDate>,

    /// Expected earnings growth over the period, as a fraction (0.05 = 5%)
    #[serde(default)]
    pub growth: Option<crate::models::quote::FormattedValue<f64>>,

    /// Earnings estimates
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub earnings_estimate: Option<EarningsEstimate>,

    /// Revenue estimates
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub revenue_estimate: Option<RevenueEstimate>,

    /// EPS trend over time
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub eps_trend: Option<EpsTrend>,

    /// EPS revisions
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub eps_revisions: Option<EpsRevisions>,
}

/// Earnings estimate data
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EarningsEstimate {
    /// Average estimate
    #[serde(default)]
    pub avg: Option<crate::models::quote::FormattedValue<f64>>,

    /// Low estimate
    #[serde(default)]
    pub low: Option<crate::models::quote::FormattedValue<f64>>,

    /// High estimate
    #[serde(default)]
    pub high: Option<crate::models::quote::FormattedValue<f64>>,

    /// Year-ago EPS
    #[serde(default)]
    pub year_ago_eps: Option<crate::models::quote::FormattedValue<f64>>,

    /// Number of analysts providing estimates
    #[serde(default)]
    pub number_of_analysts: Option<crate::models::quote::FormattedValue<i64>>,

    /// Expected growth rate
    #[serde(default)]
    pub growth: Option<crate::models::quote::FormattedValue<f64>>,

    /// Currency for earnings
    #[serde(default)]
    pub earnings_currency: Option<String>,
}

/// Revenue estimate data
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RevenueEstimate {
    /// Average estimate
    #[serde(default)]
    pub avg: Option<crate::models::quote::FormattedValue<i64>>,

    /// Low estimate
    #[serde(default)]
    pub low: Option<crate::models::quote::FormattedValue<i64>>,

    /// High estimate
    #[serde(default)]
    pub high: Option<crate::models::quote::FormattedValue<i64>>,

    /// Number of analysts providing estimates
    #[serde(default)]
    pub number_of_analysts: Option<crate::models::quote::FormattedValue<i64>>,

    /// Year-ago revenue
    #[serde(default)]
    pub year_ago_revenue: Option<crate::models::quote::FormattedValue<i64>>,

    /// Expected growth rate
    #[serde(default)]
    pub growth: Option<crate::models::quote::FormattedValue<f64>>,
}

/// EPS trend over time
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EpsTrend {
    /// Current EPS
    #[serde(default)]
    pub current: Option<crate::models::quote::FormattedValue<f64>>,

    /// EPS 7 days ago
    #[serde(default)]
    #[serde(rename = "7daysAgo")]
    pub seven_days_ago: Option<crate::models::quote::FormattedValue<f64>>,

    /// EPS 30 days ago
    #[serde(default)]
    #[serde(rename = "30daysAgo")]
    pub thirty_days_ago: Option<crate::models::quote::FormattedValue<f64>>,

    /// EPS 60 days ago
    #[serde(default)]
    #[serde(rename = "60daysAgo")]
    pub sixty_days_ago: Option<crate::models::quote::FormattedValue<f64>>,

    /// EPS 90 days ago
    #[serde(default)]
    #[serde(rename = "90daysAgo")]
    pub ninety_days_ago: Option<crate::models::quote::FormattedValue<f64>>,
}

/// EPS revision data
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EpsRevisions {
    /// Number of upward revisions in last 7 days
    #[serde(default)]
    #[serde(alias = "upLast7days")]
    pub up_last_7d: Option<crate::models::quote::FormattedValue<i64>>,

    /// Number of upward revisions in last 30 days
    #[serde(default)]
    #[serde(alias = "upLast30days")]
    pub up_last_30d: Option<crate::models::quote::FormattedValue<i64>>,

    /// Number of downward revisions in last 7 days
    #[serde(default)]
    #[serde(alias = "downLast7Days")]
    pub down_last_7d: Option<crate::models::quote::FormattedValue<i64>>,

    /// Number of downward revisions in last 30 days
    #[serde(default)]
    #[serde(alias = "downLast30days")]
    pub down_last_30d: Option<crate::models::quote::FormattedValue<i64>>,

    /// Number of downward revisions in last 90 days
    #[serde(default)]
    #[serde(alias = "downLast90days")]
    pub down_last_90d: Option<crate::models::quote::FormattedValue<i64>>,

    /// Currency for EPS revisions
    #[serde(default)]
    pub eps_revisions_currency: Option<String>,
}

#[cfg(feature = "dataframe")]
rows_to_dataframe!(EarningsTrend, trend, EarningsTrendPeriod);
