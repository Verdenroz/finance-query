//! Live options-chain streaming.
//!
//! A dedicated stream type rather than a reuse of [`PriceUpdate`]: a chain is
//! many contracts per underlying, each with its own quote, open interest and
//! greeks — a shape a single-symbol price tick cannot carry.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use super::update::OptionType;

/// Option greeks for a contract.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Greeks {
    /// Rate of change of price with respect to the underlying.
    pub delta: Option<f64>,
    /// Rate of change of delta with respect to the underlying.
    pub gamma: Option<f64>,
    /// Rate of change of price with respect to time.
    pub theta: Option<f64>,
    /// Rate of change of price with respect to volatility.
    pub vega: Option<f64>,
}

impl Greeks {
    /// `true` when no greek was populated.
    pub fn is_empty(&self) -> bool {
        self.delta.is_none() && self.gamma.is_none() && self.theta.is_none() && self.vega.is_none()
    }
}

/// A live update for one options contract.
///
/// Quote and trade fields arrive from the real-time WebSocket; `greeks`,
/// `implied_volatility` and `open_interest` come from the periodic chain
/// snapshot (see `OptionsChainStreamBuilder::greeks_refresh`) because the
/// real-time feed does not carry them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct OptionContractUpdate {
    /// OCC contract symbol (e.g. `"O:AAPL250117C00150000"`).
    pub symbol: String,
    /// Underlying symbol parsed from the contract (e.g. `"AAPL"`).
    pub underlying_symbol: String,
    /// Expiration date (serialized as UTC-midnight Unix seconds).
    #[serde(default, with = "crate::kit::common::dates::epoch_day_opt")]
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub expiration: Option<NaiveDate>,
    /// Strike price.
    pub strike: Option<f64>,
    /// Call or put.
    pub option_type: Option<OptionType>,
    /// Best bid.
    pub bid: Option<f64>,
    /// Best bid size.
    pub bid_size: Option<f64>,
    /// Best ask.
    pub ask: Option<f64>,
    /// Best ask size.
    pub ask_size: Option<f64>,
    /// Last traded price.
    pub last_price: Option<f64>,
    /// Last traded size.
    pub last_size: Option<f64>,
    /// Day volume, when the snapshot supplies it.
    pub volume: Option<f64>,
    /// Open interest, from the snapshot refresh.
    pub open_interest: Option<f64>,
    /// Implied volatility, from the snapshot refresh.
    pub implied_volatility: Option<f64>,
    /// Greeks, from the snapshot refresh.
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub greeks: Option<Greeks>,
    /// Event time as Unix milliseconds, absent when not provided.
    #[cfg_attr(
        feature = "dataframe",
        dataframe(datetime = "ms", rename = "timestamp")
    )]
    pub timestamp_ms: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greeks_report_emptiness() {
        assert!(Greeks::default().is_empty());
        assert!(
            !Greeks {
                delta: Some(0.5),
                ..Default::default()
            }
            .is_empty()
        );
    }
}
