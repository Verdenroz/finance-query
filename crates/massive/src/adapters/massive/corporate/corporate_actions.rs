//! Corporate action endpoints: dividends, splits, IPOs, ticker events.

use serde::{Deserialize, Serialize};

use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::chart::events::{ChartEvents, DividendEvent, SplitEvent};

use super::super::build_client;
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
    /// Dividend type (e.g., `"CD"` for cash).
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

/// Fetch chart events (dividends + splits, canonical) for a stock ticker.
pub async fn fetch_events_response(symbol: &str) -> Result<ChartEvents> {
    let dividends = stock_dividends(&[("ticker", symbol)]).await?;
    let splits = stock_splits(&[("ticker", symbol)]).await?;
    Ok(chart_events(
        dividends.results.unwrap_or_default(),
        splits.results.unwrap_or_default(),
    ))
}

/// Dividends are keyed by ex-dividend date, the date the price adjusts on.
fn chart_events(dividends: Vec<Dividend>, splits: Vec<Split>) -> ChartEvents {
    let mut chart_events = ChartEvents::default();
    chart_events.dividends = dividends
        .into_iter()
        .filter_map(|d| {
            let date = parse_date(&d.ex_dividend_date)?;
            Some((
                date.to_string(),
                init!(DividendEvent {
                    amount: d.cash_amount.unwrap_or(0.0),
                    date,
                }),
            ))
        })
        .collect();
    chart_events.splits = splits
        .into_iter()
        .filter_map(|s| {
            let date = parse_date(&s.execution_date)?;
            let numerator = s.split_to.unwrap_or(1.0);
            let denominator = s.split_from.unwrap_or(1.0);
            Some((
                date.to_string(),
                init!(SplitEvent {
                    date,
                    numerator,
                    denominator,
                    split_ratio: format!("{}:{}", numerator, denominator),
                }),
            ))
        })
        .collect();
    chart_events
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let events = chart_events(dividends, Vec::new());
        let ex_date = parse_date(&Some("2024-11-08".to_string())).unwrap();
        assert_eq!(events.dividends.len(), 1);
        assert_eq!(events.dividends[&ex_date.to_string()].date, ex_date);
    }
}
