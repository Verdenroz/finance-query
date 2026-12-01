//! Live options-chain streaming.
//!
//! A dedicated stream type rather than a reuse of [`PriceUpdate`]: a chain is
//! many contracts per underlying, each with its own quote, open interest and
//! greeks — a shape a single-symbol price tick cannot carry.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use super::pricing::OptionType;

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
    #[cfg_attr(feature = "dataframe", dataframe(rename = "symbol"))]
    pub contract_symbol: String,
    /// Underlying symbol parsed from the contract (e.g. `"AAPL"`).
    #[cfg_attr(feature = "dataframe", dataframe(rename = "underlying_symbol"))]
    pub underlying: String,
    /// Expiration date as a Unix timestamp (seconds).
    #[cfg_attr(feature = "dataframe", dataframe(date = "s"))]
    pub expiration: Option<i64>,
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
    #[cfg_attr(feature = "dataframe", dataframe(float))]
    pub volume: Option<i64>,
    /// Open interest, from the snapshot refresh.
    #[cfg_attr(feature = "dataframe", dataframe(float))]
    pub open_interest: Option<i64>,
    /// Implied volatility, from the snapshot refresh.
    pub implied_volatility: Option<f64>,
    /// Greeks, from the snapshot refresh.
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub greeks: Option<Greeks>,
    /// Event timestamp (milliseconds).
    #[cfg_attr(
        feature = "dataframe",
        dataframe(datetime = "ms", nonzero, rename = "timestamp")
    )]
    pub time: i64,
}

/// Contract metadata decoded from an OCC symbol.
#[derive(Clone, Debug, PartialEq)]
#[doc(hidden)]
pub struct ContractParts {
    pub underlying: String,
    pub expiration: i64,
    pub option_type: OptionType,
    pub strike: f64,
}

/// Decode an OCC-style contract symbol (`O:AAPL250117C00150000`).
///
/// Returns `None` for anything that does not match the layout, so a malformed
/// upstream ticker is skipped rather than mislabeled.
#[doc(hidden)]
pub fn parse_contract_symbol(symbol: &str) -> Option<ContractParts> {
    let body = symbol.strip_prefix("O:").unwrap_or(symbol);
    // Trailing fixed-width fields: 6 date + 1 type + 8 strike.
    if body.len() < 16 {
        return None;
    }
    let split = body.len() - 15;
    let (underlying, rest) = body.split_at(split);
    if underlying.is_empty() || !underlying.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }

    let (date, rest) = rest.split_at(6);
    let (kind, strike) = rest.split_at(1);
    if !date.chars().all(|c| c.is_ascii_digit()) || !strike.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let option_type = match kind {
        "C" => OptionType::Call,
        "P" => OptionType::Put,
        _ => return None,
    };

    let year = 2000 + date[0..2].parse::<i32>().ok()?;
    let month = date[2..4].parse::<u32>().ok()?;
    let day = date[4..6].parse::<u32>().ok()?;
    let expiration = chrono::NaiveDate::from_ymd_opt(year, month, day)?
        .and_hms_opt(0, 0, 0)?
        .and_utc()
        .timestamp();

    Some(ContractParts {
        underlying: underlying.to_string(),
        expiration,
        option_type,
        strike: strike.parse::<f64>().ok()? / 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_call_contract_symbol() {
        let parts = parse_contract_symbol("O:AAPL250117C00150000").expect("should parse");
        assert_eq!(parts.underlying, "AAPL");
        assert_eq!(parts.option_type, OptionType::Call);
        assert!((parts.strike - 150.0).abs() < 1e-9);
        // 2025-01-17T00:00:00Z
        assert_eq!(parts.expiration, 1737072000);
    }

    #[test]
    fn parses_a_put_and_a_fractional_strike() {
        let parts = parse_contract_symbol("O:SPY261218P00512500").expect("should parse");
        assert_eq!(parts.underlying, "SPY");
        assert_eq!(parts.option_type, OptionType::Put);
        assert!((parts.strike - 512.5).abs() < 1e-9);
    }

    #[test]
    fn parses_without_the_o_prefix() {
        assert_eq!(
            parse_contract_symbol("AAPL250117C00150000")
                .unwrap()
                .underlying,
            "AAPL"
        );
    }

    #[test]
    fn rejects_malformed_symbols() {
        for bad in [
            "O:AAPL",
            "AAPL250117X00150000",
            "O:AAPL2501I7C00150000",
            "",
            "O:250117C00150000",
        ] {
            assert!(
                parse_contract_symbol(bad).is_none(),
                "expected {bad} to be rejected"
            );
        }
    }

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
