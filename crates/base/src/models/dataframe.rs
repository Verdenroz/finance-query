use crate::__dataframe::{EpochUnit, epoch_date, stack_rows, str_date};
use crate::ToDataFrame;
use crate::constants::StatementType;
use crate::providers::statement_metrics::canonicalize;
use chrono::DateTime;
use finance_query_types::Provider;
use polars::prelude::{DataFrame, PolarsResult};

macro_rules! delegate_to_inherent {
    ($($ty:ty),* $(,)?) => {
        $(
            impl ToDataFrame for $ty {
                fn to_dataframe(&self) -> PolarsResult<DataFrame> {
                    <$ty>::to_dataframe(self)
                }
            }
        )*
    };
}

macro_rules! delegate_rows_to_inherent {
    ($($ty:ty),* $(,)?) => {
        $(
            impl ToDataFrame for $ty {
                fn to_dataframe(&self) -> PolarsResult<DataFrame> {
                    <$ty>::to_dataframe(self)
                }

                fn vec_to_dataframe(items: &[Self]) -> PolarsResult<DataFrame> {
                    <$ty>::vec_to_dataframe(items)
                }
            }
        )*
    };
}

macro_rules! delegate_wrapped_rows {
    ($($ty:ty => $row:ty),* $(,)?) => {
        $(
            impl ToDataFrame for $ty {
                fn to_dataframe(&self) -> PolarsResult<DataFrame> {
                    <$ty>::to_dataframe(self)
                }

                fn vec_to_dataframe(items: &[Self]) -> PolarsResult<DataFrame> {
                    stack_rows(<$row>::vec_to_dataframe(&[]), items, Self::to_dataframe)
                }

                fn vec_to_nested_dataframe(items: &[Self]) -> PolarsResult<DataFrame> {
                    stack_rows(
                        <$row as ToDataFrame>::vec_to_nested_dataframe(&[]),
                        items,
                        <Self as ToDataFrame>::to_nested_dataframe,
                    )
                }
            }
        )*
    };
}

/// `(period, metric, value)` for every numeric field of untyped Yahoo statement entries.
///
/// The period comes from `period_key` (a `{raw}` object, a number or a numeric
/// string); fields that are neither a number nor a `{raw}` number are skipped.
fn entry_values<'a>(
    entries: &'a [serde_json::Value],
    period_key: &'a str,
) -> impl Iterator<Item = (Option<i64>, &'a str, f64)> + 'a {
    use serde_json::Value;

    fn number(value: &Value) -> Option<&serde_json::Number> {
        match value {
            Value::Number(n) => Some(n),
            Value::Object(o) => o.get("raw").and_then(Value::as_number),
            _ => None,
        }
    }

    entries
        .iter()
        .filter_map(Value::as_object)
        .flat_map(move |entry| {
            let period = entry.get(period_key).and_then(|value| match value {
                Value::String(s) => s.parse().ok(),
                other => {
                    number(other).and_then(|n| n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)))
                }
            });
            entry
                .iter()
                .filter(move |(key, _)| *key != period_key && *key != "maxAge")
                .filter_map(move |(key, value)| {
                    let value = number(value).and_then(serde_json::Number::as_f64)?;
                    Some((period, key.as_str(), value))
                })
        })
}

/// Long-format frame of untyped entries: one row per numeric field.
///
/// With `epoch` set, the period is an epoch timestamp in that unit and its column is a `Date`.
fn metric_rows(
    entries: &[serde_json::Value],
    period_key: &str,
    period_column: &str,
    epoch: Option<EpochUnit>,
) -> PolarsResult<DataFrame> {
    use polars::prelude::{NamedFrom, Series};

    let (mut periods, mut metrics, mut values) = (Vec::new(), Vec::new(), Vec::new());
    for (period, metric, value) in entry_values(entries, period_key) {
        periods.push(period);
        metrics.push(metric);
        values.push(value);
    }
    let periods = match epoch {
        Some(unit) => epoch_date(period_column.to_string(), unit, false, periods.into_iter()),
        None => Series::new(period_column.into(), periods).into(),
    };

    DataFrame::new(
        values.len(),
        vec![
            periods,
            Series::new("metric".into(), metrics).into(),
            Series::new("value".into(), values).into(),
        ],
    )
}

