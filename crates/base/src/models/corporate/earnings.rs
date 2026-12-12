//! Earnings Module
//!
//! Contains quarterly and annual earnings chart data.

use finance_query_derive::Init;
use std::fmt;

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize};

use crate::kit::common::percent::strip_percent;

/// Earnings data including charts and forecasts
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Earnings {
    /// Default methodology (e.g., "gaap")
    #[serde(default)]
    pub default_methodology: Option<String>,

    /// Earnings chart data
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub earnings_chart: Option<EarningsChart>,

    /// Financial chart data (revenue/earnings over time)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub financials_chart: Option<FinancialsChart>,
}

/// Earnings chart showing quarterly data
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EarningsChart {
    /// Quarterly earnings data
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub quarterly: Vec<QuarterlyEarnings>,

    /// Current quarter estimate
    #[serde(default)]
    pub current_quarter_estimate: Option<crate::models::quote::FormattedValue<f64>>,

    /// Current quarter estimate date
    #[serde(default)]
    #[cfg_attr(
        feature = "dataframe",
        dataframe(rename = "current_quarter_estimate_quarter")
    )]
    pub current_quarter_estimate_date: Option<String>,

    /// Current quarter estimate year
    #[serde(default)]
    pub current_quarter_estimate_year: Option<i32>,

    /// Current fiscal quarter
    #[serde(default)]
    pub current_fiscal_quarter: Option<String>,

    /// Current calendar quarter
    #[serde(default)]
    pub current_calendar_quarter: Option<String>,

    /// Upcoming earnings dates
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s", list))]
    pub earnings_date: Vec<crate::models::quote::FormattedValue<i64>>,

    /// Whether the earnings date is an estimate
    #[serde(default)]
    pub is_earnings_date_estimate: Option<bool>,
}

fn number_or_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    struct NumberOrString;

    impl<'de> Visitor<'de> for NumberOrString {
        type Value = Option<f64>;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a number or a numeric string")
        }

        fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E> {
            Ok(Some(v))
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
            Ok(Some(v as f64))
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
            Ok(Some(v as f64))
        }

        fn visit_str<E>(self, s: &str) -> Result<Self::Value, E> {
            Ok(strip_percent(s))
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_any(self)
        }
    }

    deserializer.deserialize_option(NumberOrString)
}

/// Quarterly earnings entry
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct QuarterlyEarnings {
    /// Date/quarter identifier
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(rename = "quarter"))]
    pub date: Option<String>,

    /// Actual EPS
    #[serde(default)]
    pub actual: Option<crate::models::quote::FormattedValue<f64>>,

    /// Estimated EPS
    #[serde(default)]
    pub estimate: Option<crate::models::quote::FormattedValue<f64>>,

    /// Difference between actual and estimate
    #[serde(default, deserialize_with = "number_or_string")]
    pub difference: Option<f64>,

    /// Surprise as a percent of the estimate (`7.11` is 7.11%)
    #[serde(default, deserialize_with = "number_or_string", alias = "surprisePct")]
    pub surprise_percent: Option<f64>,

    /// Calendar quarter
    #[serde(default)]
    pub calendar_quarter: Option<String>,

    /// Fiscal quarter
    #[serde(default)]
    pub fiscal_quarter: Option<String>,
}

/// Financial chart showing revenue and earnings over time
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FinancialsChart {
    /// Yearly financial data
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub yearly: Vec<YearlyFinancials>,

    /// Quarterly financial data
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub quarterly: Vec<QuarterlyFinancials>,
}

/// Yearly financial data entry
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct YearlyFinancials {
    /// Date
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(rename = "year"))]
    pub date: Option<i64>,

    /// Revenue
    #[serde(default)]
    pub revenue: Option<crate::models::quote::FormattedValue<i64>>,

    /// Earnings
    #[serde(default)]
    pub earnings: Option<crate::models::quote::FormattedValue<i64>>,
}

/// Quarterly financial data entry
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct QuarterlyFinancials {
    /// Date
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(rename = "quarter"))]
    pub date: Option<String>,

    /// Revenue
    #[serde(default)]
    pub revenue: Option<crate::models::quote::FormattedValue<i64>>,

    /// Earnings
    #[serde(default)]
    pub earnings: Option<crate::models::quote::FormattedValue<i64>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarterly_earnings_parse_difference_and_surprise_from_strings_and_numbers() {
        let from_strings: QuarterlyEarnings =
            serde_json::from_str(r#"{"difference": "0.12", "surprisePct": "7.11"}"#).unwrap();
        assert_eq!(from_strings.difference, Some(0.12));
        assert_eq!(from_strings.surprise_percent, Some(7.11));

        let from_numbers: QuarterlyEarnings =
            serde_json::from_str(r#"{"difference": -0.5, "surprisePct": -3.1}"#).unwrap();
        assert_eq!(from_numbers.difference, Some(-0.5));
        assert_eq!(from_numbers.surprise_percent, Some(-3.1));

        let missing: QuarterlyEarnings = serde_json::from_str(r#"{"surprisePct": ""}"#).unwrap();
        assert_eq!(missing.difference, None);
        assert_eq!(missing.surprise_percent, None);
    }
}
