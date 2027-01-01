//! US Treasury yield curve data.
//!
//! Fetches the daily Treasury yield curve from the US Treasury Department.
//! No API key required. Data published daily on business days.

use finance_query_base::init;
use finance_query_base::providers::Provider;
use std::time::Duration;

use chrono::{Datelike, NaiveDate, Utc};
use chrono_tz::America::New_York;

use super::super::models::TreasuryYield;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::support::common::{check_status, keyless_http_client};
use tracing::info;

/// Base URL for Treasury's per-year par yield curve CSV archives.
const TREASURY_CSV_BASE: &str = "https://home.treasury.gov/resource-center/data-chart-center/interest-rates/daily-treasury-rate-archives/par-yield-curve-rates";

/// Fetch the Treasury yield curve CSV for a given year and parse into typed records.
///
/// Fetches annual data for `year`. Pass the current year to get the most recent data.
/// Empty for the current year (New York time) or a later one while Treasury has no file.
pub(crate) async fn fetch_yields(year: u32) -> Result<Vec<TreasuryYield>> {
    fetch_from(TREASURY_CSV_BASE, year, new_york_year()).await
}

fn new_york_year() -> u32 {
    Utc::now().with_timezone(&New_York).year() as u32
}

async fn fetch_from(base: &str, year: u32, current_year: u32) -> Result<Vec<TreasuryYield>> {
    async {
        let url = format!("{base}-{year}.csv");

        info!(target: log_target!(), "Fetching Treasury yields for {year}");

        // Treasury's CDN answers 404 to requests without a User-Agent.
        let resp = keyless_http_client(Duration::from_secs(30))?
            .get(&url)
            .send()
            .await?;

        let status = resp.status();
        // Treasury has no file for a year until its first business day is published.
        if status == reqwest::StatusCode::NOT_FOUND && year >= current_year {
            return Ok(Vec::new());
        }
        check_status(Provider::Fred, status)?;

        let text = resp.text().await?;
        parse_csv(&text, year)
    }
    .await
    .map_err(|error| error.with_provider(Provider::Fred))
}

/// Parse the Treasury yield CSV text into [`TreasuryYield`] records, oldest first.
///
/// Columns are located by header name, so columns Treasury adds or reorders are ignored.
fn parse_csv(text: &str, year: u32) -> Result<Vec<TreasuryYield>> {
    let macro_error = |context: String| FinanceError::provider_error(Provider::Fred, context);

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(text.as_bytes());

    let headers = reader
        .headers()
        .map_err(|e| macro_error(format!("CSV parse error for year {year}: {e}")))?
        .clone();
    let column = |name: &str| headers.iter().position(|h| h.trim() == name);
    let date_col = column("Date")
        .ok_or_else(|| macro_error(format!("no Date column in CSV for year {year}")))?;
    let [m1, m2, m3, m4, m6, y1, y2, y3, y5, y7, y10, y20, y30] = [
        "1 Mo", "2 Mo", "3 Mo", "4 Mo", "6 Mo", "1 Yr", "2 Yr", "3 Yr", "5 Yr", "7 Yr", "10 Yr",
        "20 Yr", "30 Yr",
    ]
    .map(column);

    let mut yields = Vec::new();

    for result in reader.records() {
        let record =
            result.map_err(|e| macro_error(format!("CSV parse error for year {year}: {e}")))?;

        let Some(date) = record.get(date_col).and_then(iso_date) else {
            continue;
        };

        let parse_col =
            |i: Option<usize>| -> Option<f64> { record.get(i?)?.trim().parse::<f64>().ok() };

        yields.push(init!(TreasuryYield {
            date,
            y1m: parse_col(m1),
            y2m: parse_col(m2),
            y3m: parse_col(m3),
            y4m: parse_col(m4),
            y6m: parse_col(m6),
            y1: parse_col(y1),
            y2: parse_col(y2),
            y3: parse_col(y3),
            y5: parse_col(y5),
            y7: parse_col(y7),
            y10: parse_col(y10),
            y20: parse_col(y20),
            y30: parse_col(y30),
        }));
    }

    yields.sort_by_key(|y| y.date);
    Ok(yields)
}

fn iso_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%m/%d/%Y").ok()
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
        assert_eq!(row.date.to_string(), "2025-01-02");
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
        let dates: Vec<String> = yields.iter().map(|y| y.date.to_string()).collect();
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

    #[test]
    fn test_parse_fixture_by_header_name() {
        let yields = parse_csv(
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/treasury/par_yield_curve_2025.csv"
            )),
            2025,
        )
        .unwrap();
        let dates: Vec<String> = yields.iter().map(|y| y.date.to_string()).collect();
        assert_eq!(dates, ["2025-01-02", "2025-02-14", "2025-02-19"]);
        let last = &yields[2];
        assert_eq!(last.y1m, Some(4.38));
        assert_eq!(last.y2m, Some(4.38));
        assert_eq!(last.y3m, Some(4.34));
        assert_eq!(last.y10, Some(4.53));
        assert_eq!(last.y30, Some(4.76));
    }

    #[test]
    fn test_parse_reordered_columns() {
        let csv = "30 Yr,Date,10 Yr\n4.79,01/02/2025,4.57\n";
        let yields = parse_csv(csv, 2025).unwrap();
        assert_eq!(yields[0].y30, Some(4.79));
        assert_eq!(yields[0].y10, Some(4.57));
        assert!(yields[0].y1m.is_none());
    }

    #[test]
    fn test_parse_rejects_non_csv_payload() {
        let html = "<!doctype html><html><title>Page not found</title></html>";
        assert!(matches!(
            parse_csv(html, 2025),
            Err(FinanceError::Provider { .. })
        ));
    }

    async fn fetch_missing_file(
        status: usize,
        year: u32,
        current_year: u32,
    ) -> Result<Vec<TreasuryYield>> {
        let mut server = mockito::Server::new_async().await;
        let _file = server
            .mock("GET", format!("/rates-{year}.csv").as_str())
            .with_status(status)
            .create_async()
            .await;
        fetch_from(&format!("{}/rates", server.url()), year, current_year).await
    }

    #[tokio::test]
    async fn test_missing_file_is_empty_from_the_current_year_on() {
        for year in [2027, 2028] {
            let yields = fetch_missing_file(404, year, 2027).await.unwrap();
            assert!(yields.is_empty());
        }
    }

    #[tokio::test]
    async fn test_missing_file_for_a_past_year_is_an_error() {
        assert!(fetch_missing_file(404, 2026, 2027).await.is_err());
    }

    #[tokio::test]
    async fn test_server_error_for_the_current_year_is_an_error() {
        assert!(fetch_missing_file(500, 2027, 2027).await.is_err());
    }

    #[tokio::test]
    async fn test_throttled_file_is_rate_limited() {
        assert!(matches!(
            fetch_missing_file(429, 2027, 2027).await,
            Err(FinanceError::RateLimited { .. })
        ));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_yields_current_year() {
        let yields = fetch_yields(chrono::Datelike::year(&chrono::Utc::now()) as u32).await;
        assert!(yields.is_ok(), "Expected ok, got: {:?}", yields.err());
        let yields = yields.unwrap();
        assert!(!yields.is_empty());
    }
}