/// Long-format frame of Yahoo statement entries in the shape of `FinancialStatement`:
/// `date`, canonical `metric` and `value`, sorted by metric then date.
///
/// Entries without a period date are dropped.
fn statement_rows(
    entries: &[serde_json::Value],
    statement_type: StatementType,
) -> PolarsResult<DataFrame> {
    use polars::prelude::{NamedFrom, Series};
    use std::collections::BTreeMap;

    let mut metrics: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for (period, metric, value) in entry_values(entries, "endDate") {
        let Some(date) = period.and_then(|secs| DateTime::from_timestamp(secs, 0)) else {
            continue;
        };
        metrics
            .entry(metric.to_string())
            .or_default()
            .insert(date.date_naive().to_string(), value);
    }
    let metrics = canonicalize(Provider::Yahoo, statement_type, metrics);

    let rows: Vec<(&str, &str, f64)> = metrics
        .iter()
        .flat_map(|(metric, by_date)| {
            by_date
                .iter()
                .map(move |(date, value)| (date.as_str(), metric.as_str(), *value))
        })
        .collect();
    DataFrame::new(
        rows.len(),
        vec![
            str_date("date".to_string(), rows.iter().map(|row| Some(row.0))),
            Series::new(
                "metric".into(),
                rows.iter().map(|row| row.1).collect::<Vec<_>>(),
            )
            .into(),
            Series::new(
                "value".into(),
                rows.iter().map(|row| row.2).collect::<Vec<_>>(),
            )
            .into(),
        ],
    )
}

macro_rules! impl_statement_rows {
    ($($ty:ty => $field:ident, $statement_type:expr),* $(,)?) => {
        $(
            impl $ty {
                /// Converts the entries to a long-format polars DataFrame, one row per numeric field.
                ///
                /// Columns match `FinancialStatement`: `date` (Date, the period end), `metric`
                /// (the canonical snake_case name, `total_revenue`) and `value` (f64, the `raw`
                /// of `{raw, fmt}` fields). Rows are sorted by metric, then date. An empty or
                /// missing list yields a zero-row frame with the same columns.
                pub fn to_dataframe(&self) -> PolarsResult<DataFrame> {
                    statement_rows(self.$field.as_deref().unwrap_or_default(), $statement_type)
                }
            }

            impl ToDataFrame for $ty {
                fn to_dataframe(&self) -> PolarsResult<DataFrame> {
                    <$ty>::to_dataframe(self)
                }

                fn vec_to_dataframe(items: &[Self]) -> PolarsResult<DataFrame> {
                    stack_rows(statement_rows(&[], $statement_type), items, Self::to_dataframe)
                }
            }
        )*
    };
}

impl_statement_rows!(
    crate::models::fundamentals::BalanceSheetHistory => balance_sheet_statements, StatementType::Balance,
    crate::models::fundamentals::BalanceSheetHistoryQuarterly => balance_sheet_statements, StatementType::Balance,
    crate::models::fundamentals::CashflowStatementHistory => cashflow_statements, StatementType::CashFlow,
    crate::models::fundamentals::CashflowStatementHistoryQuarterly => cashflow_statements, StatementType::CashFlow,
    crate::models::fundamentals::IncomeStatementHistory => income_statement_history, StatementType::Income,
    crate::models::fundamentals::IncomeStatementHistoryQuarterly => income_statement_history, StatementType::Income,
);

