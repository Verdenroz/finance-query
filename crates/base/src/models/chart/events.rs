//! Chart events module
//!
//! Contains dividend, split, and capital gain data structures.

use crate::Provider;
use finance_query_derive::Init;
pub use finance_query_types::Dividend;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Chart events containing dividends, splits, and capital gains
///
/// Events are deserialized from HashMaps, then lazily converted to sorted vectors
/// on first access and cached for subsequent calls.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ChartEvents {
    /// Dividend events keyed by timestamp
    #[serde(default)]
    pub(crate) dividends: HashMap<String, DividendEvent>,
    /// Stock split events keyed by timestamp
    #[serde(default)]
    pub(crate) splits: HashMap<String, SplitEvent>,
    /// Capital gain events keyed by timestamp
    #[serde(default)]
    pub(crate) capital_gains: HashMap<String, CapitalGainEvent>,

    /// Cached sorted dividend vector (computed once on first access)
    #[serde(skip)]
    dividends_cache: OnceLock<Vec<Dividend>>,
    /// Cached sorted splits vector (computed once on first access)
    #[serde(skip)]
    splits_cache: OnceLock<Vec<Split>>,
    /// Cached sorted capital gains vector (computed once on first access)
    #[serde(skip)]
    capital_gains_cache: OnceLock<Vec<CapitalGain>>,
}

/// Raw dividend event from Yahoo Finance
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
#[non_exhaustive]
pub struct DividendEvent {
    /// Dividend amount per share
    pub amount: f64,
    /// Timestamp of the dividend
    pub date: i64,
}

/// Raw split event from Yahoo Finance
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
#[non_exhaustive]
pub struct SplitEvent {
    /// Timestamp of the split
    pub date: i64,
    /// Numerator of the split ratio
    pub numerator: f64,
    /// Denominator of the split ratio
    pub denominator: f64,
    /// Split ratio as string (e.g., "2:1", "10:1")
    pub split_ratio: String,
}

/// Raw capital gain event from Yahoo Finance
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
#[non_exhaustive]
pub struct CapitalGainEvent {
    /// Capital gain amount per share
    pub amount: f64,
    /// Timestamp of the capital gain distribution
    pub date: i64,
}

/// Public stock split data
///
/// Note: This struct has no `Default`, so construct via serde or `init!` with a `..base`.
/// Obtain it via `Ticker::splits()`.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
pub struct Split {
    /// Timestamp (Unix)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub timestamp: i64,
    /// Numerator of the split ratio
    pub numerator: f64,
    /// Denominator of the split ratio
    pub denominator: f64,
    /// Split ratio as string (e.g., "2:1", "10:1")
    pub ratio: String,

    /// Which data provider served this data (e.g., "yahoo", "massive").
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider_id: Option<Provider>,
}

/// Public capital gain data
///
/// Note: This struct has no `Default`, so construct via serde or `init!` with a `..base`.
/// Obtain it via `Ticker::capital_gains()`.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
pub struct CapitalGain {
    /// Timestamp (Unix)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub timestamp: i64,
    /// Capital gain amount per share
    pub amount: f64,

    /// Which data provider served this data (e.g., "yahoo", "massive").
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider_id: Option<Provider>,
}

impl Clone for ChartEvents {
    fn clone(&self) -> Self {
        // Helper to clone OnceLock if initialized
        fn clone_cache<T: Clone>(cache: &OnceLock<T>) -> OnceLock<T> {
            let new_cache = OnceLock::new();
            if let Some(value) = cache.get() {
                let _ = new_cache.set(value.clone());
            }
            new_cache
        }

        Self {
            dividends: self.dividends.clone(),
            splits: self.splits.clone(),
            capital_gains: self.capital_gains.clone(),
            dividends_cache: clone_cache(&self.dividends_cache),
            splits_cache: clone_cache(&self.splits_cache),
            capital_gains_cache: clone_cache(&self.capital_gains_cache),
        }
    }
}

