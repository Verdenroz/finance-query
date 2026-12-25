//! `FILINGS` capability: House Periodic Transaction Report disclosures.

mod index;
mod transactions;

use std::io::Read;

use chrono::{Datelike, Utc};
use futures::stream::{self, StreamExt};

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::filings::CongressionalTrade;

use super::client::HouseTradesClient;
use super::models::PtrIndexEntry;
use index::{parse_index, parse_us_date};
use transactions::{parse_transactions, to_congressional_trade};

/// Most recent PTR filings scanned per request. There is no per-symbol index
/// upstream. Every filing is its own PDF, so a symbol lookup means opening
/// filings until enough of the recent activity has been covered.
const MAX_FILINGS_SCANNED: usize = 120;

const CONCURRENT_FETCHES: usize = 8;

const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;

fn read_index(reader: impl Read, limit: u64) -> Result<String> {
    let mut text = String::new();
    reader
        .take(limit + 1)
        .read_to_string(&mut text)
        .map_err(|e| {
            FinanceError::response_structure(
                "housetrades.zip",
                format!("non-UTF8 House disclosure index: {e}"),
            )
        })?;
    if text.len() as u64 > limit {
        return Err(FinanceError::response_structure(
            "housetrades.zip",
            format!("House disclosure index exceeds {limit} bytes"),
        ));
    }
    Ok(text)
}

async fn year_ptr_entries(client: &HouseTradesClient, year: i32) -> Result<Vec<PtrIndexEntry>> {
    let bytes = client.fetch_year_archive(year).await?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| {
        FinanceError::response_structure(
            "housetrades.zip",
            format!("failed to open House disclosure archive: {e}"),
        )
    })?;
    let entry = archive.by_name(&format!("{year}FD.txt")).map_err(|e| {
        FinanceError::response_structure(
            "housetrades.zip",
            format!("archive has no {year}FD.txt: {e}"),
        )
    })?;
    let text = read_index(entry, MAX_INDEX_BYTES)?;
    Ok(parse_index(&text, year))
}

/// Open one filing's PDF and return every transaction matching `symbol`.
/// A failed download is an error. Text-extraction or table-parsing failures
/// resolve to an empty list: a scanned filing carries no text layer and is an
/// expected gap, and any other extraction failure is logged before it is
/// swallowed.
async fn matching_transactions(
    entry: PtrIndexEntry,
    symbol: &str,
) -> Result<Vec<CongressionalTrade>> {
    let bytes = super::client()?
        .fetch_filing_pdf(entry.year, &entry.doc_id)
        .await?;
    let lines = match super::pdf::extract_lines(bytes) {
        Ok(lines) => lines,
        Err(super::pdf::PdfError::NoTextLayer) => return Ok(Vec::new()),
        Err(e) => {
            tracing::debug!(target: log_target!(), "House PTR {} is unreadable: {e}", entry.doc_id);
            return Ok(Vec::new());
        }
    };
    let year = entry.year;
    Ok(parse_transactions(&lines)
        .into_iter()
        .filter(|tx| {
            tx.symbol
                .as_deref()
                .is_some_and(|s| crate::adapters::same_ticker(s, symbol))
        })
        .map(|tx| to_congressional_trade(&entry, year, tx))
        .collect())
}

/// Fetch congressional (House) stock-trade disclosures for a symbol.
///
/// Scans the current year's PTR filings, newest first, topping up with the
/// previous year's when the current year hasn't accumulated
/// [`MAX_FILINGS_SCANNED`] yet (early January). Every filing beyond that
/// window is not scanned. This is a bounded-cost recency window, not a full
/// historical search.
pub(crate) async fn fetch_congressional_trades_response(
    symbol: &str,
) -> Result<Vec<CongressionalTrade>> {
    let symbol = symbol.to_uppercase();
    let entries = recent_ptr_entries(&super::client()?, Utc::now().year()).await?;

    let symbol_ref = symbol.as_str();
    let results = stream::iter(entries)
        .map(|entry| async move { matching_transactions(entry, symbol_ref).await })
        .buffer_unordered(CONCURRENT_FETCHES)
        .collect::<Vec<_>>()
        .await;
    keep_successes(results)
}

