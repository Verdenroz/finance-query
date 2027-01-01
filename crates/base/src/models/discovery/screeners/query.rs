//! Custom screener queries.

use super::fields::{EquityField, FundField, ScreenerField};
use super::filter::ScreenerFilter;
use crate::error::FinanceError;
use finance_query_types::constants::Region;
use serde::{Deserialize, Serialize};

/// Quote type for custom screener queries.
///
/// The custom screener serves equities and mutual funds. The `Fund*` types of this module
/// screen mutual funds.
///
/// Serializes as the lowercase [`as_str`](Self::as_str) name and deserializes whatever
/// [`FromStr`](std::str::FromStr) accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ScreenerQuoteType {
    /// Equity (stocks), screened with [`EquityScreenerQuery`].
    #[default]
    Equity,
    /// Mutual funds, screened with [`FundScreenerQuery`].
    MutualFund,
}

impl ScreenerQuoteType {
    /// The lowercase name used in request bodies.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Equity => "equity",
            Self::MutualFund => "mutualfund",
        }
    }
}

impl std::str::FromStr for ScreenerQuoteType {
    type Err = finance_query_types::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().replace(['-', '_'], "").as_str() {
            "equity" | "stock" | "stocks" => Ok(ScreenerQuoteType::Equity),
            "mutualfund" => Ok(ScreenerQuoteType::MutualFund),
            _ => Err(finance_query_types::ParseEnumError::new(
                "ScreenerQuoteType",
                s,
            )),
        }
    }
}

impl Serialize for ScreenerQuoteType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScreenerQuoteType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// Sort direction for screener results.
///
/// Parses `asc`, `ascending`, `desc` and `descending` in any case. Serializes as the
/// lowercase [`as_str`](Self::as_str) name and deserializes whatever
/// [`FromStr`](std::str::FromStr) accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SortOrder {
    /// Smallest first.
    Ascending,
    /// Largest first.
    #[default]
    Descending,
}

impl SortOrder {
    /// The lowercase name used in request bodies.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ascending => "asc",
            Self::Descending => "desc",
        }
    }
}

impl std::fmt::Display for SortOrder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for SortOrder {
    type Err = finance_query_types::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "asc" | "ascending" => Ok(Self::Ascending),
            "desc" | "descending" => Ok(Self::Descending),
            _ => Err(finance_query_types::ParseEnumError::new("SortOrder", s)),
        }
    }
}

impl Serialize for SortOrder {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SortOrder {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// A custom screener query.
///
/// `F` selects the screener: [`EquityField`] or [`FundField`], usually through the
/// [`EquityScreenerQuery`] and [`FundScreenerQuery`] aliases.
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::Region;
/// use finance_query::Sector;
/// use finance_query::{
///     EquityField, EquityRegion, EquityScreenerQuery, EquitySector, SortOrder,
/// };
///
/// let query = EquityScreenerQuery::new()
///     .sort_by(EquityField::MarketCap, SortOrder::Descending)
///     .filter(EquityRegion.is(Region::UnitedStates))
///     .filter(
///         EquityField::PeRatio
///             .between(10.0, 25.0)
///             .or(EquitySector.any_of([Sector::Technology, Sector::Healthcare])),
///     )
///     .columns([EquityField::ReturnOnEquity]);
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ScreenerQuery<F: ScreenerField> {
    count: u32,
    offset: u32,
    sort_field: F,
    sort_order: SortOrder,
    columns: Vec<F>,
    filter: Option<ScreenerFilter<F>>,
}

/// A custom equity screener query.
pub type EquityScreenerQuery = ScreenerQuery<EquityField>;

/// A custom mutual fund screener query.
pub type FundScreenerQuery = ScreenerQuery<FundField>;

impl<F: ScreenerField> ScreenerQuery<F> {
    /// Largest page the screener serves.
    pub const MAX_COUNT: u32 = 250;

    /// Starts a query sorted by the default field, 25 rows from the top, with no filter.
    pub fn new() -> Self {
        Self {
            count: 25,
            offset: 0,
            sort_field: F::DEFAULT_SORT,
            sort_order: SortOrder::Descending,
            columns: Vec::new(),
            filter: None,
        }
    }

    /// Sets the number of rows per page.
    ///
    /// Fails with [`FinanceError::InvalidParameter`] at zero or above
    /// [`MAX_COUNT`](Self::MAX_COUNT).
    pub fn count(self, count: u32) -> crate::error::Result<Self> {
        if !(1..=Self::MAX_COUNT).contains(&count) {
            return Err(FinanceError::invalid_parameter(
                "count",
                format!("must be 1 to {}", Self::MAX_COUNT),
            ));
        }
        Ok(Self { count, ..self })
    }

    /// Sets the index of the first row.
    pub fn offset(self, offset: u32) -> Self {
        Self { offset, ..self }
    }

    /// Sorts rows by `field`.
    pub fn sort_by(self, field: F, order: SortOrder) -> Self {
        Self {
            sort_field: field,
            sort_order: order,
            ..self
        }
    }

    /// Sets the fields returned for every row, beyond the quote.
    pub fn columns(self, columns: impl IntoIterator<Item = F>) -> Self {
        Self {
            columns: columns.into_iter().collect(),
            ..self
        }
    }

