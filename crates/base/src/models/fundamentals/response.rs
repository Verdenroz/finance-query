//! Financial Statement Response Models
//!
//! Flattened, user-friendly financial statement response.

use crate::constants::{Frequency, StatementType};
use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A flattened, user-friendly financial statement
///
/// Metric names are canonical: the same, with the same signs, whichever provider served the
/// data. They are Yahoo's field names in snake_case (`total_revenue`, `net_income`,
/// `diluted_eps`, `operating_cash_flow`); the rules live in `providers::statement_metrics`.
///
/// [`to_dataframe`](Self::to_dataframe) and [`to_wide_dataframe`](Self::to_wide_dataframe) use
/// the `statement` keys verbatim: canonical for a fetched statement, while a hand-built or
/// deserialized one keeps whatever keys it holds.
/// ```json
/// {
///   "symbol": "AAPL",
///   "statementType": "income",
///   "frequency": "annual",
///   "statement": {
///     "total_revenue": { "2024-09-30": 391035000000, "2023-09-30": 383285000000 },
///     "net_income": { "2024-09-30": 100913000000, "2023-09-30": 96995000000 }
///   }
/// }
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FinancialStatement {
    /// Stock symbol
    pub symbol: String,

    /// Type of financial statement (income, balance, cashflow)
    pub statement_type: StatementType,

    /// Frequency (annual or quarterly)
    pub frequency: Frequency,

    /// Financial data: canonical metric name -> (date -> value)
    /// Example: { "total_revenue": { "2024-09-30": 391035000000 } }
    #[serde(deserialize_with = "crate::kit::common::dates::named_iso_date_keyed")]
    pub statement: BTreeMap<String, BTreeMap<NaiveDate, f64>>,

    /// Which provider supplied this data (None = Yahoo Finance default)
    pub provider_id: Option<finance_query_types::Provider>,
}

#[cfg(feature = "dataframe")]
impl FinancialStatement {
    /// Converts the statement to a long-format polars DataFrame, one row per metric and date.
    ///
    /// Columns are `symbol` and `metric` (strings), `statement_type` and `frequency` (enums),
    /// `date` (Date) and `value` (f64). `metric` holds the statement's metric name
    /// (`total_revenue`). Rows are sorted by metric, then date.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use crate::__dataframe::enum_column;
        use polars::prelude::*;

        let rows: Vec<(&str, &NaiveDate, f64)> = self
            .statement
            .iter()
            .flat_map(|(metric, by_date)| {
                by_date
                    .iter()
                    .map(move |(date, value)| (metric.as_str(), date, *value))
            })
            .collect();

