//! Corporate action endpoints: dividends, splits, IPOs, ticker events.

use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::chart::events::{self, ChartEvents};

use super::super::build_client;
use super::super::chart::exchange_today;
use super::super::models::PaginatedResponseDTO;

/// Dividend event.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Dividend {
    /// Ticker symbol.
    pub ticker: Option<String>,
    /// Cash amount per share.
    pub cash_amount: Option<f64>,
    /// Currency.
    pub currency: Option<String>,
    /// Declaration date.
    pub declaration_date: Option<String>,
    /// Dividend type (e.g., `"CD"` for cash, `"LT"` / `"ST"` for capital gains).
    pub dividend_type: Option<String>,
    /// Ex-dividend date.
    pub ex_dividend_date: Option<String>,
    /// Frequency (e.g., `4` for quarterly).
    pub frequency: Option<u32>,
    /// Pay date.
    pub pay_date: Option<String>,
    /// Record date.
    pub record_date: Option<String>,
}

/// Stock split event.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Split {
    /// Ticker symbol.
    pub ticker: Option<String>,
    /// Execution date.
    pub execution_date: Option<String>,
    /// Split from factor.
    pub split_from: Option<f64>,
    /// Split to factor.
    pub split_to: Option<f64>,
}

/// Fetch historical dividends.
pub async fn stock_dividends(params: &[(&str, &str)]) -> Result<PaginatedResponseDTO<Dividend>> {
    let client = build_client()?;
    client.get("/v3/reference/dividends", params).await
}

/// Fetch historical stock splits.
pub async fn stock_splits(params: &[(&str, &str)]) -> Result<PaginatedResponseDTO<Split>> {
    let client = build_client()?;
    client.get("/v3/reference/splits", params).await
}

/// Helper to parse a "YYYY-MM-DD" date string into a Unix timestamp.
fn parse_date(d: &Option<String>) -> Option<i64> {
    d.as_ref()
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .and_then(|dt| dt.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc().timestamp())
}

/// Fetch chart events (dividends, splits and capital gains, canonical) for a stock ticker.
///
/// Reads one page of each: at most 1,000 dividends and 1,000 splits.
pub async fn fetch_events_response(symbol: &str) -> Result<ChartEvents> {
    let dividends = stock_dividends(&[("ticker", symbol), ("limit", "1000")]).await?;
    let splits = stock_splits(&[("ticker", symbol), ("limit", "1000")]).await?;
    Ok(chart_events(
        dividends.results.unwrap_or_default(),
        splits.results.unwrap_or_default(),
        exchange_today(),
    ))
}

