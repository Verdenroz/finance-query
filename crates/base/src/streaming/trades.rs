//! Tick-by-tick trade streaming.
//!
//! `PriceStream` coalesces activity into a last-price
//! tick; this stream pushes every individual print, which is what
//! execution-quality and microstructure work needs.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A single executed trade.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TradeTick {
    /// Symbol or pair the trade executed on.
    pub symbol: String,
    /// Execution price.
    pub price: f64,
    /// Executed size (shares, contracts, or base-asset units), absent when the print carries none.
    pub size: Option<f64>,
    /// Exchange identifier, where the venue reports one.
    pub exchange: Option<i32>,
    /// Trade condition codes.
    #[cfg_attr(feature = "dataframe", dataframe(skip))]
    pub conditions: Vec<i32>,
    /// Provider trade identifier, where one is supplied.
    pub trade_id: Option<String>,
    /// Execution time as Unix milliseconds, absent when not provided.
    #[cfg_attr(
        feature = "dataframe",
        dataframe(datetime = "ms", rename = "timestamp")
    )]
    pub timestamp_ms: Option<i64>,
}

impl TradeTick {
    /// Notional value of the print (`price * size`), absent when the size is.
    pub fn notional(&self) -> Option<f64> {
        Some(self.price * self.size?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notional_multiplies_price_by_size() {
        let tick = TradeTick {
            price: 10.0,
            size: Some(25.0),
            ..Default::default()
        };
        assert!(tick.notional().is_some_and(|n| (n - 250.0).abs() < 1e-9));
    }

    #[test]
    fn notional_is_absent_without_a_size() {
        let tick = TradeTick {
            price: 10.0,
            ..Default::default()
        };
        assert_eq!(tick.notional(), None);
    }
}