impl ChartEvents {
    /// Build events from public model values.
    ///
    /// The only way to construct this outside the crate, for a
    /// `CorporateProvider` implementation returning
    /// events it fetched itself.
    ///
    /// Rows sharing a timestamp become one row carrying the first row's
    /// `provider_id`. Dividend and capital gain amounts are summed. A split
    /// whose ratio equals the row's so far (as a reduced fraction, so `2:1`
    /// equals `4:2`) is a repeat and counts once; a differing ratio is
    /// multiplied in, so `1:100` then `100:1` on one day gives `100:100`.
    pub fn from_parts(
        dividends: Vec<Dividend>,
        splits: Vec<Split>,
        capital_gains: Vec<CapitalGain>,
    ) -> Self {
        let dividends = merged(
            dividends,
            |d| d.timestamp,
            |kept, next| kept.amount += next.amount,
        );
        let splits = merged(
            splits,
            |s| s.timestamp,
            |kept, next| {
                if kept.numerator * next.denominator == next.numerator * kept.denominator {
                    return;
                }
                kept.numerator *= next.numerator;
                kept.denominator *= next.denominator;
                kept.ratio = format!("{}:{}", kept.numerator, kept.denominator);
            },
        );
        let capital_gains = merged(
            capital_gains,
            |g| g.timestamp,
            |kept, next| kept.amount += next.amount,
        );
        let events = Self {
            dividends: dividends
                .iter()
                .map(|d| {
                    (
                        d.timestamp.to_string(),
                        DividendEvent {
                            amount: d.amount,
                            date: d.timestamp,
                        },
                    )
                })
                .collect(),
            splits: splits
                .iter()
                .map(|s| {
                    (
                        s.timestamp.to_string(),
                        SplitEvent {
                            date: s.timestamp,
                            numerator: s.numerator,
                            denominator: s.denominator,
                            split_ratio: s.ratio.clone(),
                        },
                    )
                })
                .collect(),
            capital_gains: capital_gains
                .iter()
                .map(|g| {
                    (
                        g.timestamp.to_string(),
                        CapitalGainEvent {
                            amount: g.amount,
                            date: g.timestamp,
                        },
                    )
                })
                .collect(),
            ..Default::default()
        };
        // Seeding the caches keeps `provider_id`, which the wire DTOs cannot carry.
        let _ = events.dividends_cache.set(dividends);
        let _ = events.splits_cache.set(splits);
        let _ = events.capital_gains_cache.set(capital_gains);
        events
    }

    /// Get sorted list of dividends (cached after first call)
    pub fn to_dividends(&self) -> Vec<Dividend> {
        self.dividends_cache
            .get_or_init(|| {
                let mut dividends: Vec<Dividend> = self
                    .dividends
                    .values()
                    .map(|d| Dividend::__new(d.date, d.amount, None))
                    .collect();
                dividends.sort_by_key(|d| d.timestamp);
                dividends
            })
            .clone()
    }

    /// Get sorted list of splits (cached after first call)
    pub fn to_splits(&self) -> Vec<Split> {
        self.splits_cache
            .get_or_init(|| {
                let mut splits: Vec<Split> = self
                    .splits
                    .values()
                    .map(|s| Split {
                        timestamp: s.date,
                        numerator: s.numerator,
                        denominator: s.denominator,
                        ratio: s.split_ratio.clone(),
                        provider_id: None,
                    })
                    .collect();
                splits.sort_by_key(|s| s.timestamp);
                splits
            })
            .clone()
    }

    /// Get sorted list of capital gains (cached after first call)
    pub fn to_capital_gains(&self) -> Vec<CapitalGain> {
        self.capital_gains_cache
            .get_or_init(|| {
                let mut gains: Vec<CapitalGain> = self
                    .capital_gains
                    .values()
                    .map(|g| CapitalGain {
                        timestamp: g.date,
                        amount: g.amount,
                        provider_id: None,
                    })
                    .collect();
                gains.sort_by_key(|g| g.timestamp);
                gains
            })
            .clone()
    }
}