        let height = rows.len();
        DataFrame::new(
            height,
            vec![
                Series::new("symbol".into(), vec![self.symbol.as_str(); height]).into(),
                enum_column(
                    "statement_type".into(),
                    std::iter::repeat_n(Some(&self.statement_type), height),
                )?,
                enum_column(
                    "frequency".into(),
                    std::iter::repeat_n(Some(&self.frequency), height),
                )?,
                Series::new(
                    "metric".into(),
                    rows.iter().map(|r| r.0).collect::<Vec<_>>(),
                )
                .into(),
                crate::__dataframe::naive_date("date".into(), rows.iter().map(|r| Some(r.1))),
                Series::new("value".into(), rows.iter().map(|r| r.2).collect::<Vec<_>>()).into(),
            ],
        )
    }

    /// Converts the statement to a wide-format polars DataFrame, one row per date.
    ///
    /// The first column is `date` (Date), followed by one nullable f64 column per metric,
    /// named as in [`to_dataframe`](Self::to_dataframe)'s `metric` column. Dates are sorted
    /// ascending and metric columns by name. A metric with no value on a date is null. Errors
    /// when a metric is named `date`.
    pub fn to_wide_dataframe(
        &self,
    ) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use polars::prelude::*;

        let mut dates: Vec<&NaiveDate> = self
            .statement
            .values()
            .flat_map(|by_date| by_date.keys())
            .collect();
        dates.sort();
        dates.dedup();

        let mut columns: Vec<Column> = vec![crate::__dataframe::naive_date(
            "date".into(),
            dates.iter().map(|d| Some(*d)),
        )];
        for (metric, by_date) in &self.statement {
            let values: Vec<Option<f64>> = dates.iter().map(|d| by_date.get(*d).copied()).collect();
            columns.push(Series::new(metric.as_str().into(), values).into());
        }
        DataFrame::new(dates.len(), columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_keys_serialize_as_iso_strings() {
        let day = NaiveDate::from_ymd_opt(2024, 9, 30).unwrap();
        let statement = FinancialStatement {
            symbol: "AAPL".into(),
            statement: BTreeMap::from([("total_revenue".into(), BTreeMap::from([(day, 391.0)]))]),
            ..Default::default()
        };
        let json = serde_json::to_value(&statement).unwrap();
        assert_eq!(json["statement"]["total_revenue"]["2024-09-30"], 391.0);
        assert_eq!(json["statementType"], "income");
        assert_eq!(json["frequency"], "annual");
        let back: FinancialStatement = serde_json::from_value(json).unwrap();
        assert_eq!(back, statement);
    }

    #[cfg(feature = "dataframe")]
    mod dataframe {
        use super::*;
        use polars::prelude::DataType;

        fn statement() -> FinancialStatement {
            serde_json::from_value(serde_json::json!({
                "symbol": "AAPL",
                "statementType": "income",
                "frequency": "annual",
                "statement": {
                    "total_revenue": {"2024-09-30": 391.0, "2023-09-30": 383.0},
                    "net_income": {"2024-09-30": 100.0}
                },
                "providerId": null
            }))
            .unwrap()
        }

        fn strings(df: &polars::prelude::DataFrame, name: &str) -> Vec<String> {
            df.column(name)
                .unwrap()
                .str()
                .unwrap()
                .iter()
                .map(Option::unwrap)
                .map(String::from)
                .collect()
        }

        fn dates(df: &polars::prelude::DataFrame) -> Vec<String> {
            df.column("date")
                .unwrap()
                .date()
                .unwrap()
                .as_date_iter()
                .map(|d| d.unwrap().to_string())
                .collect()
        }

        fn with_metrics(metrics: &[&str]) -> FinancialStatement {
            let by_metric = metrics
                .iter()
                .map(|m| {
                    (
                        m.to_string(),
                        BTreeMap::from([(NaiveDate::from_ymd_opt(2024, 9, 30).unwrap(), 1.0)]),
                    )
                })
                .collect();
            FinancialStatement {
                statement: by_metric,
                ..statement()
            }
        }

        #[test]
        fn long_format_sorted_by_metric_then_date() {
            let df = statement().to_dataframe().unwrap();

            let names: Vec<_> = df
                .get_column_names()
                .iter()
                .map(|n| n.to_string())
                .collect();
            assert_eq!(
                names,
                [
                    "symbol",
                    "statement_type",
                    "frequency",
                    "metric",
                    "date",
                    "value"
                ]
            );
            assert_eq!(df.column("value").unwrap().dtype(), &DataType::Float64);
            assert_eq!(df.column("metric").unwrap().dtype(), &DataType::String);
            assert_eq!(df.column("date").unwrap().dtype(), &DataType::Date);
            assert_eq!(
                strings(&df, "metric"),
                ["net_income", "total_revenue", "total_revenue"]
            );
            assert_eq!(dates(&df), ["2024-09-30", "2023-09-30", "2024-09-30"]);
            assert_eq!(strings(&df, "symbol"), ["AAPL"; 3]);
        }

        #[test]
        fn wide_format_has_sorted_dates_and_null_gaps() {
            let df = statement().to_wide_dataframe().unwrap();

            let names: Vec<_> = df
                .get_column_names()
                .iter()
                .map(|n| n.to_string())
                .collect();
            assert_eq!(names, ["date", "net_income", "total_revenue"]);
            assert_eq!(df.column("date").unwrap().dtype(), &DataType::Date);
            assert_eq!(df.column("net_income").unwrap().dtype(), &DataType::Float64);
            assert_eq!(dates(&df), ["2023-09-30", "2024-09-30"]);
            let net_income = df.column("net_income").unwrap().f64().unwrap();
            assert_eq!(net_income.get(0), None);
            assert_eq!(net_income.get(1), Some(100.0));
        }

        #[test]
        fn metric_named_date_errors() {
            assert!(with_metrics(&["date"]).to_wide_dataframe().is_err());
        }
    }
}
