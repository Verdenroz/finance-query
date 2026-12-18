//! Boolean filter trees over screener fields.

use super::categories::ScreenerCategory;
use super::fields::ScreenerField;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// An operator a filter leaf can apply, as listed by [`ScreenerFieldInfo`](super::ScreenerFieldInfo).
///
/// Serializes as its wire name, such as `"gt"` or `"anyOf"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum ScreenerOperator {
    /// Strictly greater than.
    Gt,
    /// Greater than or equal to.
    Gte,
    /// Strictly less than.
    Lt,
    /// Less than or equal to.
    Lte,
    /// Equal to.
    Eq,
    /// Within an inclusive `[low, high]` range.
    Between,
    /// Equal to one categorical value.
    Is,
    /// Equal to any of several categorical values.
    AnyOf,
}

impl ScreenerOperator {
    pub(crate) const NUMERIC: [Self; 6] = [
        Self::Gt,
        Self::Gte,
        Self::Lt,
        Self::Lte,
        Self::Eq,
        Self::Between,
    ];

    pub(crate) const CATEGORICAL: [Self; 2] = [Self::Is, Self::AnyOf];

    /// The wire operator name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::Eq => "eq",
            Self::Between => "between",
            Self::Is => "is",
            Self::AnyOf => "anyOf",
        }
    }
}

/// Comparison of a numeric field against a single value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScreenerComparison {
    /// Strictly greater than.
    Gt,
    /// Greater than or equal to.
    Gte,
    /// Strictly less than.
    Lt,
    /// Less than or equal to.
    Lte,
    /// Equal to.
    Eq,
}

impl ScreenerComparison {
    /// The wire operator name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::Eq => "eq",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Self::Gt, Self::Gte, Self::Lt, Self::Lte, Self::Eq]
            .into_iter()
            .find(|op| op.as_str() == name)
    }
}

/// A boolean tree of conditions over the fields of one screener.
///
/// Build leaves with the field methods ([`EquityField::gt`](super::fields::EquityField::gt),
/// [`EquityRegion::is`](super::categories::EquityRegion::is)) and combine them with
/// [`and`](Self::and), [`or`](Self::or), [`all`](Self::all) and [`any`](Self::any).
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::{EquityField, EquitySector};
/// use finance_query::Sector;
///
/// let filter = EquityField::PeRatio
///     .between(10.0, 25.0)
///     .or(EquitySector.any_of([Sector::Technology, Sector::Healthcare]));
/// ```
///
/// A categorical field only accepts values of its own type:
///
/// ```compile_fail
/// # use finance_query_base as finance_query;
/// use finance_query::EquityRegion;
/// use finance_query::Sector;
///
/// EquityRegion.is(Sector::Technology);
/// ```
///
/// Numeric operators are not defined on categorical fields:
///
/// ```compile_fail
/// # use finance_query_base as finance_query;
/// use finance_query::EquityRegion;
///
/// EquityRegion.gt(5.0);
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ScreenerFilter<F: ScreenerField> {
    /// Every child must match.
    And(Vec<ScreenerFilter<F>>),
    /// At least one child must match.
    Or(Vec<ScreenerFilter<F>>),
    /// A numeric field compared with one value.
    Compare {
        /// Field being compared.
        field: F,
        /// Comparison applied.
        op: ScreenerComparison,
        /// Value compared against, in the field's unit.
        value: f64,
    },
    /// A numeric field within an inclusive range.
    Between {
        /// Field being compared.
        field: F,
        /// Lower bound, inclusive.
        low: f64,
        /// Upper bound, inclusive.
        high: f64,
    },
    /// A categorical field matching one or more values.
    Category(F::Category),
}

/// An equity screener filter.
pub type EquityFilter = ScreenerFilter<super::fields::EquityField>;

/// A mutual fund screener filter.
pub type FundFilter = ScreenerFilter<super::fields::FundField>;

impl<F: ScreenerField> ScreenerFilter<F> {
    pub(crate) fn compare(field: F, op: ScreenerComparison, value: f64) -> Self {
        Self::Compare { field, op, value }
    }

    pub(crate) fn between(field: F, low: f64, high: f64) -> Self {
        Self::Between { field, low, high }
    }

    pub(crate) fn category(condition: F::Category) -> Self {
        Self::Category(condition)
    }

    /// Matches when both `self` and `other` match.
    pub fn and(self, other: Self) -> Self {
        Self::And(merge(self, other, |f| match f {
            Self::And(children) => Ok(children),
            other => Err(other),
        }))
    }

    /// Matches when `self` or `other` matches.
    pub fn or(self, other: Self) -> Self {
        Self::Or(merge(self, other, |f| match f {
            Self::Or(children) => Ok(children),
            other => Err(other),
        }))
    }

    /// Matches when every filter matches.
    pub fn all(filters: impl IntoIterator<Item = Self>) -> Self {
        Self::And(filters.into_iter().collect())
    }