/// `rows` sorted by timestamp, with each run sharing one folded into its first row.
fn merged<T>(mut rows: Vec<T>, timestamp: fn(&T) -> i64, combine: fn(&mut T, &T)) -> Vec<T> {
    rows.sort_by_key(timestamp);
    rows.dedup_by(|next, kept| {
        let same = timestamp(next) == timestamp(kept);
        if same {
            combine(kept, next);
        }
        same
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dividend(timestamp: i64, amount: f64, provider_id: Option<Provider>) -> Dividend {
        Dividend::__new(timestamp, amount, provider_id)
    }

    fn split(timestamp: i64, numerator: f64, denominator: f64) -> Split {
        Split {
            timestamp,
            numerator,
            denominator,
            ratio: format!("{numerator}:{denominator}"),
            provider_id: None,
        }
    }

    fn gain(timestamp: i64, amount: f64) -> CapitalGain {
        CapitalGain {
            timestamp,
            amount,
            provider_id: None,
        }
    }

    #[test]
    fn rows_sharing_a_timestamp_are_combined_in_the_accessors_and_the_serialized_form() {
        let events = ChartEvents::from_parts(
            vec![
                dividend(200, 1.0, None),
                dividend(100, 0.5, Some(Provider::Massive)),
                dividend(100, 1.0, None),
            ],
            vec![
                split(300, 2.0, 1.0),
                split(300, 3.0, 1.0),
                split(500, 4.0, 1.0),
                split(500, 4.0, 1.0),
                split(500, 8.0, 2.0),
                split(600, 1.0, 100.0),
                split(600, 100.0, 1.0),
            ],
            vec![gain(400, 0.25), gain(400, 0.5)],
        );

        let dividends = events.to_dividends();
        assert_eq!(
            dividends
                .iter()
                .map(|d| (d.timestamp, d.amount))
                .collect::<Vec<_>>(),
            [(100, 1.5), (200, 1.0)]
        );
        assert_eq!(dividends[0].provider_id, Some(Provider::Massive));
        let splits = events.to_splits();
        let ratios: Vec<_> = splits
            .iter()
            .map(|s| (s.timestamp, s.numerator, s.denominator, s.ratio.as_str()))
            .collect();
        assert_eq!(
            ratios,
            [
                (300, 6.0, 1.0, "6:1"),
                (500, 4.0, 1.0, "4:1"),
                (600, 100.0, 100.0, "100:100"),
            ]
        );
        assert_eq!(
            events
                .to_capital_gains()
                .iter()
                .map(|g| (g.timestamp, g.amount))
                .collect::<Vec<_>>(),
            [(400, 0.75)]
        );

        let round_trip: ChartEvents =
            serde_json::from_value(serde_json::to_value(&events).unwrap()).unwrap();
        let strip = |d: Dividend| (d.timestamp, d.amount);
        assert_eq!(
            round_trip
                .to_dividends()
                .into_iter()
                .map(strip)
                .collect::<Vec<_>>(),
            dividends.into_iter().map(strip).collect::<Vec<_>>()
        );
        let split_row = |s: Split| (s.timestamp, s.numerator, s.denominator, s.ratio);
        assert_eq!(
            round_trip
                .to_splits()
                .into_iter()
                .map(split_row)
                .collect::<Vec<_>>(),
            splits.into_iter().map(split_row).collect::<Vec<_>>()
        );
        let gain_row = |g: CapitalGain| (g.timestamp, g.amount);
        assert_eq!(
            round_trip
                .to_capital_gains()
                .into_iter()
                .map(gain_row)
                .collect::<Vec<_>>(),
            events
                .to_capital_gains()
                .into_iter()
                .map(gain_row)
                .collect::<Vec<_>>()
        );
    }
}
