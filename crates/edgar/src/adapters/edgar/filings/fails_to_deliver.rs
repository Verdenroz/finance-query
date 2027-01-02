//! SEC fails-to-deliver flat files (`sec.gov/data/foiadocsfailsdatahtm`).
//!
//! SEC publishes consolidated fails-to-deliver data as bi-monthly pipe-delimited
//! text archives, one ZIP per settlement half-month (`cnsfails{YYYYMM}{a|b}.zip`,
//! `a` = 1st-15th, `b` = 16th-end). There is no per-symbol query endpoint, so each
//! period's archive is downloaded whole and filtered locally. The archive for the
//! most recent half-month is typically published with a few weeks' lag, so lookup
//! walks backward from the current period until it collects enough periods.

use finance_query_base::init;
use std::io::{Cursor, Read};

use chrono::{Datelike, NaiveDate, Utc};

use crate::adapters::edgar::build_client;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::filings::FailToDeliver;
use finance_query_base::providers::Provider;

const SEC_WWW_BASE: &str = "https://www.sec.gov";

/// Bi-monthly periods to collect. Three periods cover roughly six weeks.
const LOOKBACK_PERIODS: usize = 3;

/// Caps walk-back so an unpublished current period doesn't loop forever.
const MAX_ATTEMPTS: usize = 8;

/// Descending bi-monthly period ids (`YYYYMMa`/`YYYYMMb`) starting at `from`.
fn periods_desc(from: NaiveDate) -> impl Iterator<Item = String> {
    let mut year = from.year();
    let mut month = from.month();
    let mut half = if from.day() <= 15 { 'a' } else { 'b' };
    std::iter::from_fn(move || {
        let period = format!("{year:04}{month:02}{half}");
        if half == 'b' {
            half = 'a';
        } else {
            half = 'b';
            month -= 1;
            if month == 0 {
                month = 12;
                year -= 1;
            }
        }
        Some(period)
    })
}

fn zip_url(base: &str, period: &str) -> String {
    format!("{base}/files/data/fails-deliver-data/cnsfails{period}.zip")
}

/// `SETTLEMENT DATE` (`YYYYMMDD`); malformed values pass through as `None`.
fn parse_settlement_date(raw: &str) -> Option<NaiveDate> {
    (raw.len() == 8)
        .then(|| NaiveDate::parse_from_str(raw, "%Y%m%d").ok())
        .flatten()
}

/// Parse one period's `SETTLEMENT DATE|CUSIP|SYMBOL|QUANTITY (FAILS)|DESCRIPTION|PRICE`
/// rows, keeping only those for `wanted`, spelled as SEC writes it (`BRKB`).
fn parse_rows(text: &str, wanted: &str) -> Vec<FailToDeliver> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let mut cols = line.split('|');
            let date = cols.next()?;
            let _cusip = cols.next()?;
            let sym = cols.next()?;
            if sym != wanted {
                return None;
            }
            let quantity = cols.next()?;
            let description = cols.next()?;
            let price = cols.next()?;
            let description = description.trim();
            Some(init!(FailToDeliver {
                symbol: Some(sym.to_string()),
                date: parse_settlement_date(date),
                quantity: quantity.trim().parse().ok(),
                price: price.trim().parse().ok(),
                name: None,
                description: (!description.is_empty()).then(|| description.to_string()),
            }))
        })
        .collect()
}

fn parse_period(bytes: &[u8], wanted: &str) -> Result<Vec<FailToDeliver>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| {
        FinanceError::response_structure(
            "secftd.zip",
            format!("failed to open fails-to-deliver archive: {e}"),
        )
    })?;
    let mut entry = archive.by_index(0).map_err(|e| {
        FinanceError::response_structure(
            "secftd.zip",
            format!("empty fails-to-deliver archive: {e}"),
        )
    })?;
    let mut text = String::new();
    entry.read_to_string(&mut text).map_err(|e| {
        FinanceError::response_structure(
            "secftd.zip",
            format!("non-UTF8 fails-to-deliver data: {e}"),
        )
    })?;
    Ok(parse_rows(&text, wanted))
}