macro_rules! impl_metric_rows {
    ($($ty:ty => $field:ident, $key:literal, $column:literal, $epoch:expr),* $(,)?) => {
        $(
            impl $ty {
                /// Converts the entries to a long-format polars DataFrame, one row per numeric field.
                ///
                /// Columns are the entry's period (an i64 year), `metric` (the Yahoo field name)
                /// and `value` (f64, the `raw` of `{raw, fmt}` fields).
                /// An empty or missing list yields a zero-row frame with the same columns.
                pub fn to_dataframe(&self) -> PolarsResult<DataFrame> {
                    metric_rows(self.$field.as_deref().unwrap_or_default(), $key, $column, $epoch)
                }
            }

            impl ToDataFrame for $ty {
                fn to_dataframe(&self) -> PolarsResult<DataFrame> {
                    <$ty>::to_dataframe(self)
                }

                fn vec_to_dataframe(items: &[Self]) -> PolarsResult<DataFrame> {
                    stack_rows(metric_rows(&[], $key, $column, $epoch), items, Self::to_dataframe)
                }
            }
        )*
    };
}

impl_metric_rows!(
    crate::models::corporate::fund_performance::PastQuarterlyReturns => returns, "year", "year", None,
);

delegate_rows_to_inherent!(
    crate::CalendarEvent,
    crate::MarketCalendarEntry,
    crate::EdgarSearchHit,
);

delegate_to_inherent!(
    crate::Chart,
    crate::CompanyFacts,
    crate::Contracts,
    crate::EconomicSeries,
    crate::EdgarFilingIndex,
    crate::FactConcept,
    crate::FactsByTaxonomy,
    crate::FinancialStatement,
    crate::GroupedBars,
    crate::LookupResults,
    crate::MarketHours,
    crate::Options,
    crate::ProviderFilings,
    crate::Recommendation,
    crate::ScreenerResults,
);

delegate_wrapped_rows!(
    crate::EdgarFilingRecent => crate::EdgarFiling,
    crate::EdgarSearchHitsContainer => crate::EdgarSearchHit,
    crate::EdgarSearchResults => crate::EdgarSearchHit,
    crate::ResearchReports => crate::ResearchReport,
    crate::SearchQuotes => crate::SearchQuote,
);

#[cfg(feature = "cftc")]
delegate_to_inherent!(crate::models::futures::cot::CommitmentsOfTraders);

#[cfg(feature = "fred")]
delegate_to_inherent!(crate::models::economic::MacroSeries);

#[cfg(test)]
mod tests {
    use polars::prelude::{DataFrame, DataType};

    use crate::{Candle, Dividend, News, Provider};

    fn provider_dtype() -> DataType {
        crate::__dataframe::enum_dtype::<Provider>().unwrap()
    }

    fn schema(df: &DataFrame) -> Vec<(String, DataType)> {
        df.schema()
            .iter()
            .map(|(name, dtype)| (name.to_string(), dtype.clone()))
            .collect()
    }

    fn columns(expected: &[(&str, DataType)]) -> Vec<(String, DataType)> {
        expected
            .iter()
            .map(|(name, dtype)| (name.to_string(), dtype.clone()))
            .collect()
    }

    #[test]
    fn candle_frame_adds_provider_id_after_existing_columns() {
        let candle = Candle::__new(0, 0.0, 0.0, 0.0, 0.0, 0.0, None, Some(Provider::Yahoo));
        let df = candle.to_dataframe().unwrap();
        assert_eq!(
            schema(&df),
            columns(&[
                ("timestamp", crate::__dataframe::datetime_dtype()),
                ("open", DataType::Float64),
                ("high", DataType::Float64),
                ("low", DataType::Float64),
                ("close", DataType::Float64),
                ("volume", DataType::Float64),
                ("adj_close", DataType::Float64),
                ("provider_id", provider_dtype()),
            ])
        );
        assert_eq!(
            df.column("provider_id")
                .unwrap()
                .cat32()
                .unwrap()
                .iter_str()
                .next(),
            Some(Some("yahoo"))
        );
    }

    #[test]
    fn custom_provider_ids_stay_in_the_frame() {
        let candles = [
            Candle::__new(0, 0.0, 0.0, 0.0, 0.0, 0.0, None, Some(Provider::Yahoo)),
            Candle::__new(
                1,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                None,
                Some(Provider::custom("acme")),
            ),
        ];
        let df = Candle::vec_to_dataframe(&candles).unwrap();
        let ids: Vec<_> = df
            .column("provider_id")
            .unwrap()
            .cat32()
            .unwrap()
            .iter_str()
            .collect();
        assert_eq!(ids, [Some("yahoo"), Some("acme")]);
    }

