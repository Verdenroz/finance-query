//! Every filing SEC received on one day, from its daily master index.

use super::latin_or_utf8;
use crate::adapters::edgar::client::EdgarClient;
use crate::adapters::edgar::{attributed, build_client, endpoints as urls, is_accession};
use chrono::{DateTime, Datelike, NaiveDate, Utc, Weekday};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::filings::{EdgarFiling, EdgarFilingIndex};
use std::num::NonZeroU64;

/// Days after which a missing list means a holiday, not one SEC is late with.
const LATEST: i64 = 14;

/// SEC has changed how it dates these files twice, and mixes styles within 1998.
const NAME_STYLES: [&str; 3] = [
    "master.%Y%m%d.idx",
    "master.%y%m%d.idx",
    "master.%m%d%y.idx",
];

/// The day an index file covers. A name that reads as a day in two styles is
/// settled by the year of the folder it sits in.
fn index_day(name: &str, year: i32) -> Option<NaiveDate> {
    NAME_STYLES
        .iter()
        .filter_map(|style| NaiveDate::parse_from_str(name, style).ok())
        .find(|day| day.year() == year)
}

fn is_weekend(day: NaiveDate) -> bool {
    matches!(day.weekday(), Weekday::Sat | Weekday::Sun)
}

fn not_published(day: NaiveDate) -> FinanceError {
    FinanceError::not_found(format!(
        "SEC has not published its list of filings for {day} yet; it does so around 10 pm New York time"
    ))
}

/// Whether SEC may not have made `day`'s folder yet.
fn opens_a_quarter(today: NaiveDate, day: NaiveDate) -> bool {
    (today.year(), today.quarter()) == (day.year(), day.quarter())
        && today.month0().is_multiple_of(3)
        && today.day() <= 7
}

/// Rows read `CIK|Company Name|Form Type|Date Filed|File Name`.
fn read_index(body: &[u8]) -> Result<Vec<EdgarFiling>> {
    let text = latin_or_utf8(body);
    let mut lines = text.lines().enumerate();
    let header = lines
        .by_ref()
        .any(|(_, line)| line.starts_with("CIK") && line.trim_end().ends_with("|File Name"));
    let ruled = lines
        .next()
        .is_some_and(|(_, line)| line.starts_with("---"));
    if !header || !ruled {
        return Err(FinanceError::response_structure(
            "master index",
            "no `CIK|Company Name|...|File Name` header",
        ));
    }
    lines
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(number, line)| {
            read_row(line).ok_or_else(|| {
                FinanceError::response_structure(
                    "master index",
                    format!("line {} is malformed: {line}", number + 1),
                )
            })
        })
        .collect()
}

fn read_row(line: &str) -> Option<EdgarFiling> {
    // Names can hold a `|`, so the other columns are split off the ends.
    let mut columns = line.trim_end().rsplitn(4, '|');
    let (path, date, form) = (columns.next()?, columns.next()?, columns.next()?);
    let (_, name) = columns.next()?.split_once('|')?;
    // Lists from 1994 carry wrong CIKs in the first column. The path is right.
    let path = path.strip_prefix("edgar/").unwrap_or(path);
    let (cik, file) = path.strip_prefix("data/")?.split_once('/')?;
    let accession = file.strip_suffix(".txt")?;
    if !is_accession(accession) {
        return None;
    }
    Some(init!(EdgarFiling {
        accession_number: accession.to_string(),
        filing_date: Some(NaiveDate::parse_from_str(date, "%Y%m%d").ok()?),
        report_date: None,
        acceptance_date_time: None,
        form: form.trim().to_string(),
        size: None,
        is_xbrl: false,
        is_inline_xbrl: false,
        primary_document: None,
        primary_doc_description: None,
        cik: Some(NonZeroU64::new(cik.parse().ok()?)?),
        company_name: Some(name.trim().to_string()),
    }))
}

/// Every filing SEC received on `day`, across all companies and people.
///
/// Reads SEC's daily list, which starts on 1994-07-01. Each company or person
/// on a filing gets its own row, so a Form 4 comes back for both the issuer
/// and the insider. The list names no main document, so
/// [`EdgarFiling::edgar_url`] links to the filing's full text.
///
/// Weekends and holidays come back empty. A weekday without a list counts as a
/// holiday once a later day's list is out. A few rows carry an earlier
/// `filing_date` than `day`, for filings SEC listed late.
///
/// # Example
///
/// ```no_run
/// use finance_query::{edgar, NaiveDate};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let day = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
/// for filing in edgar::filings_on(day).await? {
///     if filing.form == "8-K" {
///         println!("{:?} {}", filing.company_name, filing.edgar_url());
///     }
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns [`FinanceError::SymbolNotFound`] for a list SEC has not published
/// yet, which it does around 10 pm New York time and sometimes days late, and
/// an error for a day before 1994-07-01 or a failed request.
pub async fn filings_on(day: NaiveDate) -> Result<Vec<EdgarFiling>> {
    attributed(async { read_day(&build_client()?, day, Utc::now()).await }).await
}