    /// Matches when any filter matches.
    pub fn any(filters: impl IntoIterator<Item = Self>) -> Self {
        Self::Or(filters.into_iter().collect())
    }
}

fn merge<F: ScreenerField>(
    left: ScreenerFilter<F>,
    right: ScreenerFilter<F>,
    children: impl Fn(ScreenerFilter<F>) -> Result<Vec<ScreenerFilter<F>>, ScreenerFilter<F>>,
) -> Vec<ScreenerFilter<F>> {
    let flatten = |f| children(f).unwrap_or_else(|leaf| vec![leaf]);
    flatten(left).into_iter().chain(flatten(right)).collect()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    and: Option<Vec<Wire>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    or: Option<Vec<Wire>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    op: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
}

impl Wire {
    fn group(and: Option<Vec<Wire>>, or: Option<Vec<Wire>>) -> Self {
        Self {
            and,
            or,
            field: None,
            op: None,
            value: None,
        }
    }

    fn leaf(field: &str, op: &str, value: Value) -> Self {
        Self {
            and: None,
            or: None,
            field: Some(field.to_string()),
            op: Some(op.to_string()),
            value: Some(value),
        }
    }
}

impl<F: ScreenerField> From<&ScreenerFilter<F>> for Wire {
    fn from(filter: &ScreenerFilter<F>) -> Self {
        match filter {
            ScreenerFilter::And(children) => {
                Self::group(Some(children.iter().map(Wire::from).collect()), None)
            }
            ScreenerFilter::Or(children) => {
                Self::group(None, Some(children.iter().map(Wire::from).collect()))
            }
            ScreenerFilter::Compare { field, op, value } => {
                Self::leaf(field.name(), op.as_str(), Value::from(*value))
            }
            ScreenerFilter::Between { field, low, high } => {
                Self::leaf(field.name(), "between", Value::from(vec![*low, *high]))
            }
            ScreenerFilter::Category(condition) => Self::leaf(
                condition.field_name(),
                condition.operator(),
                condition.value(),
            ),
        }
    }
}

fn convert_children<F: ScreenerField>(
    kind: &str,
    children: Vec<Wire>,
) -> Result<Vec<ScreenerFilter<F>>, String> {
    if children.is_empty() {
        return Err(format!("\"{kind}\" needs at least one condition"));
    }
    children.into_iter().map(ScreenerFilter::try_from).collect()
}

fn number(field: &str, value: &Value) -> Result<f64, String> {
    value
        .as_f64()
        .ok_or_else(|| format!("field {field:?} needs a number, got {value}"))
}

fn convert_numeric<F: ScreenerField>(
    field: F,
    op: &str,
    value: &Value,
) -> Result<ScreenerFilter<F>, String> {
    let name = field.name();
    if op == "between" {
        return match value.as_array().map(Vec::as_slice) {
            Some([low, high]) => Ok(ScreenerFilter::between(
                field,
                number(name, low)?,
                number(name, high)?,
            )),
            _ => Err(format!("field {name:?} needs [low, high] for \"between\"")),
        };
    }
    let comparison = ScreenerComparison::from_name(op).ok_or_else(|| {
        format!(
            "operator {op:?} does not apply to numeric field {name:?}; use one of {:?}",
            ScreenerOperator::NUMERIC.map(ScreenerOperator::as_str)
        )
    })?;
    Ok(ScreenerFilter::compare(
        field,
        comparison,
        number(name, value)?,
    ))
}

impl<F: ScreenerField> TryFrom<Wire> for ScreenerFilter<F> {
    type Error = String;

    fn try_from(wire: Wire) -> Result<Self, String> {
        let Wire {
            and,
            or,
            field,
            op,
            value,
        } = wire;
        match (and, or, field) {
            (Some(children), None, None) => Ok(Self::And(convert_children("and", children)?)),
            (None, Some(children), None) => Ok(Self::Or(convert_children("or", children)?)),
            (None, None, Some(field)) => {
                let op = op.ok_or_else(|| format!("field {field:?} is missing \"op\""))?;
                let value = value.ok_or_else(|| format!("field {field:?} is missing \"value\""))?;
                match F::from_name(&field) {
                    Some(numeric) => convert_numeric(numeric, &op, &value),
                    None => F::Category::decode(&field, &op, value)
                        .ok_or_else(|| format!("unknown field {field:?}"))?
                        .map(Self::Category),
                }
            }
            _ => Err("a condition needs exactly one of \"and\", \"or\" or \"field\"".to_string()),
        }
    }
}

impl<F: ScreenerField> Serialize for ScreenerFilter<F> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Wire::from(self).serialize(serializer)
    }
}

impl<'de, F: ScreenerField> Deserialize<'de> for ScreenerFilter<F> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Wire::deserialize(deserializer)?
            .try_into()
            .map_err(serde::de::Error::custom)
    }
}