    #[test]
    fn vec_and_slice_convert_with_method_syntax() {
        use crate::prelude::*;

        let candles: Vec<Candle> = (0..3)
            .map(|i| Candle::__new(i, 1.0, 2.0, 0.5, 1.5, 10.0, None, None))
            .collect();
        let expected = Candle::vec_to_dataframe(&candles).unwrap();
        let from_vec = candles.to_dataframe().unwrap();
        let from_slice = candles[..2].to_dataframe().unwrap();
        assert_eq!(schema(&from_vec), schema(&expected));
        assert_eq!(from_vec.height(), 3);
        assert_eq!(from_slice.height(), 2);
    }

    #[test]
    fn empty_vec_keeps_the_row_schema() {
        use crate::prelude::*;

        let empty: Vec<Candle> = Vec::new();
        let df = empty.to_dataframe().unwrap();
        assert_eq!(df.height(), 0);
        assert_eq!(schema(&df), schema(&Candle::vec_to_dataframe(&[]).unwrap()));
    }

    #[test]
    fn statement_entries_convert_to_canonical_metric_rows() {
        use crate::models::fundamentals::IncomeStatementHistory;

        let history: IncomeStatementHistory = serde_json::from_value(serde_json::json!({
            "maxAge": 1,
            "incomeStatementHistory": [
                {"maxAge": 1, "endDate": {"raw": 1759017600, "fmt": "x"},
                 "totalRevenue": {"raw": 5.0, "fmt": "5"}, "incomeBeforeTax": 2, "label": "skip"},
                {"endDate": {"raw": 1727654400}, "totalRevenue": {"raw": 4.0}},
                {"totalRevenue": {"raw": 6.0}}
            ]
        }))
        .unwrap();
        let df = history.to_dataframe().unwrap();
        assert_eq!(
            schema(&df),
            columns(&[
                ("date", DataType::Date),
                ("metric", DataType::String),
                ("value", DataType::Float64),
            ])
        );
        let metrics = df.column("metric").unwrap().str().unwrap();
        assert_eq!(metrics.get(0), Some("pretax_income"));
        assert_eq!(metrics.get(1), Some("total_revenue"));
        assert_eq!(metrics.get(2), Some("total_revenue"));
        assert_eq!(df.height(), 3);
        let days = df.column("date").unwrap().date().unwrap();
        assert_eq!(days.phys.get(1), Some(19_996));
        assert_eq!(days.phys.get(2), Some(20_359));

        let empty: IncomeStatementHistory = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(schema(&empty.to_dataframe().unwrap()), schema(&df));
        assert_eq!(
            <IncomeStatementHistory as crate::ToDataFrame>::vec_to_dataframe(&[history])
                .unwrap()
                .height(),
            3
        );
    }

    #[test]
    fn past_quarterly_returns_use_the_year_as_period() {
        use crate::models::corporate::fund_performance::PastQuarterlyReturns;

        let returns: PastQuarterlyReturns = serde_json::from_value(serde_json::json!({
            "returns": [{"year": "2024", "q1": {"raw": 0.1, "fmt": "10%"}, "q2": {"raw": 0.2}}]
        }))
        .unwrap();
        let df = returns.to_dataframe().unwrap();
        assert_eq!(
            schema(&df),
            columns(&[
                ("year", DataType::Int64),
                ("metric", DataType::String),
                ("value", DataType::Float64),
            ])
        );
        assert_eq!(df.height(), 2);
        assert_eq!(df.column("year").unwrap().i64().unwrap().get(0), Some(2024));
    }

    #[test]
    fn candle_timestamp_is_epoch_seconds_as_microseconds() {
        let candle = Candle::__new(1_794_603_601, 0.0, 0.0, 0.0, 0.0, 0.0, None, None);
        let df = candle.to_dataframe().unwrap();
        assert_eq!(
            crate::models::dataframe_test_util::micros(&df, "timestamp"),
            Some(1_794_603_601_000_000)
        );
    }