async fn read_day(
    client: &EdgarClient,
    day: NaiveDate,
    now: DateTime<Utc>,
) -> Result<Vec<EdgarFiling>> {
    if Some(day) < NaiveDate::from_ymd_opt(1994, 7, 1) {
        return Err(FinanceError::invalid_parameter(
            "day",
            "SEC's daily lists start on 1994-07-01",
        ));
    }
    let today = now
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    if day > today {
        return Err(not_published(day));
    }
    if is_weekend(day) {
        return Ok(Vec::new());
    }
    // SEC answers a missing index with 403, the same as a rejected client,
    // so only files its folder lists are requested.
    let folder = urls::daily_index_folder(day.year(), day.quarter());
    let listing = match client.get_document(&format!("{folder}index.json")).await {
        Ok(body) => serde_json::from_slice::<EdgarFilingIndex>(&body)?,
        Err(FinanceError::AuthenticationFailed { .. }) if opens_a_quarter(today, day) => {
            return Err(not_published(day));
        }
        Err(error) => return Err(error),
    };
    let days: Vec<(NaiveDate, &str)> = listing
        .directory
        .item
        .iter()
        .filter_map(|item| Some((index_day(&item.name, day.year())?, item.name.as_str())))
        .collect();
    let Some((_, name)) = days.iter().find(|(listed, _)| *listed == day) else {
        let newest = days.iter().map(|(listed, _)| *listed).max();
        let holiday =
            newest.is_some_and(|newest| newest > day) || (today - day).num_days() > LATEST;
        return if holiday {
            Ok(Vec::new())
        } else {
            Err(not_published(day))
        };
    };
    read_index(&client.get_document(&format!("{folder}{name}")).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::edgar::client::EdgarClientBuilder;
    use mockito::{Server, ServerGuard};
    use serde_json::json;

    const MODERN: &str = include_str!("../../../../../../tests/fixtures/edgar/master.20261221.idx");
    const FIRST: &str = include_str!("../../../../../../tests/fixtures/edgar/master.070194.idx");

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    async fn serve(server: &mut ServerGuard, quarter: &str, files: &[(&str, &str)]) {
        let folder = format!("/Archives/edgar/daily-index/{quarter}");
        let items: Vec<_> = files
            .iter()
            .map(|(name, _)| json!({"name": name, "type": "text.gif", "size": "1"}))
            .collect();
        server
            .mock("GET", format!("{folder}/index.json").as_str())
            .with_body(json!({"directory": {"item": items}}).to_string())
            .create_async()
            .await;
        for (name, body) in files {
            server
                .mock("GET", format!("{folder}/{name}").as_str())
                .with_body(body)
                .create_async()
                .await;
        }
    }

    async fn on(server: &ServerGuard, asked: &str, now: &str) -> Result<Vec<EdgarFiling>> {
        let client = EdgarClientBuilder::new("test@example.com")
            .origin(Some(server.url().into()))
            .build()?;
        read_day(&client, day(asked), now.parse().unwrap()).await
    }

    #[tokio::test]
    async fn a_day_lists_every_company_that_filed() {
        let mut server = Server::new_async().await;
        serve(
            &mut server,
            "2026/QTR4",
            &[
                ("company.20261221.idx", ""),
                ("master.20261221.idx", MODERN),
            ],
        )
        .await;

        let filings = on(&server, "2026-12-21", "2026-12-22T21:00:00Z")
            .await
            .unwrap();

        let reported: Vec<_> = filings
            .iter()
            .filter(|f| f.form == "8-K")
            .filter_map(|f| f.company_name.as_deref())
            .collect();
        assert_eq!(
            reported,
            ["OPTICAL CABLE CORP", "United Airlines Holdings, Inc."]
        );
        assert_eq!(filings[0].filing_date, Some(day("2026-12-21")));
        assert_eq!(
            filings[0].edgar_url(),
            "https://www.sec.gov/Archives/edgar/data/1000230/0001437749-26-040490.txt"
        );
    }

    #[tokio::test]
    async fn the_first_lists_take_the_cik_from_the_path() {
        let mut server = Server::new_async().await;
        serve(&mut server, "1994/QTR3", &[("master.070194.idx", FIRST)]).await;

        let filings = on(&server, "1994-07-01", "2026-12-22T21:00:00Z")
            .await
            .unwrap();

        assert_eq!(filings.len(), 6);
        assert_eq!(
            filings[2].company_name.as_deref(),
            Some("TESORO PETROLEUM CORP /NEW/")
        );
        assert_eq!(filings[2].cik.map(NonZeroU64::get), Some(728618));
        assert_eq!(filings[3].filing_date, Some(day("1994-06-29")));
    }

    #[test]
    fn index_files_are_dated_in_every_style_sec_has_used() {
        for (name, year, expected) in [
            ("master.20261221.idx", 2026, Some("2026-12-21")),
            ("master.950103.idx", 1995, Some("1995-01-03")),
            ("master.980625.idx", 1998, Some("1998-06-25")),
            ("master.19980518.idx", 1998, Some("1998-05-18")),
            ("master.070194.idx", 1994, Some("1994-07-01")),
            ("master.20120402.idx.gz", 2012, None),
            ("company.20261221.idx", 2026, None),
        ] {
            assert_eq!(index_day(name, year), expected.map(day), "{name}");
        }
    }

    #[tokio::test]
    async fn weekends_and_holidays_have_no_filings() {
        let mut server = Server::new_async().await;
        serve(&mut server, "2026/QTR4", &[("master.20261127.idx", "")]).await;
        for closed in ["2026-11-26", "2026-11-28"] {
            let filings = on(&server, closed, "2026-11-30T15:00:00Z").await.unwrap();
            assert!(filings.is_empty(), "{closed}");
        }
    }

    #[tokio::test]
    async fn a_holiday_that_ends_a_past_quarter_has_no_filings() {
        let mut server = Server::new_async().await;
        serve(&mut server, "2027/QTR4", &[("master.20271230.idx", "")]).await;
        let filings = on(&server, "2027-12-31", "2028-03-01T15:00:00Z").await;
        assert!(filings.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_list_not_published_yet_is_an_error_not_an_empty_day() {
        let mut server = Server::new_async().await;
        serve(&mut server, "2026/QTR4", &[("master.20261221.idx", MODERN)]).await;
        for early in ["2026-12-22", "2026-12-23"] {
            let error = on(&server, early, "2026-12-22T21:00:00Z")
                .await
                .unwrap_err();
            assert!(error.is_not_found(), "{early}: {error:?}");
        }
    }

    #[tokio::test]
    async fn a_new_quarters_missing_folder_means_not_published_yet() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/Archives/edgar/daily-index/2027/QTR1/index.json")
            .with_status(403)
            .create_async()
            .await;
        let error = on(&server, "2027-01-04", "2027-01-04T20:00:00Z")
            .await
            .unwrap_err();
        assert!(error.is_not_found(), "{error:?}");

        let error = on(&server, "2027-01-04", "2027-02-10T20:00:00Z")
            .await
            .unwrap_err();
        assert!(!error.is_not_found(), "{error:?}");
    }

    #[tokio::test]
    async fn days_before_the_first_list_are_refused() {
        let server = Server::new_async().await;
        let error = on(&server, "1994-06-30", "2026-12-22T21:00:00Z").await;
        assert!(matches!(error, Err(FinanceError::InvalidParameter { .. })));
    }

    #[test]
    fn a_name_with_a_pipe_keeps_the_other_columns_in_place() {
        let row = read_row(
            "1000191|RIVERSOURCE | ACCOUNT 10|497VPI|20260508|edgar/data/1000191/0001193125-26-416758.txt",
        )
        .unwrap();
        assert_eq!(
            row.company_name.as_deref(),
            Some("RIVERSOURCE | ACCOUNT 10")
        );
        assert_eq!(row.form, "497VPI");
    }

    #[test]
    fn a_letter_from_sec_staff_is_listed() {
        let row = read_row(
            "102729|VALMONT INDUSTRIES INC|UPLOAD|20111130|edgar/data/102729/0000000000-11-068765.txt",
        )
        .unwrap();
        assert_eq!(row.form, "UPLOAD");
        assert_eq!(row.accession_number, "0000000000-11-068765");
        assert_eq!(row.cik.map(NonZeroU64::get), Some(102729));
    }

    #[test]
    fn a_malformed_list_is_an_error_not_a_shorter_one() {
        assert!(read_index(b"<html></html>").is_err());
        let broken = MODERN.replace("|20261221|", "|2026|");
        let error = read_index(broken.as_bytes()).unwrap_err().to_string();
        assert!(error.contains("line 8"), "{error}");
    }
}
