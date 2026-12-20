//! Ownership models parsed from primary-source SEC filings, plus two
//! secondary-source models (congressional trades, fails-to-deliver) served
//! through the same [`Capability::FILINGS`](finance_query_types::Capability::FILINGS)
//! route. Unlike the aggregated holder summaries on
//! `Ticker`, [`InsiderTrade`] and [`InstitutionalHolding`]
//! come straight from the filed XML, Forms 3/4/5 for insider activity and
//! 13F-HR information tables for institutional positions. EDGAR is the only
//! source for [`InstitutionalHolding`]; [`InsiderTrade`] also has Alpha
//! Vantage and FMP fallbacks. Congressional trades has a keyless House +
//! Senate fallback (features `housetrades` and `senatetrades`, merged into
//! one combined provider. Each row's `office` field says which chamber it
//! came from); fails-to-deliver also has a keyless EDGAR fallback (feature
//! `secftd`).

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use super::enums::{AcquiredDisposed, Chamber, ShareType, TradeType, TransactionCode};
use crate::OptionType;

/// One transaction line from a Form 3, 4, or 5.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct InsiderTrade {
    /// Issuer's trading symbol, as filed.
    pub symbol: Option<String>,
    /// Issuer name, as filed.
    pub issuer_name: Option<String>,
    /// Reporting insider's name.
    pub insider_name: Option<String>,
    /// Reporting insider's CIK.
    pub insider_cik: Option<u64>,
    /// Whether the insider is a director of the issuer, or `None` when the
    /// provider doesn't report the insider's relationship.
    pub is_director: Option<bool>,
    /// Whether the insider is an officer of the issuer, or `None` when the
    /// provider doesn't report the insider's relationship.
    pub is_officer: Option<bool>,
    /// Whether the insider holds 10% or more of a class of equity, or `None`
    /// when the provider doesn't report the insider's relationship.
    pub is_ten_percent_owner: Option<bool>,
    /// Officer title, when one was filed.
    pub officer_title: Option<String>,
    /// Form the transaction was reported on (`"3"`, `"4"`, `"5"`).
    pub form_type: Option<String>,
    /// Accession number of the source filing.
    pub accession_number: Option<String>,
    /// URL of the source XML document.
    pub url: Option<String>,
    /// Security traded (e.g. `"Common Stock"`).
    pub security_title: Option<String>,
    /// Date the reporting filing was made (`YYYY-MM-DD`), when the provider
    /// supplies it. FMP fills it; EDGAR and Alpha Vantage leave it `None`.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub filing_date: Option<NaiveDate>,
    /// Transaction date (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub transaction_date: Option<NaiveDate>,
    /// SEC transaction code (purchase, sale, option exercise…).
    pub transaction_code: Option<TransactionCode>,
    /// Whether shares were acquired or disposed.
    pub acquired_disposed: Option<AcquiredDisposed>,
    /// Number of shares (or derivative units) transacted.
    pub shares: Option<f64>,
    /// Price per share, when reported.
    pub price_per_share: Option<f64>,
    /// Shares beneficially owned after the transaction.
    pub shares_owned_after: Option<f64>,
    /// Whether the line came from the derivative rather than non-derivative
    /// table, or `None` when the provider doesn't say.
    pub is_derivative: Option<bool>,
}

/// One position from a 13F-HR information table.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct InstitutionalHolding {
    /// Issuer name, as filed.
    pub issuer_name: Option<String>,
    /// Class of security (e.g. `"COM"`).
    pub title_of_class: Option<String>,
    /// CUSIP of the security.
    pub cusip: Option<String>,
    /// Market value in dollars. Filings made before 2023-01-03 report
    /// thousands of dollars and are scaled up; `None` when the filing date is
    /// unknown, since the unit then is too.
    pub value: Option<f64>,
    /// Share or principal amount held.
    pub shares: Option<f64>,
    /// Whether `shares` is a share count or a principal amount.
    pub share_type: Option<ShareType>,
    /// Call or put when the position is an option.
    pub put_call: Option<OptionType>,
    /// Investment discretion (`"SOLE"`, `"DFND"`, `"OTR"`).
    pub investment_discretion: Option<String>,
    /// Shares over which the filer has sole voting authority.
    pub voting_sole: Option<f64>,
    /// Shares over which voting authority is shared.
    pub voting_shared: Option<f64>,
    /// Shares over which the filer has no voting authority.
    pub voting_none: Option<f64>,
    /// Accession number of the source filing.
    pub accession_number: Option<String>,
    /// Period the holdings are reported as of (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub report_date: Option<NaiveDate>,
}