async fn fetch_fails_to_deliver_with(
    base: &str,
    symbol: &str,
    lookback_periods: usize,
    max_attempts: usize,
) -> Result<Vec<FailToDeliver>> {
    let client = build_client()?;
    let wanted = client.sec_file_symbol(symbol).await?;
    let mut records = Vec::new();
    let mut periods_found = 0;

    for period in periods_desc(Utc::now().date_naive()).take(max_attempts) {
        if periods_found >= lookback_periods {
            break;
        }
        let bytes = match client.get_document(&zip_url(base, &period)).await {
            Ok(bytes) => bytes,
            // Not yet published for this half-month; walk further back.
            Err(FinanceError::SymbolNotFound { .. }) => continue,
            Err(e) => return Err(e),
        };
        records.extend(parse_period(&bytes, &wanted)?);
        periods_found += 1;
    }
    if periods_found == 0 {
        return Err(FinanceError::provider_error(
            Provider::Edgar,
            format!("no fails-to-deliver file published in the last {max_attempts} half-months"),
        ));
    }

    records.sort_by_key(|r| r.date);
    Ok(records)
}

/// Fetch fails-to-deliver records for a symbol across the most recent
/// available bi-monthly periods, oldest first.
pub(crate) async fn fetch_fails_to_deliver_response(symbol: &str) -> Result<Vec<FailToDeliver>> {
    fetch_fails_to_deliver_with(SEC_WWW_BASE, symbol, LOOKBACK_PERIODS, MAX_ATTEMPTS).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::edgar::cik_map::CikMap;
    use std::io::Write;

    #[test]
    fn periods_walk_back_across_year_and_half_boundaries() {
        let start = NaiveDate::from_ymd_opt(2026, 1, 10).unwrap();
        let periods: Vec<String> = periods_desc(start).take(4).collect();
        assert_eq!(periods, vec!["202601a", "202512b", "202512a", "202511b"]);
    }

    #[test]
    fn periods_split_on_the_15th() {
        let first_half = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
        let second_half = NaiveDate::from_ymd_opt(2026, 3, 16).unwrap();
        assert_eq!(periods_desc(first_half).next().unwrap(), "202603a");
        assert_eq!(periods_desc(second_half).next().unwrap(), "202603b");
    }

    #[test]
    fn rows_are_filtered_by_symbol_and_mapped() {
        let text = "SETTLEMENT DATE|CUSIP|SYMBOL|QUANTITY (FAILS)|DESCRIPTION|PRICE\n\
                     20250602|037833100|AAPL|69|APPLE INC;COM NPV|201.70\n\
                     20250602|B38564108|CMBT|51003|CMB.TECH NV (BEL)|8.83\n";

        let rows = parse_rows(text, "AAPL");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].symbol.as_deref(), Some("AAPL"));
        assert_eq!(rows[0].date, NaiveDate::from_ymd_opt(2025, 6, 2));
        assert_eq!(rows[0].quantity, Some(69.0));
        assert!((rows[0].price.unwrap() - 201.70).abs() < 1e-9);
        assert_eq!(rows[0].name, None);
        assert_eq!(rows[0].description.as_deref(), Some("APPLE INC;COM NPV"));
    }

    #[test]
    fn a_symbol_absent_from_the_period_yields_no_rows() {
        let text = "SETTLEMENT DATE|CUSIP|SYMBOL|QUANTITY (FAILS)|DESCRIPTION|PRICE\n\
                     20250602|B38564108|CMBT|51003|CMB.TECH NV (BEL)|8.83\n";
        assert!(parse_rows(text, "AAPL").is_empty());
    }

    fn sec_tickers() -> CikMap {
        CikMap::new(
            [
                ("BRK-B", 1067983),
                ("NGL", 1504461),
                ("RELL", 355948),
                ("AAPL", 320193),
            ]
            .map(|(ticker, cik)| (ticker.to_string(), cik)),
            std::time::SystemTime::now(),
        )
    }

    fn rows_for(text: &str, symbol: &str) -> Vec<FailToDeliver> {
        parse_rows(text, &sec_tickers().sec_file_symbol(&symbol.to_uppercase()))
    }

    #[test]
    fn share_class_spellings_match_the_sec_compact_symbol() {
        let text = "SETTLEMENT DATE|CUSIP|SYMBOL|QUANTITY (FAILS)|DESCRIPTION|PRICE\n\
                     20251103|084670702|BRKB|120|BERKSHIRE HATHAWAY INC CL B|478.00\n";

        for symbol in ["BRK-B", "brk.b", "BRKB"] {
            let rows = rows_for(text, symbol);
            assert_eq!(rows.len(), 1, "{symbol}");
            assert_eq!(rows[0].symbol.as_deref(), Some("BRKB"));
        }
        assert!(rows_for(text, "BRK").is_empty());
    }

    #[test]
    fn a_foreign_suffix_does_not_match_an_unrelated_us_symbol() {
        let text = "SETTLEMENT DATE|CUSIP|SYMBOL|QUANTITY (FAILS)|DESCRIPTION|PRICE\n\
                     20251103|62913M107|NGL|500|NGL ENERGY PARTNERS LP|5.00\n\
                     20251103|759530108|RELL|300|RICHARDSON ELECTRONICS LTD|10.00\n\
                     20251103|868459108|SUPA|200|SUPERNOVA PARTNERS|1.00\n";
        for symbol in ["NG.L", "REL.L", "SU.PA"] {
            assert!(rows_for(text, symbol).is_empty(), "{symbol}");
        }
    }

    fn zip_bytes(inner_name: &str, contents: &str) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        writer.start_file(inner_name, options).unwrap();
        writer.write_all(contents.as_bytes()).unwrap();
        writer.finish().unwrap().into_inner()
    }

    #[tokio::test]
    async fn fetches_the_current_period_when_it_is_already_published() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let mut server = mockito::Server::new_async().await;
        let period = periods_desc(Utc::now().date_naive()).next().unwrap();
        let body = zip_bytes(
            &format!("cnsfails{period}"),
            "SETTLEMENT DATE|CUSIP|SYMBOL|QUANTITY (FAILS)|DESCRIPTION|PRICE\n\
             20250602|037833100|AAPL|69|APPLE INC;COM NPV|201.70\n",
        );
        let _m = server
            .mock(
                "GET",
                format!("/files/data/fails-deliver-data/cnsfails{period}.zip").as_str(),
            )
            .with_status(200)
            .with_header("content-type", "application/octet-stream")
            .with_body(body)
            .create_async()
            .await;

        let records = fetch_fails_to_deliver_with(&server.url(), "AAPL", 1, 1)
            .await
            .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].symbol.as_deref(), Some("AAPL"));
    }

    #[tokio::test]
    async fn walks_back_one_period_when_the_current_one_is_unpublished() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let mut server = mockito::Server::new_async().await;
        let mut periods = periods_desc(Utc::now().date_naive());
        let current = periods.next().unwrap();
        let previous = periods.next().unwrap();

        let _missing = server
            .mock(
                "GET",
                format!("/files/data/fails-deliver-data/cnsfails{current}.zip").as_str(),
            )
            .with_status(404)
            .create_async()
            .await;
        let body = zip_bytes(
            &format!("cnsfails{previous}"),
            "SETTLEMENT DATE|CUSIP|SYMBOL|QUANTITY (FAILS)|DESCRIPTION|PRICE\n\
             20250602|037833100|AAPL|69|APPLE INC;COM NPV|201.70\n",
        );
        let _m = server
            .mock(
                "GET",
                format!("/files/data/fails-deliver-data/cnsfails{previous}.zip").as_str(),
            )
            .with_status(200)
            .with_header("content-type", "application/octet-stream")
            .with_body(body)
            .create_async()
            .await;

        let records = fetch_fails_to_deliver_with(&server.url(), "AAPL", 1, 4)
            .await
            .unwrap();
        assert_eq!(records.len(), 1);
    }

    #[tokio::test]
    async fn no_published_period_is_an_error() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let mut server = mockito::Server::new_async().await;
        let _missing = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(404)
            .create_async()
            .await;

        let result = fetch_fails_to_deliver_with(&server.url(), "AAPL", 1, 2).await;
        assert!(matches!(result, Err(FinanceError::Provider { .. })));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_live_fails_to_deliver() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let records = fetch_fails_to_deliver_response("AAPL").await.unwrap();
        assert!(!records.is_empty());
    }
}