/// Dividends are keyed by ex-dividend date, the date the price adjusts on, and
/// rows sharing one are summed. Rows typed `LT` or `ST` are long- and
/// short-term capital gain distributions, reported as capital gains.
/// `cash_amount` is the amount paid on that date, so it is divided by every
/// later split executed by `today` to match aggregates, which are
/// split-adjusted by default and do not reflect an announced split until it
/// executes.
fn chart_events(dividends: Vec<Dividend>, splits: Vec<Split>, today: NaiveDate) -> ChartEvents {
    let today = today.and_time(NaiveTime::MIN).and_utc().timestamp();
    let splits: Vec<events::Split> = splits
        .into_iter()
        .filter_map(|s| {
            let date = parse_date(&s.execution_date)?;
            let numerator = s.split_to?;
            let denominator = s.split_from?;
            Some(init!(events::Split {
                timestamp: date,
                numerator,
                denominator,
                ratio: format!("{}:{}", numerator, denominator),
                provider_id: None,
            }))
        })
        .collect();
    let mut paid: BTreeMap<(bool, i64), f64> = BTreeMap::new();
    for d in dividends {
        let Some((date, amount)) = parse_date(&d.ex_dividend_date).zip(d.cash_amount) else {
            continue;
        };
        let later_splits: f64 = splits
            .iter()
            .filter(|s| s.timestamp > date && s.timestamp <= today)
            .map(|s| s.numerator / s.denominator)
            .product();
        let is_gain = matches!(d.dividend_type.as_deref(), Some("LT" | "ST"));
        *paid.entry((is_gain, date)).or_default() += amount / later_splits;
    }
    let (mut dividends, mut capital_gains) = (Vec::new(), Vec::new());
    for ((is_gain, timestamp), amount) in paid {
        if is_gain {
            capital_gains.push(init!(events::CapitalGain {
                timestamp,
                amount,
                provider_id: None,
            }));
        } else {
            dividends.push(events::Dividend::__new(timestamp, amount, None));
        }
    }
    ChartEvents::from_parts(dividends, splits, capital_gains)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFTER_THE_EVENTS: NaiveDate = match NaiveDate::from_ymd_opt(2025, 1, 1) {
        Some(date) => date,
        None => panic!("invalid date"),
    };

    #[test]
    fn parse_date_rejects_missing_and_garbage() {
        assert_eq!(parse_date(&None), None);
        assert_eq!(parse_date(&Some("not-a-date".to_string())), None);
        assert_eq!(parse_date(&Some("1970-01-02".to_string())), Some(86_400));
    }

    #[test]
    fn dividends_are_dated_by_the_ex_dividend_date() {
        let dividends: Vec<Dividend> = serde_json::from_value(serde_json::json!([
            {
                "ticker": "AAPL",
                "cash_amount": 0.25,
                "currency": "USD",
                "declaration_date": "2024-10-31",
                "dividend_type": "CD",
                "ex_dividend_date": "2024-11-08",
                "frequency": 4,
                "pay_date": "2024-11-14",
                "record_date": "2024-11-11"
            },
            { "ticker": "AAPL", "cash_amount": 0.24, "pay_date": "2024-08-15" }
        ]))
        .unwrap();
        let dividends = chart_events(dividends, Vec::new(), AFTER_THE_EVENTS).to_dividends();
        let ex_date = parse_date(&Some("2024-11-08".to_string())).unwrap();
        assert_eq!(dividends.len(), 1);
        assert_eq!(dividends[0].timestamp, ex_date);
    }

    #[test]
    fn capital_gain_distributions_are_not_dividends() {
        let dividends: Vec<Dividend> = serde_json::from_value(serde_json::json!([
            { "ticker": "VFIAX", "cash_amount": 1.5, "dividend_type": "CD", "ex_dividend_date": "2024-12-20" },
            { "ticker": "VFIAX", "cash_amount": 0.4, "dividend_type": "LT", "ex_dividend_date": "2024-12-18" }
        ]))
        .unwrap();

        let events = chart_events(dividends, Vec::new(), AFTER_THE_EVENTS);

        let dividends = events.to_dividends();
        let gains = events.to_capital_gains();
        assert_eq!(dividends.len(), 1);
        assert_eq!(dividends[0].amount, 1.5);
        assert_eq!(gains.len(), 1);
        assert_eq!(gains[0].amount, 0.4);
        assert_eq!(
            gains[0].timestamp,
            parse_date(&Some("2024-12-18".to_string())).unwrap()
        );
    }

    #[test]
    fn short_and_long_term_gains_on_one_date_are_summed() {
        let dividends: Vec<Dividend> = serde_json::from_value(serde_json::json!([
            { "ticker": "VFIAX", "cash_amount": 0.4, "dividend_type": "LT", "ex_dividend_date": "2024-12-18" },
            { "ticker": "VFIAX", "cash_amount": 0.1, "dividend_type": "ST", "ex_dividend_date": "2024-12-18" }
        ]))
        .unwrap();

        let events = chart_events(dividends, Vec::new(), AFTER_THE_EVENTS);

        assert!(events.to_dividends().is_empty());
        let gains = events.to_capital_gains();
        assert_eq!(gains.len(), 1);
        assert!((gains[0].amount - 0.5).abs() < 1e-12);
    }

    #[test]
    fn regular_and_special_dividends_on_one_date_are_summed() {
        let dividends: Vec<Dividend> = serde_json::from_value(serde_json::json!([
            { "ticker": "BKE", "cash_amount": 0.5, "dividend_type": "CD", "ex_dividend_date": "2024-01-11" },
            { "ticker": "BKE", "cash_amount": 1.0, "dividend_type": "SC", "ex_dividend_date": "2024-01-11" }
        ]))
        .unwrap();

        let dividends = chart_events(dividends, Vec::new(), AFTER_THE_EVENTS).to_dividends();

        assert_eq!(dividends.len(), 1);
        assert_eq!(dividends[0].amount, 1.5);
    }

    #[test]
    fn dividends_are_restated_on_the_split_adjusted_basis_of_the_bars() {
        let dividends: Vec<Dividend> = serde_json::from_value(serde_json::json!([
            { "ticker": "AAPL", "cash_amount": 0.82, "ex_dividend_date": "2020-08-07" },
            { "ticker": "AAPL", "cash_amount": 0.205, "ex_dividend_date": "2020-11-06" }
        ]))
        .unwrap();
        let splits: Vec<Split> = serde_json::from_value(serde_json::json!([
            { "ticker": "AAPL", "execution_date": "2020-08-31", "split_from": 1.0, "split_to": 4.0 }
        ]))
        .unwrap();

        let dividends = chart_events(dividends, splits, AFTER_THE_EVENTS).to_dividends();

        assert_eq!(dividends[0].amount, 0.205);
        assert_eq!(dividends[1].amount, 0.205);
    }

    #[test]
    fn a_split_still_to_come_leaves_dividends_on_the_basis_of_the_bars() {
        let dividends: Vec<Dividend> = serde_json::from_value(serde_json::json!([
            { "ticker": "AAPL", "cash_amount": 0.82, "ex_dividend_date": "2020-08-07" }
        ]))
        .unwrap();
        let splits: Vec<Split> = serde_json::from_value(serde_json::json!([
            { "ticker": "AAPL", "execution_date": "2020-08-31", "split_from": 1.0, "split_to": 4.0 }
        ]))
        .unwrap();
        let announced = NaiveDate::from_ymd_opt(2020, 8, 20).unwrap();

        let dividends = chart_events(dividends, splits, announced).to_dividends();

        assert_eq!(dividends[0].amount, 0.82);
    }

    #[test]
    fn events_without_an_amount_or_ratio_are_dropped() {
        let dividends: Vec<Dividend> = serde_json::from_value(serde_json::json!([
            { "ticker": "AAPL", "ex_dividend_date": "2024-11-08" }
        ]))
        .unwrap();
        let splits: Vec<Split> = serde_json::from_value(serde_json::json!([
            { "ticker": "AAPL", "execution_date": "2020-08-31", "split_from": 1.0, "split_to": 4.0 },
            { "ticker": "AAPL", "execution_date": "2014-06-09", "split_from": 1.0 }
        ]))
        .unwrap();
        let events = chart_events(dividends, splits, AFTER_THE_EVENTS);
        assert!(events.to_dividends().is_empty());
        let splits = events.to_splits();
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].ratio, "4:1");
    }
}