/// The newest [`MAX_FILINGS_SCANNED`] PTR index entries of `year`, topped up
/// with the previous year's. A `year` archive the Clerk has not published yet
/// counts as no filings, so early January still scans the previous year.
async fn recent_ptr_entries(client: &HouseTradesClient, year: i32) -> Result<Vec<PtrIndexEntry>> {
    let (mut entries, current_missing) = match year_ptr_entries(client, year).await {
        Ok(entries) => (entries, false),
        Err(e) if e.is_not_found() => (Vec::new(), true),
        Err(e) => return Err(e),
    };
    if entries.len() < MAX_FILINGS_SCANNED {
        match year_ptr_entries(client, year - 1).await {
            Ok(prior) => entries.extend(prior),
            Err(e) if current_missing => return Err(e),
            Err(_) => {}
        }
    }
    entries.sort_by(|a, b| {
        parse_us_date(&b.filing_date)
            .cmp(&parse_us_date(&a.filing_date))
            .then_with(|| b.doc_id.cmp(&a.doc_id))
    });
    entries.truncate(MAX_FILINGS_SCANNED);
    Ok(entries)
}

/// Flatten per-filing results, skipping filings that failed to download.
/// Fails with the first error only when every filing failed.
fn keep_successes(
    results: Vec<Result<Vec<CongressionalTrade>>>,
) -> Result<Vec<CongressionalTrade>> {
    let mut first_error = None;
    let mut succeeded = results.is_empty();
    let mut trades = Vec::new();
    for result in results {
        match result {
            Ok(rows) => {
                succeeded = true;
                trades.extend(rows);
            }
            Err(e) => {
                tracing::warn!(target: log_target!(), "House PTR download failed: {e}");
                first_error.get_or_insert(e);
            }
        }
    }
    match first_error {
        Some(e) if !succeeded => Err(e),
        _ => Ok(trades),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use finance_query_base::models::filings::TradeType;

    #[test]
    fn read_index_rejects_an_index_past_the_limit() {
        assert_eq!(read_index(&b"abcd"[..], 4).unwrap(), "abcd");
        assert!(read_index(&b"abcde"[..], 4).is_err());
    }

    /// Values in these assertions were read off the filings themselves, not
    /// captured from this extractor.
    fn fixture(name: &str) -> String {
        format!(
            "{}/tests/fixtures/housetrades/{name}",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    /// Also read by the facade's benches.
    fn shared_fixture() -> String {
        format!(
            "{}/../../tests/fixtures/housetrades/ptr_20023717.pdf",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    fn rows(path: String) -> Vec<transactions::ParsedTransaction> {
        let bytes = std::fs::read(path).expect("fixture");
        let lines = super::super::pdf::extract_lines(bytes).expect("text layer");
        parse_transactions(&lines)
    }

    fn download_failed() -> Result<Vec<CongressionalTrade>> {
        Err(FinanceError::rate_limited(None))
    }

    #[test]
    fn every_filing_failing_to_download_is_an_error() {
        assert!(keep_successes(vec![download_failed(), download_failed()]).is_err());
    }

    #[test]
    fn filings_that_downloaded_are_kept_beside_failed_ones() {
        let trades = keep_successes(vec![
            download_failed(),
            Ok(vec![CongressionalTrade::default()]),
        ])
        .unwrap();
        assert_eq!(trades.len(), 1);
    }

    #[test]
    fn reads_every_row_of_a_real_filing() {
        let rows = rows(shared_fixture());
        assert_eq!(rows.len(), 6);
        let symbols: Vec<_> = rows.iter().filter_map(|r| r.symbol.as_deref()).collect();
        assert_eq!(symbols, ["CCK", "DHR", "FIS", "FIS", "GPN", "JPM"]);

        assert_eq!(rows[0].asset_description, "Crown Holdings, Inc.");
        assert_eq!(rows[0].trade_type, Some(TradeType::Purchase));
        assert_eq!(
            rows[0].transaction_date,
            NaiveDate::from_ymd_opt(2023, 4, 19)
        );
        assert_eq!(rows[0].amount.as_deref(), Some("$1,001 - $15,000"));
    }

    #[test]
    fn rejoins_a_description_that_wrapped_in_the_rendered_table() {
        let rows = rows(shared_fixture());
        assert_eq!(
            rows[2].asset_description,
            "Fidelity National Information Services, Inc."
        );
        assert_eq!(rows[2].trade_type, Some(TradeType::Sale));
        assert_eq!(
            rows[2].transaction_date,
            NaiveDate::from_ymd_opt(2023, 5, 4)
        );
    }

    #[test]
    fn rejoins_an_amount_that_wrapped_in_the_rendered_table() {
        let rows = rows(fixture("ptr_20026736.pdf"));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].asset_description, "MAI Managed");
        assert_eq!(rows[0].symbol, None);
        assert_eq!(rows[0].trade_type, Some(TradeType::SalePartial));
        assert_eq!(
            rows[0].transaction_date,
            NaiveDate::from_ymd_opt(2025, 1, 10)
        );
        assert_eq!(rows[0].amount.as_deref(), Some("$50,001 - $100,000"));
    }

    #[test]
    fn a_scanned_filing_reports_no_text_layer() {
        let bytes = std::fs::read(fixture("ptr_scanned_8217876.pdf")).expect("fixture");
        assert_eq!(
            super::super::pdf::extract_lines(bytes).unwrap_err(),
            super::super::pdf::PdfError::NoTextLayer
        );
    }

    /// Reproduces the scanned-filing rate quoted in
    /// `docs/library/providers/housetrades.md`. Scores through `extract_lines`
    /// rather than a structural proxy, so it measures what a caller loses.
    #[tokio::test]
    #[ignore = "requires network access; downloads a sample of filings"]
    async fn measure_scanned_filing_rate() {
        const PER_YEAR: usize = 40;
        let (mut readable, mut no_text, mut other, mut unfetched) =
            (0usize, 0usize, 0usize, 0usize);

        for year in [2021, 2022, 2023, 2024, 2025, 2026] {
            let client = super::super::client().expect("client");
            let entries = super::year_ptr_entries(&client, year).await.expect("index");
            let step = (entries.len() / PER_YEAR).max(1);
            for entry in entries.iter().step_by(step).take(PER_YEAR) {
                let Ok(bytes) = client.fetch_filing_pdf(year, &entry.doc_id).await else {
                    unfetched += 1;
                    continue;
                };
                match super::super::pdf::extract_lines(bytes) {
                    Ok(_) => readable += 1,
                    Err(super::super::pdf::PdfError::NoTextLayer) => no_text += 1,
                    Err(e) => {
                        other += 1;
                        println!("{year}/{}: {e}", entry.doc_id);
                    }
                }
            }
        }

        let total = readable + no_text + other;
        println!(
            "sampled {total}: readable={readable} no_text_layer={no_text} other={other} \
             unfetched={unfetched} ({:.1}% no text layer)",
            100.0 * no_text as f64 / total as f64
        );
        assert!(total > 100, "sample too small to quote");
        assert!(
            unfetched * 20 < total,
            "too many fetches failed to quote a rate"
        );
        assert_eq!(other, 0, "unexpected extraction failures");
    }

    fn year_archive(year: i32) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file(format!("{year}FD.txt"), options).unwrap();
        write!(
            zip,
            "Prefix\tLast\tFirst\tSuffix\tFilingType\tStateDst\tYear\tFilingDate\tDocID\n\
             Hon.\tAderholt\tRobert B.\t\tP\tAL04\t{year}\t12/10/{year}\t20032062\n"
        )
        .unwrap();
        zip.finish().unwrap().into_inner()
    }

    async fn archive_server(current: usize, prior: usize) -> mockito::ServerGuard {
        let mut server = mockito::Server::new_async().await;
        for (year, status) in [(2027, current), (2026, prior)] {
            server
                .mock(
                    "GET",
                    format!("/public_disc/financial-pdfs/{year}FD.zip").as_str(),
                )
                .with_status(status)
                .with_body(year_archive(year))
                .create_async()
                .await;
        }
        server
    }

    fn test_client(server: &mockito::ServerGuard) -> HouseTradesClient {
        HouseTradesClient::new(
            std::time::Duration::from_secs(5),
            std::sync::Arc::new(finance_query_base::support::rate_limiter::RateLimiter::new(
                100.0,
            )),
            server.url(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn an_unpublished_current_year_archive_still_scans_the_prior_year() {
        let server = archive_server(404, 200).await;
        let entries = recent_ptr_entries(&test_client(&server), 2027)
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].year, 2026);
        assert_eq!(entries[0].doc_id, "20032062");
    }

    #[tokio::test]
    async fn a_failing_current_year_archive_is_an_error() {
        let server = archive_server(503, 200).await;
        let err = recent_ptr_entries(&test_client(&server), 2027)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::ExternalApi { status: 503, .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_unpublished_current_year_surfaces_a_prior_year_failure() {
        let server = archive_server(404, 503).await;
        let err = recent_ptr_entries(&test_client(&server), 2027)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::ExternalApi { status: 503, .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_live_congressional_trades() {
        let trades = super::fetch_congressional_trades_response("AAPL")
            .await
            .unwrap();
        assert!(!trades.is_empty());
    }
}