    /// Adds a condition that must hold together with every earlier filter.
    pub fn filter(self, filter: ScreenerFilter<F>) -> Self {
        let filter = match self.filter {
            Some(existing) => existing.and(filter),
            None => filter,
        };
        Self {
            filter: Some(filter),
            ..self
        }
    }

    /// Rows per page.
    pub fn get_count(&self) -> u32 {
        self.count
    }

    /// Index of the first row.
    pub fn get_offset(&self) -> u32 {
        self.offset
    }

    /// Field rows are sorted by.
    pub fn get_sort_field(&self) -> F {
        self.sort_field
    }

    /// Direction rows are sorted in.
    pub fn get_sort_order(&self) -> SortOrder {
        self.sort_order
    }

    /// Fields returned for every row, beyond the quote.
    pub fn get_columns(&self) -> &[F] {
        &self.columns
    }

    /// Conditions every row must satisfy.
    pub fn get_filter(&self) -> Option<&ScreenerFilter<F>> {
        self.filter.as_ref()
    }
}

impl<F: ScreenerField> Default for ScreenerQuery<F> {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenerQuery<EquityField> {
    /// US stocks sorted by short interest as a share of float.
    ///
    /// Filters: US region, average daily volume above 200K.
    pub fn most_shorted() -> Self {
        Self::new()
            .sort_by(EquityField::ShortPercentOfFloat, SortOrder::Descending)
            .filter(super::categories::EquityRegion.is(Region::UnitedStates))
            .filter(EquityField::AvgVolume3M.gt(200_000.0))
    }

    /// US stocks yielding more than 3%, sorted by forward dividend yield.
    ///
    /// Filters: US region, forward dividend yield above 3%, average daily volume above 100K.
    pub fn high_dividend() -> Self {
        Self::new()
            .sort_by(EquityField::ForwardDividendYield, SortOrder::Descending)
            .filter(super::categories::EquityRegion.is(Region::UnitedStates))
            .filter(EquityField::ForwardDividendYield.gt(3.0))
            .filter(EquityField::AvgVolume3M.gt(100_000.0))
    }

    /// US large caps with positive EPS growth, sorted by market cap.
    ///
    /// Filters: US region, market cap above $10B, positive EPS growth.
    pub fn large_cap_growth() -> Self {
        Self::new()
            .sort_by(EquityField::MarketCap, SortOrder::Descending)
            .filter(super::categories::EquityRegion.is(Region::UnitedStates))
            .filter(EquityField::MarketCap.gt(10_000_000_000.0))
            .filter(EquityField::EpsGrowth.gt(0.0))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SortWire<F> {
    field: F,
    order: SortOrder,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryOut<'a, F: ScreenerField> {
    quote_type: &'static str,
    count: u32,
    offset: u32,
    sort: SortWire<F>,
    columns: &'a [F],
    #[serde(skip_serializing_if = "Option::is_none")]
    filter: &'a Option<ScreenerFilter<F>>,
}

impl<F: ScreenerField> Serialize for ScreenerQuery<F> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        QueryOut {
            quote_type: F::QUOTE_TYPE.as_str(),
            count: self.count,
            offset: self.offset,
            sort: SortWire {
                field: self.sort_field,
                order: self.sort_order,
            },
            columns: &self.columns,
            filter: &self.filter,
        }
        .serialize(serializer)
    }
}

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    bound(deserialize = "F: ScreenerField")
)]
struct SortIn<F: ScreenerField> {
    field: Option<F>,
    order: Option<SortOrder>,
}

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    bound(deserialize = "F: ScreenerField")
)]
struct QueryIn<F: ScreenerField> {
    quote_type: Option<ScreenerQuoteType>,
    #[serde(alias = "size")]
    count: Option<u32>,
    offset: Option<u32>,
    sort: Option<SortIn<F>>,
    #[serde(default)]
    columns: Vec<F>,
    filter: Option<ScreenerFilter<F>>,
}

impl<'de, F: ScreenerField> Deserialize<'de> for ScreenerQuery<F> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = QueryIn::<F>::deserialize(deserializer)?;
        if wire.quote_type.is_some_and(|q| q != F::QUOTE_TYPE) {
            return Err(serde::de::Error::custom(format!(
                "quoteType does not match a {} screener",
                F::QUOTE_TYPE.as_str()
            )));
        }
        if wire
            .count
            .is_some_and(|count| !(1..=Self::MAX_COUNT).contains(&count))
        {
            return Err(serde::de::Error::custom(format!(
                "page size must be 1 to {}",
                Self::MAX_COUNT
            )));
        }
        let query = Self::new();
        let (sort_field, sort_order) =
            wire.sort.map_or((query.sort_field, query.sort_order), |s| {
                (
                    s.field.unwrap_or(query.sort_field),
                    s.order.unwrap_or(query.sort_order),
                )
            });
        Ok(Self {
            count: wire.count.unwrap_or(query.count),
            offset: wire.offset.unwrap_or(query.offset),
            sort_field,
            sort_order,
            columns: wire.columns,
            filter: wire.filter,
        })
    }
}
