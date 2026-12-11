//! Pages of custom screener results.

use super::categories::EquitySector;
use super::fields::{EquityField, ScreenerField};
use super::query::ScreenerQuery;
use crate::models::discovery::screeners::ScreenerQuote;
use crate::models::quote::FormattedValue;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One screener match: the quote plus the columns the query asked for.
///
/// Serializes as `{"quote": {...}, "values": {"returnOnEquity": {"raw": 21.4, "fmt": "21.40%"}}}`.
/// Percent columns are percent points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase", bound(serialize = "", deserialize = ""))]
#[non_exhaustive]
pub struct ScreenerRow<F: ScreenerField> {
    /// Quote fields every screener row carries.
    pub quote: ScreenerQuote,
    /// Requested columns by wire name; a column Yahoo had no value for is absent.
    #[serde(default)]
    pub values: BTreeMap<String, FormattedValue<f64>>,
    /// Categorical fields of the row by wire name, such as `sector`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub categories: BTreeMap<String, String>,
    #[serde(skip)]
    marker: std::marker::PhantomData<F>,
}

impl<F: ScreenerField> ScreenerRow<F> {
    /// Raw value of a requested column, or `None` when the row has none.
    pub fn get(&self, field: F) -> Option<f64> {
        self.values.get(field.name()).and_then(|v| v.raw)
    }

    /// Display string of a requested column, such as `"21.40%"`.
    pub fn formatted(&self, field: F) -> Option<&str> {
        self.values.get(field.name()).and_then(|v| v.fmt.as_deref())
    }
}

impl ScreenerRow<EquityField> {
    /// Sector of the company, when Yahoo reported one.
    pub fn category(&self, _field: EquitySector) -> Option<&str> {
        self.categories.get("sector").map(String::as_str)
    }
}

/// One page of custom screener results.
///
/// Use [`ScreenerQuery::page_after`] to fetch the next page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase", bound(serialize = "", deserialize = ""))]
#[non_exhaustive]
pub struct CustomScreenerResults<F: ScreenerField> {
    /// Matches on this page.
    pub rows: Vec<ScreenerRow<F>>,
    /// Matches across all pages.
    pub total: u64,
    /// Index of the first row of this page.
    pub offset: u32,
    /// Records on this page, including skipped ones.
    pub size: u32,
    /// Records dropped because they carried no symbol.
    pub skipped: u32,
}

impl<F: ScreenerField> CustomScreenerResults<F> {
    /// Whether more matches follow this page.
    pub fn has_more(&self) -> bool {
        self.next_offset().is_some()
    }

    /// Offset of the next page, or `None` on the last page.
    pub fn next_offset(&self) -> Option<u32> {
        let next = self.offset.checked_add(self.size)?;
        (self.size > 0 && u64::from(next) < self.total).then_some(next)
    }
}

impl<F: ScreenerField> ScreenerQuery<F> {
    /// The query for the page after `results`, or `None` when it was the last.
    pub fn page_after(&self, results: &CustomScreenerResults<F>) -> Option<Self> {
        results
            .next_offset()
            .map(|offset| self.clone().offset(offset))
    }
}

#[cfg(feature = "dataframe")]
impl<F: ScreenerField> CustomScreenerResults<F> {
    /// Converts the rows to a polars DataFrame.
    ///
    /// One row per match with the quote columns, then one `f64` column per requested field.
    /// A requested field whose name matches a quote column is left to that column.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use ::polars::prelude::*;

        let quotes: Vec<ScreenerQuote> = self.rows.iter().map(|r| r.quote.clone()).collect();
        let mut df = ScreenerQuote::vec_to_dataframe(&quotes)?;
        for field in F::all() {
            let name = field.name();
            let present = self.rows.iter().any(|r| r.values.contains_key(name));
            if !present || df.get_column_names().iter().any(|c| c.as_str() == name) {
                continue;
            }
            let values: Vec<Option<f64>> = self.rows.iter().map(|r| r.get(*field)).collect();
            df.with_column(Column::from(Series::new(name.into(), values)))?;
        }
        Ok(df)
    }
}
