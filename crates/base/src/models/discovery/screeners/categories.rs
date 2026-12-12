//! Categorical screener fields, each filtered by values of its own type.

use super::fields::{EquityField, FundField, ScreenerField};
use super::filter::ScreenerFilter;
use super::info::ScreenerFieldInfo;
use super::values::{ScreenerFundCategory, ScreenerPeerGroup};
use finance_query_types::constants::Region;
use finance_query_types::constants::exchange_codes::ExchangeCode;
use finance_query_types::constants::industries::Industry;
use finance_query_types::constants::sectors::Sector;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// A value a categorical screener field can be compared against.
///
/// Sealed: only the screener's own value types implement it.
pub trait ScreenerValue:
    super::sealed::Sealed + Copy + Serialize + DeserializeOwned + 'static
{
    /// Every accepted value.
    fn all() -> &'static [Self];

    /// Extra spellings accepted when parsing, such as the string Yahoo reports in a row.
    #[doc(hidden)]
    fn spellings(self) -> Vec<String>;
}

macro_rules! screener_values {
    ($($ty:ty => |$v:ident| $spellings:expr;)*) => {
        $(impl super::sealed::Sealed for $ty {}

        impl ScreenerValue for $ty {
            fn all() -> &'static [Self] {
                <$ty>::all()
            }

            fn spellings(self) -> Vec<String> {
                let $v = self;
                $spellings
            }
        }
        )*
    };
}

screener_values! {
    Region => |v| vec![v.region().to_string()];
    Sector => |v| vec![v.display_name().to_string()];
    Industry => |v| vec![v.screener_value().to_string(), v.as_slug().to_string()];
    ExchangeCode => |v| vec![v.as_str().to_string()];
    ScreenerPeerGroup => |v| vec![v.as_str().to_string()];
    ScreenerFundCategory => |v| {
        let name = v.as_str();
        let bare = name.strip_prefix("US Fund ").unwrap_or(name);
        vec![name.to_string(), bare.to_string()]
    };
}

