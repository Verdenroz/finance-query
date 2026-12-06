use finance_query_derive::Init;
use serde::{Deserialize, Deserializer, Serialize};

use crate::models::quote::FormattedValue;

/// Flattens Yahoo's array of single-sector objects into one struct. Also accepts the
/// flattened map form that `Serialize` writes, so serialized quotes read back.
fn deserialize_sector_weightings<'de, D>(
    deserializer: D,
) -> Result<Option<SectorWeighting>, D::Error>
where
    D: Deserializer<'de>,
{
    struct Visitor;

    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Option<SectorWeighting>;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a sector weighting array or object")
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
            let weightings = Vec::<SectorWeighting>::deserialize(
                serde::de::value::SeqAccessDeserializer::new(seq),
            )?;
            Ok(Some(SectorWeighting::flatten(&weightings)))
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
            SectorWeighting::deserialize(serde::de::value::MapAccessDeserializer::new(map))
                .map(Some)
        }
    }

    deserializer.deserialize_any(Visitor)
}

/// Fund holdings including asset allocation, top holdings, and sector weightings
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TopHoldings {
    /// Maximum age of the data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Cash position as a percentage of portfolio
    #[serde(default)]
    pub cash_position: Option<FormattedValue<f64>>,

    /// Stock position as a percentage of portfolio
    #[serde(default)]
    pub stock_position: Option<FormattedValue<f64>>,

    /// Bond position as a percentage of portfolio
    #[serde(default)]
    pub bond_position: Option<FormattedValue<f64>>,

    /// Other assets position as a percentage of portfolio
    #[serde(default)]
    pub other_position: Option<FormattedValue<f64>>,

    /// Preferred stock position as a percentage of portfolio
    #[serde(default)]
    pub preferred_position: Option<FormattedValue<f64>>,

    /// Convertible securities position as a percentage of portfolio
    #[serde(default)]
    pub convertible_position: Option<FormattedValue<f64>>,

    /// Top holdings in the fund
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub holdings: Option<Vec<Holding>>,

    /// Equity holdings valuation metrics
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub equity_holdings: Option<EquityHoldings>,

    /// Bond holdings metrics
    #[serde(default)]
    pub bond_holdings: Option<serde_json::Value>,

    /// Bond credit ratings distribution
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub bond_ratings: Option<Vec<BondRating>>,

    /// Sector weightings distribution (flattened from Yahoo's array format)
    #[serde(default, deserialize_with = "deserialize_sector_weightings")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub sector_weightings: Option<SectorWeighting>,
}

impl TopHoldings {
    /// Rescales each holding's percent from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_units(self) -> Self {
        Self {
            holdings: self.holdings.map(|holdings| {
                holdings
                    .into_iter()
                    .map(|h| Holding {
                        holding_percent: h.holding_percent.map(FormattedValue::fraction_to_percent),
                        ..h
                    })
                    .collect()
            }),
            ..self
        }
    }
}

/// Individual holding in the fund
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Holding {
    /// Stock symbol
    #[serde(default)]
    pub symbol: Option<String>,

    /// Holding name/description
    #[serde(default)]
    pub holding_name: Option<String>,

    /// Share of the portfolio in this holding, in percent
    #[serde(default)]
    pub holding_percent: Option<FormattedValue<f64>>,
}

/// Equity holdings valuation metrics
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EquityHoldings {
    /// Price to earnings ratio
    #[serde(default)]
    pub price_to_earnings: Option<FormattedValue<f64>>,

    /// Price to book ratio
    #[serde(default)]
    pub price_to_book: Option<FormattedValue<f64>>,

    /// Price to sales ratio
    #[serde(default)]
    pub price_to_sales: Option<FormattedValue<f64>>,

    /// Price to cash flow ratio
    #[serde(default)]
    pub price_to_cashflow: Option<FormattedValue<f64>>,
}

/// Bond rating distribution
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct BondRating {
    /// US Government bonds percentage
    #[serde(default)]
    pub us_government: Option<FormattedValue<f64>>,

    /// AAA rated bonds percentage
    #[serde(default)]
    pub aaa: Option<FormattedValue<f64>>,

    /// AA rated bonds percentage
    #[serde(default)]
    pub aa: Option<FormattedValue<f64>>,

    /// A rated bonds percentage
    #[serde(default)]
    pub a: Option<FormattedValue<f64>>,

    /// BBB rated bonds percentage
    #[serde(default)]
    pub bbb: Option<FormattedValue<f64>>,

    /// BB rated bonds percentage
    #[serde(default)]
    pub bb: Option<FormattedValue<f64>>,

    /// B rated bonds percentage
    #[serde(default)]
    pub b: Option<FormattedValue<f64>>,

    /// Below B rated bonds percentage
    #[serde(default)]
    pub below_b: Option<FormattedValue<f64>>,

    /// Not rated bonds percentage
    #[serde(default)]
    pub not_rated: Option<FormattedValue<f64>>,

    /// Other bonds percentage
    #[serde(default)]
    pub other: Option<FormattedValue<f64>>,
}

/// Sector weighting distribution (single sector from Yahoo's array format)
#[derive(Debug, Clone, Serialize, Deserialize, Default, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct SectorWeighting {
    /// Real estate sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realestate: Option<FormattedValue<f64>>,

    /// Consumer cyclical sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumer_cyclical: Option<FormattedValue<f64>>,

    /// Basic materials sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basic_materials: Option<FormattedValue<f64>>,

    /// Consumer defensive sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumer_defensive: Option<FormattedValue<f64>>,

    /// Technology sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<FormattedValue<f64>>,

    /// Communication services sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub communication_services: Option<FormattedValue<f64>>,

    /// Financial services sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub financial_services: Option<FormattedValue<f64>>,

    /// Utilities sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utilities: Option<FormattedValue<f64>>,

    /// Industrials sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub industrials: Option<FormattedValue<f64>>,

    /// Energy sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy: Option<FormattedValue<f64>>,

    /// Healthcare sector percentage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub healthcare: Option<FormattedValue<f64>>,
}

impl SectorWeighting {
    /// Merge multiple sector weightings into a single flattened struct.
    /// Yahoo returns an array where each element has only one sector set.
    pub fn flatten(weightings: &[SectorWeighting]) -> SectorWeighting {
        let mut result = SectorWeighting::default();
        for w in weightings {
            if w.realestate.is_some() {
                result.realestate = w.realestate.clone();
            }
            if w.consumer_cyclical.is_some() {
                result.consumer_cyclical = w.consumer_cyclical.clone();
            }
            if w.basic_materials.is_some() {
                result.basic_materials = w.basic_materials.clone();
            }
            if w.consumer_defensive.is_some() {
                result.consumer_defensive = w.consumer_defensive.clone();
            }
            if w.technology.is_some() {
                result.technology = w.technology.clone();
            }
            if w.communication_services.is_some() {
                result.communication_services = w.communication_services.clone();
            }
            if w.financial_services.is_some() {
                result.financial_services = w.financial_services.clone();
            }
            if w.utilities.is_some() {
                result.utilities = w.utilities.clone();
            }
            if w.industrials.is_some() {
                result.industrials = w.industrials.clone();
            }
            if w.energy.is_some() {
                result.energy = w.energy.clone();
            }
            if w.healthcare.is_some() {
                result.healthcare = w.healthcare.clone();
            }
        }
        result
    }
}
