use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use crate::models::quote::FormattedValue;

/// Fund performance data including returns, risk metrics, and historical performance
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FundPerformance {
    /// Maximum age of the data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Fund category name (e.g., "Large Blend")
    #[serde(default)]
    pub fund_category_name: Option<String>,

    /// Performance overview for this fund
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub performance_overview: Option<PerformanceOverview>,

    /// Performance overview for the fund's category average
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub performance_overview_cat: Option<PerformanceOverviewCat>,

    /// Trailing returns (market price)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub trailing_returns: Option<TrailingReturns>,

    /// Trailing returns (NAV - Net Asset Value)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub trailing_returns_nav: Option<TrailingReturnsNav>,

    /// Trailing returns for the fund's category average
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub trailing_returns_cat: Option<TrailingReturnsCat>,

    /// Annual total returns by year
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub annual_total_returns: Option<AnnualTotalReturns>,

    /// Quarterly returns
    #[serde(default)]
    pub past_quarterly_returns: Option<PastQuarterlyReturns>,

    /// Risk statistics (alpha, beta, sharpe ratio, etc.)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub risk_overview_statistics: Option<RiskOverviewStatistics>,

    /// Risk statistics for the fund's category average
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub risk_overview_statistics_cat: Option<RiskOverviewStatisticsCat>,
}

impl FundPerformance {
    /// Rescales the overview return percents from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_units(self) -> Self {
        Self {
            performance_overview: self.performance_overview.map(|o| PerformanceOverview {
                ytd_return_percent: o
                    .ytd_return_percent
                    .map(FormattedValue::fraction_to_percent),
                five_yr_avg_return_percent: o
                    .five_yr_avg_return_percent
                    .map(FormattedValue::fraction_to_percent),
                ..o
            }),
            performance_overview_cat: self.performance_overview_cat.map(|o| {
                PerformanceOverviewCat {
                    ytd_return_percent: o
                        .ytd_return_percent
                        .map(FormattedValue::fraction_to_percent),
                    five_yr_avg_return_percent: o
                        .five_yr_avg_return_percent
                        .map(FormattedValue::fraction_to_percent),
                    ..o
                }
            }),
            ..self
        }
    }
}

/// Performance overview with key return metrics
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PerformanceOverview {
    /// As of date (Unix timestamp)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(date = "s"))]
    pub as_of_date: Option<FormattedValue<i64>>,

    /// Year-to-date return, in percent
    #[serde(default, alias = "ytdReturnPct")]
    pub ytd_return_percent: Option<FormattedValue<f64>>,

    /// 5-year average return, in percent
    #[serde(default, alias = "fiveYrAvgReturnPct")]
    pub five_yr_avg_return_percent: Option<FormattedValue<f64>>,

    /// 1-year total return
    #[serde(default)]
    pub one_year_total_return: Option<FormattedValue<f64>>,

    /// 3-year total return
    #[serde(default)]
    pub three_year_total_return: Option<FormattedValue<f64>>,
}

/// Category average performance overview
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PerformanceOverviewCat {
    /// Year-to-date return, in percent (category average)
    #[serde(default, alias = "ytdReturnPct")]
    pub ytd_return_percent: Option<FormattedValue<f64>>,

    /// 5-year average return, in percent (category average)
    #[serde(default, alias = "fiveYrAvgReturnPct")]
    pub five_yr_avg_return_percent: Option<FormattedValue<f64>>,

    /// 1-year total return (category average)
    #[serde(default)]
    pub one_year_total_return: Option<FormattedValue<f64>>,

    /// 3-year total return (category average)
    #[serde(default)]
    pub three_year_total_return: Option<FormattedValue<f64>>,
}

/// Trailing returns at market price
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TrailingReturns {
    /// As of date (Unix timestamp)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(date = "s"))]
    pub as_of_date: Option<FormattedValue<i64>>,

    /// Year-to-date return
    #[serde(default)]
    pub ytd: Option<FormattedValue<f64>>,

    /// 1-month return
    #[serde(default)]
    pub one_month: Option<FormattedValue<f64>>,

    /// 3-month return
    #[serde(default)]
    pub three_month: Option<FormattedValue<f64>>,

    /// 1-year return
    #[serde(default)]
    pub one_year: Option<FormattedValue<f64>>,

    /// 3-year return
    #[serde(default)]
    pub three_year: Option<FormattedValue<f64>>,

    /// 5-year return
    #[serde(default)]
    pub five_year: Option<FormattedValue<f64>>,

    /// 10-year return
    #[serde(default)]
    pub ten_year: Option<FormattedValue<f64>>,

    /// Return during last bull market
    #[serde(default)]
    pub last_bull_mkt: Option<FormattedValue<f64>>,

    /// Return during last bear market
    #[serde(default)]
    pub last_bear_mkt: Option<FormattedValue<f64>>,
}

