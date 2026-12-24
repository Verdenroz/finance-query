//! Earnings-surprise history.
//!
//! Served through the [`Capability::FUNDAMENTALS`](finance_query_types::Capability::FUNDAMENTALS)
//! route; FMP and Yahoo both implement it.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// One reported earnings result versus the analyst estimate.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct EarningsSurprise {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Last day of the fiscal quarter the result covers (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub period_end: Option<NaiveDate>,
    /// Day the result was announced (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub report_date: Option<NaiveDate>,
    /// Actual reported EPS.
    pub actual_eps: Option<f64>,
    /// Analyst-estimated EPS.
    pub estimated_eps: Option<f64>,
    /// `actual_eps - estimated_eps`.
    pub surprise: Option<f64>,
    /// Surprise as a percentage of the estimate, in percent points (`3.8` is 3.8%).
    pub surprise_percent: Option<f64>,
}

#[cfg(all(test, feature = "dataframe"))]
mod tests {
    use super::*;
    use polars::prelude::DataType;

    #[test]
    fn dataframe_columns_and_dtypes() {
        let surprise: EarningsSurprise = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL", "periodEnd": "2024-03-31", "reportDate": "2024-05-02",
            "actual_eps": 1.5, "estimated_eps": 1.4
        }))
        .unwrap();
        let df = EarningsSurprise::vec_to_dataframe(&[surprise]).unwrap();

        let names: Vec<_> = df
            .get_column_names()
            .iter()
            .map(|n| n.to_string())
            .collect();
        assert_eq!(
            names[..7],
            [
                "symbol",
                "period_end",
                "report_date",
                "actual_eps",
                "estimated_eps",
                "surprise",
                "surprise_percent"
            ]
        );
        assert_eq!(df.column("symbol").unwrap().dtype(), &DataType::String);
        assert_eq!(df.column("period_end").unwrap().dtype(), &DataType::Date);
        assert_eq!(df.column("report_date").unwrap().dtype(), &DataType::Date);
        assert_eq!(df.column("actual_eps").unwrap().dtype(), &DataType::Float64);
        assert_eq!(df.height(), 1);
    }
}