fn normalize(s: &str) -> String {
    s.replace('&', "and")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub(super) fn parse_value<V: ScreenerValue>(raw: &str) -> Option<V> {
    let wanted = normalize(raw);
    V::all().iter().copied().find(|v| {
        let canonical = serde_json::to_value(v)
            .ok()
            .and_then(|c| c.as_str().map(str::to_string));
        canonical
            .into_iter()
            .chain(v.spellings())
            .any(|spelling| normalize(&spelling) == wanted)
    })
}

/// The categorical conditions of one screener, such as [`EquityCategoryCondition`].
///
/// Sealed: only the equity and fund condition types implement it.
pub trait ScreenerCategory:
    super::sealed::Sealed + Clone + std::fmt::Debug + PartialEq + Send + Sync + 'static
{
    /// Wire name of the field the condition applies to.
    #[doc(hidden)]
    fn field_name(&self) -> &'static str;

    /// Wire operator: `is` for a single value, `anyOf` for several.
    #[doc(hidden)]
    fn operator(&self) -> &'static str;

    /// Wire value: one string for `is`, an array of strings for `anyOf`.
    #[doc(hidden)]
    fn value(&self) -> Value;

    /// Parses a wire condition, or returns `None` when no categorical field has that name.
    #[doc(hidden)]
    fn decode(field: &str, operator: &str, value: Value) -> Option<Result<Self, String>>;

    /// Describes every categorical field and its allowed values.
    #[doc(hidden)]
    fn describe() -> Vec<ScreenerFieldInfo>;
}

/// A categorical field of one screener, such as [`EquitySector`].
///
/// Sealed: only the unit structs of this module implement it. Pass one to
/// [`ScreenerRow::category`](super::results::ScreenerRow::category) to read the row's value.
pub trait ScreenerCategoryField: super::sealed::Sealed + Copy {
    /// The numeric field set the screener belongs to.
    type Field: ScreenerField;

    /// The type of value the field holds.
    type Value: ScreenerValue;

    /// Wire name of the field.
    #[doc(hidden)]
    const NAME: &'static str;
}

fn decode_values<V: ScreenerValue>(
    field: &str,
    operator: &str,
    value: Value,
) -> Result<Vec<V>, String> {
    let parse = |value: &Value| {
        let raw = value
            .as_str()
            .ok_or_else(|| format!("field {field:?} takes string values, got {value}"))?;
        parse_value::<V>(raw).ok_or_else(|| format!("unknown value {raw:?} for field {field:?}"))
    };
    match (operator, value) {
        ("is", value) => Ok(vec![parse(&value)?]),
        ("anyOf", Value::Array(items)) if !items.is_empty() => items.iter().map(parse).collect(),
        ("anyOf", _) => Err(format!(
            "field {field:?} needs a non-empty array of values for \"anyOf\""
        )),
        (other, _) => Err(format!(
            "operator {other:?} does not apply to categorical field {field:?}; use \"is\" or \"anyOf\""
        )),
    }
}

fn encode_values<V: ScreenerValue>(values: &[V]) -> (&'static str, Value) {
    match values {
        [one] => ("is", serde_json::to_value(one).unwrap_or(Value::Null)),
        many => ("anyOf", serde_json::to_value(many).unwrap_or(Value::Null)),
    }
}

fn describe_values<V: ScreenerValue>(name: &str, doc: &str) -> ScreenerFieldInfo {
    let values = V::all()
        .iter()
        .filter_map(|v| serde_json::to_value(v).ok())
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    ScreenerFieldInfo::categorical(name, doc, values)
}

macro_rules! screener_categories {
    (
        $cond:ident, $fields:ty;
        $( $unit:ident, $variant:ident, $name:literal, $value:ty, $doc:literal; )*
    ) => {
        /// A categorical condition: one field and the values it must match.
        #[derive(Debug, Clone, PartialEq)]
        #[non_exhaustive]
        pub enum $cond {
            $( #[doc = $doc] $variant(Vec<$value>), )*
        }

        $(
            #[doc = $doc]
            ///
            /// Matches a value of its own type only; values of other fields do not compile.
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
            pub struct $unit;

            impl super::sealed::Sealed for $unit {}

            impl ScreenerCategoryField for $unit {
                type Field = $fields;
                type Value = $value;
                const NAME: &'static str = $name;
            }

            impl $unit {
                /// Matches records whose field equals `value`.
                pub fn is(self, value: $value) -> ScreenerFilter<$fields> {
                    ScreenerFilter::category($cond::$variant(vec![value]))
                }

                /// Matches records whose field equals any of `values`.
                ///
                /// An empty set matches nothing and is rejected when the query runs.
                pub fn any_of(self, values: impl IntoIterator<Item = $value>) -> ScreenerFilter<$fields> {
                    ScreenerFilter::category($cond::$variant(values.into_iter().collect()))
                }
            }
        )*

        impl super::sealed::Sealed for $cond {}

        impl ScreenerCategory for $cond {
            fn field_name(&self) -> &'static str {
                match self { $( Self::$variant(_) => $name, )* }
            }

            fn operator(&self) -> &'static str {
                match self { $( Self::$variant(v) => encode_values(v).0, )* }
            }

            fn value(&self) -> Value {
                match self { $( Self::$variant(v) => encode_values(v).1, )* }
            }

            fn decode(field: &str, operator: &str, value: Value) -> Option<Result<Self, String>> {
                match field {
                    $( $name => Some(decode_values(field, operator, value).map(Self::$variant)), )*
                    _ => None,
                }
            }

            fn describe() -> Vec<ScreenerFieldInfo> {
                vec![$( describe_values::<$value>($name, $doc), )*]
            }
        }
    };
}

screener_categories! {
    EquityCategoryCondition, EquityField;
    EquityRegion, Region, "region", Region, "Geographic region of the listing.";
    EquitySector, Sector, "sector", Sector, "Sector of the company.";
    EquityIndustry, Industry, "industry", Industry, "Industry of the company.";
    EquityExchange, Exchange, "exchange", ExchangeCode, "Exchange the stock trades on.";
    EquityPeerGroup, PeerGroup, "peerGroup", ScreenerPeerGroup, "Peer group used for comparison.";
}

screener_categories! {
    FundCategoryCondition, FundField;
    FundCategory, Category, "category", ScreenerFundCategory, "Fund category.";
    FundExchange, Exchange, "exchange", ExchangeCode, "Exchange the fund trades on.";
}
