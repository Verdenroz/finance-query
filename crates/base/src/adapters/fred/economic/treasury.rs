//! US Treasury yield curve data.
//!
//! Fetches the daily Treasury yield curve from the US Treasury Department.
//! No API key required. Data published daily on business days.

use crate::init;
use crate::providers::Provider;
use std::time::Duration;

use chrono::NaiveDate;

use super::super::models::TreasuryYield;
use crate::error::{FinanceError, Result};
use tracing::info;

/// Base URL for Treasury yield curve CSV downloads.
const TREASURY_CSV_BASE: &str = "https://home.treasury.gov/resource-center/data-chart-center/interest-rates/daily-treasury-rates.csv";

/// Fetch the Treasury yield curve CSV for a given year and parse into typed records.
///
/// Fetches annual data for `year`. Pass the current year to get the most recent data.
pub(crate) async fn fetch_yields(year: u32) -> Result<Vec<TreasuryYield>> {
    let url = format!(
        "{TREASURY_CSV_BASE}/{year}/all?type=daily_treasury_yield_curve&field_tdr_date_value={year}&submit=time+series+1"
    );

    info!(target: log_target!(), "Fetching Treasury yields for {year}");

    // Per-call client construction is intentional: treasury_yields is called at most
    // once per year-fetch, so connection-pool reuse provides no measurable benefit.
    // A static OnceLock<reqwest::Client> binds the pool to the initialising tokio
    // runtime; if that runtime drops the pool tasks die, causing DispatchGone on the
    // next call from a different runtime.
    let resp = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?
        .get(&url)
        .send()
        .await?;

    let status = resp.status();
    if !status.is_success() {
        return Err(FinanceError::ExternalApi {
            provider: Some(Provider::Fred),
            service: None,
            status: status.as_u16(),
        });
    }

    let text = resp.text().await?;
    parse_csv(&text, year)
}

/// Parse the Treasury yield CSV text into [`TreasuryYield`] records, oldest first.
fn parse_csv(text: &str, year: u32) -> Result<Vec<TreasuryYield>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(text.as_bytes());

    let mut yields = Vec::new();

    for result in reader.records() {
        let record = result.map_err(|e| FinanceError::Provider {
            provider: Provider::Fred,
            context: format!("CSV parse error for year {year}: {e}"),
        })?;

        let Some(date) = record.get(0).and_then(iso_date) else {
            continue;
        };

        let parse_col = |i: usize| -> Option<f64> { record.get(i)?.trim().parse::<f64>().ok() };

        yields.push(init!(TreasuryYield {
            date,
            y1m: parse_col(1),
            y2m: parse_col(2),
            y3m: parse_col(3),
            y4m: parse_col(4),
            y6m: parse_col(5),
            y1: parse_col(6),
            y2: parse_col(7),
            y3: parse_col(8),
            y5: parse_col(9),
            y7: parse_col(10),
            y10: parse_col(11),
            y20: parse_col(12),
            y30: parse_col(13),
        }));
    }

    yields.sort_by(|a, b| a.date.cmp(&b.date));
    Ok(yields)
}

/// Converts Treasury's `MM/DD/YYYY` to `YYYY-MM-DD`.
fn iso_date(raw: &str) -> Option<String> {
    NaiveDate::parse_from_str(raw.trim(), "%m/%d/%Y")
        .ok()
        .map(|day| day.format("%Y-%m-%d").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_csv_row() {
        let csv = "Date,1 Mo,2 Mo,3 Mo,4 Mo,6 Mo,1 Yr,2 Yr,3 Yr,5 Yr,7 Yr,10 Yr,20 Yr,30 Yr\n\
                   01/02/2025,4.33,4.38,4.36,4.38,4.37,4.29,4.20,4.24,4.38,4.47,4.57,4.87,4.79\n";
        let yields = parse_csv(csv, 2025).unwrap();
        assert_eq!(yields.len(), 1);
        let row = &yields[0];
        assert_eq!(row.date, "2025-01-02");
        assert_eq!(row.y1m, Some(4.33));
        assert_eq!(row.y10, Some(4.57));
        assert_eq!(row.y30, Some(4.79));
    }

    #[test]
    fn test_parse_missing_values() {
        let csv = "Date,1 Mo,2 Mo,3 Mo,4 Mo,6 Mo,1 Yr,2 Yr,3 Yr,5 Yr,7 Yr,10 Yr,20 Yr,30 Yr\n\
                   01/02/2025,N/A,,,,,4.29,4.20,4.24,4.38,4.47,4.57,,4.79\n";
        let yields = parse_csv(csv, 2025).unwrap();
        assert_eq!(yields.len(), 1);
        assert!(yields[0].y1m.is_none());
        assert_eq!(yields[0].y1, Some(4.29));
    }

    #[test]
    fn test_parse_csv_iso_dates_ascending() {
        let csv = "Date,1 Mo,2 Mo,3 Mo,4 Mo,6 Mo,1 Yr,2 Yr,3 Yr,5 Yr,7 Yr,10 Yr,20 Yr,30 Yr\n\
                   01/03/2025,4.31,,,,,,,,,,,,\n\
                   12/31/2024,4.37,,,,,,,,,,,,\n\
                   01/02/2025,4.33,,,,,,,,,,,,\n";
        let yields = parse_csv(csv, 2025).unwrap();
        let dates: Vec<&str> = yields.iter().map(|y| y.date.as_str()).collect();
        assert_eq!(dates, ["2024-12-31", "2025-01-02", "2025-01-03"]);
        assert_eq!(yields[2].y1m, Some(4.31));
    }

    #[test]
    fn test_parse_csv_skips_unparseable_dates() {
        let csv = "Date,1 Mo,2 Mo,3 Mo,4 Mo,6 Mo,1 Yr,2 Yr,3 Yr,5 Yr,7 Yr,10 Yr,20 Yr,30 Yr\n\
                   ,4.31,,,,,,,,,,,,\n\
                   2025-01-02,4.33,,,,,,,,,,,,\n";
        assert!(parse_csv(csv, 2025).unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_yields_current_year() {
        let yields = fetch_yields(2025).await;
        assert!(yields.is_ok(), "Expected ok, got: {:?}", yields.err());
        let yields = yields.unwrap();
        assert!(!yields.is_empty());
        for y in yields.iter().take(3) {
            assert!(!y.date.is_empty());
        }
    }
}