/// One legislator stock-trade disclosure filed under the STOCK Act.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct CongressionalTrade {
    /// Ticker symbol traded.
    pub symbol: Option<String>,
    /// Legislator's first name.
    pub first_name: Option<String>,
    /// Legislator's last name.
    pub last_name: Option<String>,
    /// Office as the source reports it: `"House"` or `"Senate"` from the
    /// chamber disclosure sites, the filer's office text from other providers.
    pub office: Option<String>,
    /// Chamber the legislator sits in, when the source says.
    pub chamber: Option<Chamber>,
    /// District, for House members.
    pub district: Option<String>,
    /// Transaction type.
    pub trade_type: Option<TradeType>,
    /// Reported transaction amount range (e.g. `"$1,001 - $15,000"`).
    pub amount: Option<String>,
    /// Lower bound of `amount` in dollars.
    pub amount_low: Option<f64>,
    /// Upper bound of `amount` in dollars; `None` for an open range such as `"Over $50,000,000"`.
    pub amount_high: Option<f64>,
    /// Description of the asset traded.
    pub asset_description: Option<String>,
    /// Date the transaction occurred (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub transaction_date: Option<NaiveDate>,
    /// Date the transaction was publicly disclosed (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub disclosure_date: Option<NaiveDate>,
    /// Link to the source disclosure filing.
    pub link: Option<String>,
}

impl CongressionalTrade {
    /// Splits a reported amount range such as `"$1,001 - $15,000"` into dollar bounds.
    ///
    /// Only an `"Over"` prefix marks an open range, which has no upper bound. A truncated
    /// range (`"$15,001 -"`) also leaves the upper bound `None`, so `amount` tells the two
    /// apart. A single figure is both bounds.
    pub fn amount_range(amount: &str) -> (Option<f64>, Option<f64>) {
        let dollars = |text: &str| {
            let text = text.trim();
            let text = text.strip_prefix("Over").unwrap_or(text).trim();
            text.strip_prefix('$')
                .and_then(|digits| digits.replace(',', "").parse::<f64>().ok())
        };
        match amount.split_once(['-', '\u{2013}']) {
            Some((low, high)) => (dollars(low), dollars(high)),
            None if amount.trim_start().starts_with("Over") => (dollars(amount), None),
            None => {
                let value = dollars(amount);
                (value, value)
            }
        }
    }
}

/// One SEC fails-to-deliver record for a settlement date.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct FailToDeliver {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Settlement date (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub date: Option<NaiveDate>,
    /// Number of shares that failed to deliver.
    pub quantity: Option<f64>,
    /// Closing price on the settlement date.
    pub price: Option<f64>,
    /// Security name, when the provider reports one apart from `description`.
    /// SEC data has none.
    pub name: Option<String>,
    /// Security description as reported. SEC data gives the issuer and class
    /// here (e.g. `"APPLE INC;COM NPV"`).
    pub description: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_range_reads_closed_open_and_single_figures() {
        let range = CongressionalTrade::amount_range;
        assert_eq!(range("$1,001 - $15,000"), (Some(1001.0), Some(15000.0)));
        assert_eq!(range("Over $50,000,000"), (Some(50_000_000.0), None));
        assert_eq!(range("$1,001 -"), (Some(1001.0), None));
        assert_eq!(range("$5,000"), (Some(5000.0), Some(5000.0)));
        assert_eq!(
            range("$15,001 \u{2013} $50,000"),
            (Some(15001.0), Some(50000.0))
        );
        assert_eq!(range("$15,001 \u{2013}"), (Some(15001.0), None));
        assert_eq!(range("Over $1,000,000"), (Some(1_000_000.0), None));
        assert_eq!(range("n/a"), (None, None));
    }
}
