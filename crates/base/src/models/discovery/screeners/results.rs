//! Pages of custom screener results.

use super::categories::{ScreenerCategoryField, parse_value};
use super::fields::ScreenerField;
use super::query::ScreenerQuery;
use super::quote::ScreenerQuote;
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
    quote: ScreenerQuote,
    #[serde(default)]
    values: BTreeMap<String, FormattedValue<f64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    categories: BTreeMap<String, String>,
    #[serde(skip)]
    marker: std::marker::PhantomData<F>,
}

impl<F: ScreenerField> ScreenerRow<F> {
    /// Quote fields every screener row carries.
    pub fn quote(&self) -> &ScreenerQuote {
        &self.quote
    }

    /// Requested columns by wire name; a column Yahoo had no value for is absent.
    pub fn values(&self) -> &BTreeMap<String, FormattedValue<f64>> {
        &self.values
    }

    /// Categorical fields of the row by wire name, such as `sector`.
    pub fn categories(&self) -> &BTreeMap<String, String> {
        &self.categories
    }

    /// Raw value of a requested column, or `None` when the row has none.
    pub fn get(&self, field: F) -> Option<f64> {
        self.values.get(field.name()).and_then(|v| v.raw)
    }

    /// Display string of a requested column, such as `"21.40%"`.
    pub fn formatted(&self, field: F) -> Option<&str> {
        self.values.get(field.name()).and_then(|v| v.fmt.as_deref())
    }

    /// Value of a categorical field, such as `row.category(EquitySector)`.
    ///
    /// `None` when Yahoo reported no value, or one this library has no variant for;
    /// [`category_str`](Self::category_str) returns the raw string.
    pub fn category<C: ScreenerCategoryField<Field = F>>(&self, field: C) -> Option<C::Value> {
        parse_value(self.category_str(field)?)
    }

    /// Raw string Yahoo reported for a categorical field.
    pub fn category_str<C: ScreenerCategoryField<Field = F>>(&self, _field: C) -> Option<&str> {
        self.categories.get(C::NAME).map(String::as_str)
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
    /// Matches across all pages, when Yahoo reports them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// Index of the first row of this page.
    pub offset: u32,
    /// Records the provider returned for this page: the decoded `rows` plus the `skipped` ones.
    ///
    /// The next page starts this many records after [`offset`](Self::offset).
    pub records: u32,
    /// Records dropped because they carried no symbol or failed to decode.
    pub skipped: u32,
}

impl<F: ScreenerField> CustomScreenerResults<F> {
    /// Whether more matches follow this page.
    pub fn has_more(&self) -> bool {
        self.next_offset().is_some()
    }

    /// Offset of the next page, or `None` on the last page.
    ///
    /// Without a `total`, every non-empty page is followed by another until one comes back empty.
    pub fn next_offset(&self) -> Option<u32> {
        let next = self.offset.checked_add(self.records)?;
        let more = self.total.is_none_or(|total| u64::from(next) < total);
        (self.records > 0 && more).then_some(next)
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
fn snake_case(name: &str) -> String {
    name.chars().fold(String::new(), |mut out, c| {
        if c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
        out
    })
}

#[cfg(feature = "dataframe")]
impl<F: ScreenerField> CustomScreenerResults<F> {
    /// Converts the rows to a polars DataFrame.
    ///
    /// One row per match with the quote columns, then one snake_case `f64` column per
    /// requested field and one `String` column per categorical field the rows carry. A requested
    /// field replaces a quote column of the same name, such as `market_cap`; a categorical
    /// column that matches one, such as `exchange`, is left to the quote column.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use ::polars::prelude::*;

        let quotes: Vec<ScreenerQuote> = self.rows.iter().map(|r| r.quote.clone()).collect();
        let mut df = ScreenerQuote::vec_to_dataframe(&quotes)?;
        for field in F::all() {
            let name = field.name();
            if self.rows.iter().any(|r| r.values.contains_key(name)) {
                let values: Vec<Option<f64>> = self.rows.iter().map(|r| r.get(*field)).collect();
                df.with_column(Column::from(Series::new(snake_case(name).into(), values)))?;
            }
        }
        let names: std::collections::BTreeSet<&String> =
            self.rows.iter().flat_map(|r| r.categories.keys()).collect();
        for name in names {
            let values: Vec<Option<&str>> = self
                .rows
                .iter()
                .map(|r| r.categories.get(name).map(String::as_str))
                .collect();
            let column = snake_case(name);
            if df.get_column_names().iter().any(|c| c.as_str() == column) {
                continue;
            }
            df.with_column(Column::from(Series::new(column.into(), values)))?;
        }
        Ok(df)
    }
}
