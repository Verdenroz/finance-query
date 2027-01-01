//! Dividend analytics computed from historical dividend data.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use super::events::Dividend;

/// Computed analytics derived from a symbol's dividend history.
///
/// Obtain via `Ticker::dividend_analytics`.
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct DividendAnalytics {
    /// Total dividends paid in the requested range
    pub total_paid: f64,
    /// Number of dividend payments in the requested range
    pub payment_count: usize,
    /// Average dividend per payment
    pub average_payment: f64,
    /// Compound annual growth rate between the total paid in the first 12 months
    /// of the range (from the first payment) and the total paid in the last 12
    /// months (up to the most recent payment).
    ///
    /// `None` when the payments do not fill two separate 12-month windows.
    pub cagr: Option<f64>,
    /// Most recent dividend payment
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub last_payment: Option<Dividend>,
    /// Earliest dividend payment in the requested range
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub first_payment: Option<Dividend>,
}

impl DividendAnalytics {
    /// Compute analytics from a pre-filtered, chronologically sorted slice of dividends.
    pub fn from_dividends(dividends: &[Dividend]) -> Self {
        if dividends.is_empty() {
            return Self {
                total_paid: 0.0,
                payment_count: 0,
                average_payment: 0.0,
                cagr: None,
                last_payment: None,
                first_payment: None,
            };
        }

        let total_paid: f64 = dividends.iter().map(|d| d.amount).sum();
        let payment_count = dividends.len();
        let average_payment = total_paid / payment_count as f64;

        let first = dividends.first().cloned();
        let last = dividends.last().cloned();

        let cagr = compute_cagr(dividends);

        Self {
            total_paid,
            payment_count,
            average_payment,
            cagr,
            last_payment: last,
            first_payment: first,
        }
    }
}

const SECS_PER_YEAR: f64 = 31_557_600.0;
// Payment dates drift by days year to year, so a window stops short of a full year
// to keep the next year's matching payment out of it.
const WINDOW_SECS: i64 = 350 * 86_400;

/// Dividend CAGR between the first and last 12-month payment totals.
fn compute_cagr(dividends: &[Dividend]) -> Option<f64> {
    let first = dividends.first()?.timestamp;
    let last = dividends.last()?.timestamp;
    let last_window_start = dividends
        .iter()
        .find(|d| d.timestamp > last - WINDOW_SECS)?
        .timestamp;
    if last_window_start < first + WINDOW_SECS {
        return None;
    }

    let first_total: f64 = dividends
        .iter()
        .take_while(|d| d.timestamp < first + WINDOW_SECS)
        .map(|d| d.amount)
        .sum();
    let last_total: f64 = dividends
        .iter()
        .filter(|d| d.timestamp >= last_window_start)
        .map(|d| d.amount)
        .sum();
    if first_total <= 0.0 || last_total <= 0.0 {
        return None;
    }

    let years = (last_window_start - first) as f64 / SECS_PER_YEAR;
    Some((last_total / first_total).powf(1.0 / years) - 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn div(timestamp: i64, amount: f64) -> Dividend {
        Dividend::__new(timestamp, amount, None)
    }

    #[test]
    fn test_empty_dividends() {
        let a = DividendAnalytics::from_dividends(&[]);
        assert_eq!(a.payment_count, 0);
        assert_eq!(a.total_paid, 0.0);
        assert!(a.cagr.is_none());
    }

    #[test]
    fn test_single_dividend() {
        let a = DividendAnalytics::from_dividends(&[div(1_000_000_000, 0.50)]);
        assert_eq!(a.payment_count, 1);
        assert!((a.total_paid - 0.50).abs() < 1e-9);
        assert!(a.cagr.is_none()); // only one payment, can't compute CAGR
    }

    #[test]
    fn test_cagr_two_years() {
        // Two payments ~2 years apart: 0.50 → 0.605 ≈ 10% CAGR
        let secs_per_year = 31_557_600_i64;
        let t0 = 1_600_000_000_i64;
        let t1 = t0 + 2 * secs_per_year;
        let a = DividendAnalytics::from_dividends(&[div(t0, 0.50), div(t1, 0.605)]);
        assert!(a.cagr.is_some());
        let cagr = a.cagr.unwrap();
        assert!(
            (cagr - 0.10).abs() < 0.01,
            "expected ~10% CAGR, got {cagr:.4}"
        );
    }

    #[test]
    fn cagr_compares_annual_totals_of_a_semi_annual_payer() {
        let year = 31_557_600_i64;
        let t0 = 1_600_000_000_i64;
        let divs: Vec<Dividend> = (0..5)
            .flat_map(|y| {
                let growth = 1.05_f64.powi(y as i32);
                [
                    div(t0 + y * year, 0.4 * growth),
                    div(t0 + y * year + year / 2, 0.6 * growth),
                ]
            })
            .collect();
        let cagr = DividendAnalytics::from_dividends(&divs).cagr.unwrap();
        assert!(
            (cagr - 0.05).abs() < 1e-9,
            "expected 5% CAGR, got {cagr:.4}"
        );
    }

    #[test]
    fn cagr_needs_two_full_years_of_payments() {
        let year = 31_557_600_i64;
        let t0 = 1_600_000_000_i64;
        let divs = [div(t0, 0.4), div(t0 + year / 2, 0.6), div(t0 + year, 0.42)];
        assert!(DividendAnalytics::from_dividends(&divs).cagr.is_none());
    }

    #[test]
    fn test_totals() {
        let divs = [
            div(1_000_000, 0.25),
            div(2_000_000, 0.25),
            div(3_000_000, 0.25),
        ];
        let a = DividendAnalytics::from_dividends(&divs);
        assert_eq!(a.payment_count, 3);
        assert!((a.total_paid - 0.75).abs() < 1e-9);
        assert!((a.average_payment - 0.25).abs() < 1e-9);
    }
}
