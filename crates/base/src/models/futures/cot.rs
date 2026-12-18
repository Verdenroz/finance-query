//! CFTC Commitments of Traders models.
//!
//! Populated by the CFTC adapter (`cftc` feature). Reports weekly futures
//! positioning by trader category: commercial hedgers (producer/merchant),
//! swap dealers, managed money (large speculators), other reportables, and
//! small traders (the "nonreportable" residual below CFTC reporting
//! thresholds). Source: the disaggregated futures-only combined report,
//! physical commodities only (agriculture, energy, metals). Equity, rate,
//! and currency futures are reported separately by the CFTC in the Traders
//! in Financial Futures report, which is not covered here.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Weekly Commitments of Traders positioning for one futures market.
///
/// Obtain via `FuturesContract::commitments_of_traders`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CommitmentsOfTraders {
    /// The symbol this was requested with (e.g. `"GC=F"`, or a raw CFTC
    /// `cftc_contract_market_code`).
    pub symbol: String,
    /// CFTC's own market and exchange name (e.g. `"GOLD - COMMODITY EXCHANGE INC."`),
    /// when the report carries one.
    pub market_and_exchange_name: Option<String>,
    /// CFTC contract market code identifying this market, when the report
    /// carries one.
    pub cftc_contract_market_code: Option<String>,
    /// Weekly observations, oldest first.
    pub observations: Vec<CotObservation>,
}

/// One weekly report row, broken down by trader category.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct CotObservation {
    /// Report date (`YYYY-MM-DD`), the Tuesday the report is as of.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub report_date: NaiveDate,
    /// Total open interest, all reporting categories combined.
    pub open_interest: Option<f64>,
    /// Commercial hedgers (producers/merchants/processors/users): long side.
    pub producer_merchant_long: Option<f64>,
    /// Commercial hedgers: short side.
    pub producer_merchant_short: Option<f64>,
    /// Swap dealers: long side.
    pub swap_dealer_long: Option<f64>,
    /// Swap dealers: short side.
    pub swap_dealer_short: Option<f64>,
    /// Swap dealers: spread positions.
    pub swap_dealer_spread: Option<f64>,
    /// Managed money (large speculators): long side.
    pub managed_money_long: Option<f64>,
    /// Managed money: short side.
    pub managed_money_short: Option<f64>,
    /// Managed money: spread positions.
    pub managed_money_spread: Option<f64>,
    /// Other reportable traders: long side.
    pub other_reportable_long: Option<f64>,
    /// Other reportable traders: short side.
    pub other_reportable_short: Option<f64>,
    /// Other reportable traders: spread positions.
    pub other_reportable_spread: Option<f64>,
    /// Sum of all reportable categories: long side.
    pub total_reportable_long: Option<f64>,
    /// Sum of all reportable categories: short side.
    pub total_reportable_short: Option<f64>,
    /// Small traders below CFTC reporting thresholds (residual): long side.
    pub nonreportable_long: Option<f64>,
    /// Small traders below CFTC reporting thresholds: short side.
    pub nonreportable_short: Option<f64>,
}

#[cfg(feature = "dataframe")]
impl CommitmentsOfTraders {
    /// Converts the observations to a polars DataFrame, one row per weekly report.
    ///
    /// Columns are `symbol`, `market_and_exchange_name` and `cftc_contract_market_code`
    /// followed by the columns of `CotObservation::to_dataframe`.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use polars::prelude::*;

        let mut frame = CotObservation::vec_to_dataframe(&self.observations)?;
        let height = frame.height();
        for (index, (name, value)) in [
            ("symbol", Some(self.symbol.as_str())),
            (
                "market_and_exchange_name",
                self.market_and_exchange_name.as_deref(),
            ),
            (
                "cftc_contract_market_code",
                self.cftc_contract_market_code.as_deref(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            frame.insert_column(index, Series::new(name.into(), vec![value; height]).into())?;
        }
        Ok(frame)
    }
}
