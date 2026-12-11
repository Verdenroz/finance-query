//! Self-describing listing of the fields a screener accepts.

use super::categories::ScreenerCategory;
use super::fields::{EquityField, FundField, ScreenerField, ScreenerUnit};
use super::filter::NUMERIC_OPERATORS;
use super::query::ScreenerQuoteType;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Whether a screener field is compared numerically or against a set of values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum ScreenerFieldKind {
    /// Compared with `gt`, `gte`, `lt`, `lte`, `eq` or `between`.
    Numeric,
    /// Matched with `is` or `anyOf` against a fixed set of values.
    Categorical,
}

/// One field a custom screener accepts, as listed by [`ScreenerFieldInfo::all`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ScreenerFieldInfo {
    /// Wire name used in filters, sorting and columns.
    pub name: String,
    /// Whether the field is numeric or categorical.
    pub kind: ScreenerFieldKind,
    /// One-line description of the field.
    pub description: String,
    /// Unit of a numeric field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<ScreenerUnit>,
    /// Filter operators the field accepts.
    pub operators: Vec<String>,
    /// Allowed values of a categorical field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
}

impl ScreenerFieldInfo {
    /// Lists every numeric and categorical field of a screener, numeric fields first.
    ///
    /// ```
    /// # use finance_query_base as finance_query;
    /// use finance_query::next::{ScreenerFieldInfo, ScreenerQuoteType};
    ///
    /// let fields = ScreenerFieldInfo::all(ScreenerQuoteType::Equity);
    /// assert!(fields.iter().any(|f| f.name == "returnOnEquity"));
    /// ```
    pub fn all(quote_type: ScreenerQuoteType) -> Vec<Self> {
        match quote_type {
            ScreenerQuoteType::Equity => list::<EquityField>(),
            ScreenerQuoteType::MutualFund => list::<FundField>(),
        }
    }

    pub(crate) fn categorical(name: &str, description: &str, values: Vec<String>) -> Self {
        Self {
            name: name.to_string(),
            kind: ScreenerFieldKind::Categorical,
            description: description.to_string(),
            unit: None,
            operators: vec!["is".to_string(), "anyOf".to_string()],
            values,
        }
    }
}

fn list<F: ScreenerField>() -> Vec<ScreenerFieldInfo> {
    let numeric = F::all().iter().map(|field| ScreenerFieldInfo {
        name: field.name().to_string(),
        kind: ScreenerFieldKind::Numeric,
        description: field.description().to_string(),
        unit: Some(field.unit()),
        operators: NUMERIC_OPERATORS.iter().map(|n| n.to_string()).collect(),
        values: Vec::new(),
    });
    numeric.chain(F::Category::describe()).collect()
}