/// Trailing returns at NAV (Net Asset Value)
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TrailingReturnsNav {
    /// Year-to-date return
    #[serde(default)]
    pub ytd: Option<FormattedValue<f64>>,

    /// 1-month return
    #[serde(default)]
    pub one_month: Option<FormattedValue<f64>>,

    /// 3-month return
    #[serde(default)]
    pub three_month: Option<FormattedValue<f64>>,

    /// 1-year return
    #[serde(default)]
    pub one_year: Option<FormattedValue<f64>>,

    /// 3-year return
    #[serde(default)]
    pub three_year: Option<FormattedValue<f64>>,

    /// 5-year return
    #[serde(default)]
    pub five_year: Option<FormattedValue<f64>>,

    /// 10-year return
    #[serde(default)]
    pub ten_year: Option<FormattedValue<f64>>,
}

/// Category average trailing returns
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TrailingReturnsCat {
    /// Year-to-date return (category average)
    #[serde(default)]
    pub ytd: Option<FormattedValue<f64>>,

    /// 1-month return (category average)
    #[serde(default)]
    pub one_month: Option<FormattedValue<f64>>,

    /// 3-month return (category average)
    #[serde(default)]
    pub three_month: Option<FormattedValue<f64>>,

    /// 1-year return (category average)
    #[serde(default)]
    pub one_year: Option<FormattedValue<f64>>,

    /// 3-year return (category average)
    #[serde(default)]
    pub three_year: Option<FormattedValue<f64>>,

    /// 5-year return (category average)
    #[serde(default)]
    pub five_year: Option<FormattedValue<f64>>,

    /// 10-year return (category average)
    #[serde(default)]
    pub ten_year: Option<FormattedValue<f64>>,

    /// Return during last bull market (category average)
    #[serde(default)]
    pub last_bull_mkt: Option<FormattedValue<f64>>,

    /// Return during last bear market (category average)
    #[serde(default)]
    pub last_bear_mkt: Option<FormattedValue<f64>>,
}

/// Annual total returns by year
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AnnualTotalReturns {
    /// Annual returns for this fund
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub returns: Option<Vec<AnnualReturn>>,

    /// Annual returns for the category average
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub returns_cat: Option<Vec<AnnualReturn>>,
}

/// Single year's return data
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AnnualReturn {
    /// Year (e.g., "2024")
    #[serde(default)]
    pub year: Option<String>,

    /// Annual return value
    #[serde(default)]
    pub annual_value: Option<FormattedValue<f64>>,
}

/// Past quarterly returns
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PastQuarterlyReturns {
    /// Quarterly returns, one entry per year
    #[serde(default)]
    pub returns: Option<Vec<QuarterlyReturn>>,
}

/// One year's quarterly returns
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct QuarterlyReturn {
    /// Year (e.g., "2024")
    #[serde(default)]
    pub year: Option<String>,

    /// First-quarter return
    #[serde(default)]
    pub q1: Option<FormattedValue<f64>>,

    /// Second-quarter return
    #[serde(default)]
    pub q2: Option<FormattedValue<f64>>,

    /// Third-quarter return
    #[serde(default)]
    pub q3: Option<FormattedValue<f64>>,

    /// Fourth-quarter return
    #[serde(default)]
    pub q4: Option<FormattedValue<f64>>,
}

/// Risk overview statistics
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RiskOverviewStatistics {
    /// Risk statistics for various time periods
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub risk_statistics: Option<Vec<RiskStatistic>>,
}

/// Category average risk overview statistics
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RiskOverviewStatisticsCat {
    /// Category average risk statistics
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub risk_statistics_cat: Option<Vec<RiskStatistic>>,
}

/// Risk statistics for a specific time period
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RiskStatistic {
    /// Time period (e.g., "3y", "5y", "10y")
    #[serde(default)]
    pub year: Option<String>,

    /// Alpha - excess return relative to benchmark
    #[serde(default)]
    pub alpha: Option<FormattedValue<f64>>,

    /// Beta - volatility relative to benchmark
    #[serde(default)]
    pub beta: Option<FormattedValue<f64>>,

    /// Mean annual return
    #[serde(default)]
    pub mean_annual_return: Option<FormattedValue<f64>>,

    /// R-squared - correlation with benchmark (0-100)
    #[serde(default)]
    pub r_squared: Option<FormattedValue<f64>>,

    /// Standard deviation (volatility)
    #[serde(default)]
    pub std_dev: Option<FormattedValue<f64>>,

    /// Sharpe ratio - risk-adjusted return
    #[serde(default)]
    pub sharpe_ratio: Option<FormattedValue<f64>>,

    /// Treynor ratio - return per unit of systematic risk
    #[serde(default)]
    pub treynor_ratio: Option<FormattedValue<f64>>,
}