    #[test]
    fn dividend_frame_adds_provider_id() {
        let dividend: Dividend =
            serde_json::from_value(serde_json::json!({"timestamp": 1, "amount": 0.25})).unwrap();
        let df = Dividend::vec_to_dataframe(&[dividend]).unwrap();
        assert_eq!(
            schema(&df),
            columns(&[
                ("timestamp", crate::__dataframe::datetime_dtype()),
                ("amount", DataType::Float64),
                ("provider_id", provider_dtype()),
            ])
        );
        assert_eq!(df.column("provider_id").unwrap().null_count(), 1);
    }

    #[test]
    fn news_frame_adds_provider_id() {
        let news = News::new(
            "title".into(),
            "link".into(),
            "source".into(),
            "img".into(),
            "time".into(),
        );
        let df = news.to_dataframe().unwrap();
        assert_eq!(
            schema(&df)[..7],
            columns(&[
                ("title", DataType::String),
                ("link", DataType::String),
                ("source", DataType::String),
                ("img", DataType::String),
                ("time", DataType::String),
                ("published_at", crate::__dataframe::datetime_dtype()),
                ("provider_id", provider_dtype()),
            ])
        );
    }

    #[test]
    fn news_frames_flatten_sentiment() {
        let sentiment = columns(&[
            (
                "sentiment_label",
                crate::__dataframe::enum_dtype::<crate::SentimentLabel>().unwrap(),
            ),
            ("sentiment_score", DataType::Float64),
            ("sentiment_confidence", DataType::Float64),
        ]);
        let news = News::new(
            "title".into(),
            "link".into(),
            "source".into(),
            "img".into(),
            "time".into(),
        );
        assert_eq!(schema(&news.to_dataframe().unwrap())[7..], sentiment);

        let search = crate::SearchNews::vec_to_dataframe(&[]).unwrap();
        let search = schema(&search);
        assert_eq!(search[search.len() - 4..search.len() - 1], sentiment);
        assert_eq!(
            search[search.len() - 1],
            (
                "related_tickers".into(),
                DataType::List(Box::new(DataType::String))
            )
        );
    }

    #[test]
    fn default_vec_to_dataframe_skips_items_without_columns() {
        let concepts: Vec<crate::FactConcept> = serde_json::from_value(serde_json::json!([
            {"label": "Revenue", "units": {"USD": [{"end": "2024-12-31", "val": 1.0}]}},
            {"label": "Unitless"},
        ]))
        .unwrap();
        let df = <crate::FactConcept as crate::ToDataFrame>::vec_to_dataframe(&concepts).unwrap();
        assert_eq!(df.height(), 1);
        let unitless =
            <crate::FactConcept as crate::ToDataFrame>::vec_to_dataframe(&concepts[1..]).unwrap();
        assert_eq!(unitless.height(), 0);
        assert_eq!(schema(&unitless), schema(&df));
    }

    #[test]
    fn calendar_rows_keep_schema_through_the_trait() {
        let events = <crate::CalendarEvent as crate::ToDataFrame>::vec_to_dataframe(&[]).unwrap();
        assert_eq!(
            schema(&events),
            schema(&crate::CalendarEvent::vec_to_dataframe(&[]).unwrap())
        );
        assert!(events.width() > 0);
        let entries =
            <crate::MarketCalendarEntry as crate::ToDataFrame>::vec_to_dataframe(&[]).unwrap();
        assert!(entries.width() > 0);
    }

    #[test]
    fn row_wrappers_convert_through_the_trait() {
        fn frame<T: crate::ToDataFrame>(value: &T) -> DataFrame {
            value.to_dataframe().unwrap()
        }
        let history: crate::quote::EarningsHistory =
            serde_json::from_value(serde_json::json!({"history": []})).unwrap();
        assert_eq!(
            schema(&frame(&history)),
            schema(&history.to_dataframe().unwrap())
        );
    }
}
