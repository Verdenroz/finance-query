//! US Treasury securities auction models.
//!
//! Served through the [`Capability::ECONOMIC`](finance_query_types::Capability::ECONOMIC)
//! route from US Treasury FiscalData. [`TreasuryAuction`] covers auctions that
//! have been announced or settled; [`UpcomingAuction`] covers the announced
//! schedule ahead of the auction date.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use super::TreasurySecurityType;

/// One US Treasury securities auction.
///
/// Rows exist from announcement onwards, so an auction whose date has not
/// passed carries its terms (offering amount, maturity) with every result
/// field still `None`.
///
/// Bills and coupon securities report their price differently: a bill prices
/// off [`high_discount_rate`](Self::high_discount_rate) and
/// [`high_investment_rate`](Self::high_investment_rate) and leaves
/// [`high_yield`](Self::high_yield) unset, while notes and bonds do the
/// reverse.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct TreasuryAuction {
    /// Date the row was published (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub record_date: NaiveDate,
    /// CUSIP of the security offered.
    pub cusip: String,
    /// Security class.
    pub security_type: TreasurySecurityType,
    /// Term as Treasury states it (e.g. `"13-Week"`, `"29-Year 11-Month"`).
    pub security_term: String,
    /// Date the auction was held (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub auction_date: NaiveDate,
    /// Date the security settles (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub issue_date: NaiveDate,
    /// Date the security matures (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub maturity_date: NaiveDate,
    /// Whether the auction reopens an existing security rather than issuing a
    /// new one.
    pub reopening: Option<bool>,
    /// Auction pricing method (e.g. `"Single-Price"`).
    pub auction_format: Option<String>,
    /// Coupon rate in percent points (`4.25` is 4.25%), for coupon-bearing
    /// securities.
    pub interest_rate: Option<f64>,
    /// Par amount offered (US dollars).
    pub offering_amount: Option<f64>,
    /// Par amount bid across all bidders (US dollars).
    pub total_tendered: Option<f64>,
    /// Par amount awarded across all bidders (US dollars).
    pub total_accepted: Option<f64>,
    /// Total tendered divided by total accepted, the standard demand gauge.
    pub bid_to_cover_ratio: Option<f64>,
    /// Highest accepted yield in percent points, for notes and bonds.
    pub high_yield: Option<f64>,
    /// Highest accepted discount rate in percent points, for bills.
    pub high_discount_rate: Option<f64>,
    /// Coupon-equivalent yield of the high discount rate in percent points, for
    /// bills.
    pub high_investment_rate: Option<f64>,
    /// Price per $100 par at the highest accepted bid.
    pub high_price: Option<f64>,
    /// Par amount awarded to primary dealers (US dollars).
    pub primary_dealer_accepted: Option<f64>,
    /// Par amount awarded to direct bidders (US dollars).
    pub direct_bidder_accepted: Option<f64>,
    /// Par amount awarded to indirect bidders (US dollars).
    pub indirect_bidder_accepted: Option<f64>,
    /// Par amount awarded on competitive bids (US dollars).
    pub competitive_accepted: Option<f64>,
    /// Par amount awarded on non-competitive bids (US dollars).
    pub noncompetitive_accepted: Option<f64>,
    /// Par amount awarded to the Federal Reserve's System Open Market Account
    /// (SOMA) (US dollars).
    pub federal_reserve_accepted: Option<f64>,
}

/// A US Treasury auction that has been scheduled but not yet held.
///
/// Treasury announces terms in stages, so [`offering_amount`](Self::offering_amount)
/// is unset until the formal announcement lands.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct UpcomingAuction {
    /// Date the schedule was published (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub record_date: NaiveDate,
    /// Security class.
    pub security_type: TreasurySecurityType,
    /// Term as Treasury states it (e.g. `"13-Week"`).
    pub security_term: String,
    /// CUSIP of the security to be offered.
    pub cusip: String,
    /// Whether the auction reopens an existing security.
    pub reopening: Option<bool>,
    /// Par amount to be offered (US dollars), once announced.
    pub offering_amount: Option<f64>,
    /// Date Treasury announces the auction's terms (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub announcement_date: NaiveDate,
    /// Date the auction will be held (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub auction_date: NaiveDate,
    /// Date the security will settle (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "crate::kit::common::dates::iso_date")]
    pub issue_date: NaiveDate,
}

/// Which auctions `EconomicCatalog::treasury_auctions` should return.
///
/// Every field is optional; the default asks for the most recent auctions of
/// every type. Build one with [`TreasuryAuctionQuery::new`] and the chainable
/// setters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Init)]
#[non_exhaustive]
pub struct TreasuryAuctionQuery {
    /// Restrict to these security classes; empty means every class.
    pub security_types: Vec<TreasurySecurityType>,
    /// Restrict to one term, spelled as Treasury spells it (e.g. `"13-Week"`).
    pub security_term: Option<String>,
    /// Earliest auction date to include.
    pub from: Option<NaiveDate>,
    /// Latest auction date to include.
    pub to: Option<NaiveDate>,
    /// Maximum auctions to return, newest first: 1 to 1,000, default 100.
    /// A value outside that range is rejected with
    /// [`FinanceError::InvalidParameter`](crate::error::FinanceError::InvalidParameter).
    pub limit: Option<u32>,
}

impl TreasuryAuctionQuery {
    /// An unrestricted query: the most recent auctions of every type.
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict to these security classes.
    pub fn security_types(
        mut self,
        security_types: impl IntoIterator<Item = TreasurySecurityType>,
    ) -> Self {
        self.security_types = security_types.into_iter().collect();
        self
    }

    /// Restrict to one security term.
    pub fn security_term(mut self, security_term: impl Into<String>) -> Self {
        self.security_term = Some(security_term.into());
        self
    }

    /// Restrict to auctions on or after `date`.
    pub fn from(mut self, date: NaiveDate) -> Self {
        self.from = Some(date);
        self
    }

    /// Restrict to auctions on or before `date`.
    pub fn to(mut self, date: NaiveDate) -> Self {
        self.to = Some(date);
        self
    }

    /// Return at most `limit` auctions, newest first (1 to 1,000).
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }
}
