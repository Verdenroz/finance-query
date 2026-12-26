//! SEC's feed of the newest filings, from every company.

use super::latin_or_utf8;
use super::xml::{self, XmlNode};
use crate::adapters::edgar::client::EdgarClient;
use crate::adapters::edgar::{endpoints as urls, is_accession};
use chrono::DateTime;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::filings::EdgarFiling;
use std::num::NonZeroU64;

/// SEC serves at most this many feed entries at once.
pub(crate) const PAGE: usize = 100;

/// A filing, or the feed's name for an entry that cannot be read.
pub(crate) type FeedEntry = std::result::Result<EdgarFiling, String>;

/// One page of the feed, newest first. Page 0 holds the newest entries.
///
/// A filing has one entry per company or person on it.
pub(crate) async fn fetch_latest_filings(
    client: &EdgarClient,
    page: usize,
) -> Result<Vec<FeedEntry>> {
    let url = urls::latest_filings(page * PAGE, PAGE);
    read_feed(&client.get_document(&url).await?)
}

fn read_feed(body: &[u8]) -> Result<Vec<FeedEntry>> {
    let feed = xml::parse(latin_or_utf8(body).as_bytes())?;
    if feed.name != "feed" {
        return Err(FinanceError::response_structure(
            "feed",
            format!("expected an Atom feed, found <{}>", feed.name),
        ));
    }
    Ok(feed
        .children_named("entry")
        .map(|entry| read_entry(entry).ok_or_else(|| entry.text_at(&["id"]).unwrap_or_default()))
        .collect())
}

/// An entry's title reads `4 - Apple Inc. (0000320193) (Issuer)`.
fn read_entry(entry: &XmlNode) -> Option<EdgarFiling> {
    let accession_number = entry
        .text_at(&["id"])?
        .rsplit_once("accession-number=")?
        .1
        .to_string();
    if !is_accession(&accession_number) {
        return None;
    }
    let title = entry.text_at(&["title"])?;
    let (form, company) = title.split_once(" - ")?;
    let (name, cik) = name_and_cik(company)?;
    let filed = entry.text_at(&["summary"]).and_then(|summary| {
        let after = summary.split_once("Filed:</b>")?.1.trim_start();
        after.get(..10)?.parse().ok()
    });
    let accepted = entry
        .text_at(&["updated"])
        .and_then(|time| DateTime::parse_from_rfc3339(&time).ok())
        .map(|time| time.timestamp());
    Some(init!(EdgarFiling {
        accession_number,
        filing_date: filed,
        report_date: None,
        acceptance_date_time: accepted,
        form: form.trim().to_string(),
        size: None,
        is_xbrl: false,
        is_inline_xbrl: false,
        primary_document: None,
        primary_doc_description: None,
        cik: Some(cik),
        company_name: Some(name),
    }))
}

/// Company names hold parentheses too, so the last ten-digit group is the CIK.
fn name_and_cik(company: &str) -> Option<(String, NonZeroU64)> {
    company.rmatch_indices('(').find_map(|(open, _)| {
        let digits = company[open + 1..].split_once(')')?.0;
        if digits.len() != 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let cik = NonZeroU64::new(digits.parse().ok()?)?;
        Some((company[..open].trim().to_string(), cik))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn entry(number: usize, title: &str) -> String {
        format!(
            r#"<entry>
<title>{title}</title>
<link rel="alternate" type="text/html" href="https://www.sec.gov/x-index.htm"/>
<summary type="html"> &lt;b&gt;Filed:&lt;/b&gt; 2026-12-22 &lt;b&gt;AccNo:&lt;/b&gt; 0001193125-26-{number:06} &lt;b&gt;Size:&lt;/b&gt; 6 KB</summary>
<updated>2026-12-22T16:46:50-05:00</updated>
<category scheme="https://www.sec.gov/" label="form type" term="4"/>
<id>urn:tag:sec.gov,2008:accession-number=0001193125-26-{number:06}</id>
</entry>"#
        )
    }

    fn feed(entries: &[String]) -> String {
        format!(
            r#"<?xml version="1.0" encoding="ISO-8859-1" ?>
<feed xmlns="http://www.w3.org/2005/Atom"><title>Latest Filings</title>{}</feed>"#,
            entries.concat()
        )
    }

    #[test]
    fn an_entry_names_the_form_the_company_and_when_it_was_accepted() {
        let body = feed(&[
            entry(1, "4 - Roivant Sciences Ltd. (0001635088) (Issuer)"),
            entry(2, "SC 13D/A - AT&amp;T (Old) Inc. (0000732717) (Subject)"),
            entry(3, "4 - No Number (Filer)"),
        ]);
        let filings = read_feed(body.as_bytes()).unwrap();

        let first = filings[0].as_ref().unwrap();
        assert_eq!(first.form, "4");
        assert_eq!(first.accession_number, "0001193125-26-000001");
        assert_eq!(first.company_name.as_deref(), Some("Roivant Sciences Ltd."));
        assert_eq!(first.cik.map(NonZeroU64::get), Some(1635088));
        assert_eq!(first.filing_date, NaiveDate::from_ymd_opt(2026, 12, 22));
        assert_eq!(first.acceptance_date_time, Some(1_797_976_010));
        assert_eq!(
            first.edgar_url(),
            "https://www.sec.gov/Archives/edgar/data/1635088/0001193125-26-000001.txt"
        );
        let second = filings[1].as_ref().unwrap();
        assert_eq!(second.form, "SC 13D/A");
        assert_eq!(second.company_name.as_deref(), Some("AT&T (Old) Inc."));
        assert_eq!(
            filings[2].as_ref().unwrap_err(),
            "urn:tag:sec.gov,2008:accession-number=0001193125-26-000003"
        );
    }

    #[test]
    fn a_latin_1_name_keeps_its_accents() {
        let mut body = feed(&[entry(1, "8-K - Nestl# (0000320193) (Filer)")]).into_bytes();
        let at = body.windows(6).position(|w| w == b"Nestl#").unwrap() + 5;
        body[at] = 0xE9;
        let filings = read_feed(&body).unwrap();
        assert_eq!(
            filings[0].as_ref().unwrap().company_name.as_deref(),
            Some("Nestl\u{e9}")
        );
    }

    #[test]
    fn a_page_that_is_not_the_feed_is_an_error() {
        assert!(read_feed(b"<html><body>Down</body></html>").is_err());
    }
}
