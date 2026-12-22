//! New filings as SEC publishes them, from its "latest filings" feed.

use super::client::EdgarClient;
use super::filings::xml::{self, XmlNode};
use super::{endpoints as urls, latin_or_utf8};
use chrono::DateTime;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::filings::EdgarFiling;
use std::collections::{HashSet, VecDeque};
use std::num::NonZeroU64;
use std::time::Duration;
use tokio::time::{Instant, sleep_until};

/// SEC serves at most this many feed entries at once.
const PAGE: usize = 100;

/// Pages read back in one check to reach filings already seen.
const MAX_PAGES: usize = 10;

/// Filings remembered, several times a busy day's count.
const REMEMBERED: usize = 50_000;

/// The shortest wait between checks. Anything faster spends SEC's request
/// limit on a feed that has not changed.
pub(super) const SHORTEST_WAIT: Duration = Duration::from_secs(1);

/// Filings that appeared since the last check, oldest first.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct NewFilings {
    /// One row per company or person on a filing, so a Form 4 comes back for
    /// both the issuer and the insider.
    pub filings: Vec<EdgarFiling>,
    /// Whether other filings may have passed unseen: too many arrived since
    /// the last check, or an entry could not be read.
    /// [`filings_on`](super::filings_on) has the complete list that night.
    pub may_have_missed: bool,
}

/// A running watch on SEC's feed, made by [`watch_filings`](super::watch_filings).
///
/// It checks SEC only while [`next`](Self::next) is awaited. Dropping it stops
/// the watch.
pub struct FilingWatch {
    client: EdgarClient,
    every: Duration,
    next_check: Option<Instant>,
    seen: Seen,
}

type Key = (String, Option<NonZeroU64>);

fn key(filing: &EdgarFiling) -> Key {
    (filing.accession_number.clone(), filing.cik)
}

/// The filings already returned, forgetting the oldest first.
#[derive(Default)]
struct Seen {
    order: VecDeque<Key>,
    keys: HashSet<Key>,
}

impl Seen {
    fn insert(&mut self, key: Key) {
        if self.keys.insert(key.clone()) {
            self.order.push_back(key);
        }
        while self.order.len() > REMEMBERED {
            if let Some(oldest) = self.order.pop_front() {
                self.keys.remove(&oldest);
            }
        }
    }
}

impl FilingWatch {
    pub(super) fn new(client: EdgarClient, every: Duration) -> Self {
        Self {
            client,
            every,
            next_check: None,
            seen: Seen::default(),
        }
    }

    /// Wait for new filings.
    ///
    /// The first call returns the newest 100 entries already on the feed. Each
    /// later one checks at the watch's interval until something new appears,
    /// which overnight and on weekends can take hours.
    ///
    /// # Errors
    ///
    /// Returns an error when a check fails. The watch keeps its place, so
    /// calling `next` again carries on from the last successful check.
    pub async fn next(&mut self) -> Result<NewFilings> {
        loop {
            if let Some(at) = self.next_check {
                sleep_until(at).await;
            }
            self.next_check = Some(Instant::now() + self.every);
            let new = super::attributed(self.check()).await?;
            if !new.filings.is_empty() || new.may_have_missed {
                return Ok(new);
            }
        }
    }

    /// Nothing is remembered until every page is read, so a failed or
    /// abandoned check loses no filing.
    async fn check(&mut self) -> Result<NewFilings> {
        let first_check = self.seen.keys.is_empty();
        let mut taken = HashSet::new();
        let mut filings = Vec::new();
        let mut may_have_missed = false;
        for page in 0..MAX_PAGES {
            let body = self
                .client
                .get_document(&urls::latest_filings(page * PAGE, PAGE))
                .await?;
            let entries = read_feed(&body)?;
            let full = entries.len() >= PAGE;
            let mut reached_seen = false;
            for entry in entries {
                match entry {
                    Some(filing) if self.seen.keys.contains(&key(&filing)) => reached_seen = true,
                    Some(filing) => {
                        if taken.insert(key(&filing)) {
                            filings.push(filing);
                        }
                    }
                    None => may_have_missed = true,
                }
            }
            if first_check || reached_seen || !full {
                break;
            }
            may_have_missed |= page + 1 == MAX_PAGES;
        }
        filings.reverse();
        for filing in &filings {
            self.seen.insert(key(filing));
        }
        Ok(NewFilings {
            filings,
            may_have_missed,
        })
    }
}

/// The feed's entries, newest first, with `None` for one that cannot be read.
fn read_feed(body: &[u8]) -> Result<Vec<Option<EdgarFiling>>> {
    let feed = xml::parse(latin_or_utf8(body).as_bytes())?;
    if feed.name != "feed" {
        return Err(FinanceError::response_structure(
            "feed",
            format!("expected an Atom feed, found <{}>", feed.name),
        ));
    }
    Ok(feed.children_named("entry").map(read_entry).collect())
}

/// An entry's title reads `4 - Apple Inc. (0000320193) (Issuer)`.
fn read_entry(entry: &XmlNode) -> Option<EdgarFiling> {
    let accession_number = entry
        .text_at(&["id"])?
        .rsplit_once("accession-number=")?
        .1
        .to_string();
    super::accession_parts(&accession_number).ok()?;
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
    use super::super::client::EdgarClientBuilder;
    use super::*;
    use chrono::NaiveDate;
    use mockito::{Matcher, Mock, Server, ServerGuard};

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

    /// Filings `newest` down to `oldest`, as the feed lists them.
    fn page(newest: usize, oldest: usize) -> String {
        let entries: Vec<String> = (oldest..=newest)
            .rev()
            .map(|n| entry(n, "8-K - Acme Corp (0000320193) (Filer)"))
            .collect();
        feed(&entries)
    }

    async fn serve(server: &mut ServerGuard, start: usize, body: String) -> Mock {
        server
            .mock("GET", "/cgi-bin/browse-edgar")
            .match_query(Matcher::UrlEncoded("start".into(), start.to_string()))
            .with_body(body)
            .create_async()
            .await
    }

    fn watch(server: &ServerGuard) -> FilingWatch {
        let client = EdgarClientBuilder::new("test@example.com")
            .origin(Some(server.url().into()))
            .build()
            .unwrap();
        FilingWatch::new(client, Duration::from_millis(20))
    }

    fn numbers(new: &NewFilings) -> Vec<usize> {
        new.filings
            .iter()
            .map(|f| f.accession_number[14..].parse().unwrap())
            .collect()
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
        assert!(filings[2].is_none());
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

    #[tokio::test]
    async fn only_filings_not_seen_before_come_back_oldest_first() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, page(3, 1)).await;
        let mut watch = watch(&server);
        assert_eq!(numbers(&watch.next().await.unwrap()), [1, 2, 3]);

        first.remove_async().await;
        serve(&mut server, 0, page(5, 2)).await;
        let new = watch.next().await.unwrap();

        assert_eq!(numbers(&new), [4, 5]);
        assert!(!new.may_have_missed);
    }

    #[tokio::test]
    async fn one_filing_comes_back_for_each_company_on_it() {
        let mut server = Server::new_async().await;
        let body = feed(&[
            entry(1, "4 - Acme Corp (0000320193) (Issuer)"),
            entry(1, "4 - DOE JANE (0000000042) (Reporting)"),
        ]);
        serve(&mut server, 0, body).await;
        assert_eq!(watch(&server).next().await.unwrap().filings.len(), 2);
    }

    #[tokio::test]
    async fn a_rush_is_read_back_to_the_last_filing_seen() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, page(10, 1)).await;
        let mut watch = watch(&server);
        watch.next().await.unwrap();

        first.remove_async().await;
        serve(&mut server, 0, page(160, 61)).await;
        serve(&mut server, 100, page(60, 1)).await;
        let new = watch.next().await.unwrap();

        assert_eq!(numbers(&new), (11..=160).collect::<Vec<_>>());
        assert!(!new.may_have_missed);
    }

    #[tokio::test]
    async fn a_rush_too_big_to_read_back_says_so() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, page(1, 1)).await;
        let mut watch = watch(&server);
        watch.next().await.unwrap();

        first.remove_async().await;
        for n in 0..MAX_PAGES {
            let newest = 5_000 - n * PAGE;
            serve(&mut server, n * PAGE, page(newest, newest - PAGE + 1)).await;
        }
        let new = watch.next().await.unwrap();

        assert_eq!(new.filings.len(), MAX_PAGES * PAGE);
        assert!(new.may_have_missed);
    }

    #[tokio::test]
    async fn a_failed_check_loses_nothing() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, page(100, 1)).await;
        let mut watch = watch(&server);
        watch.next().await.unwrap();

        first.remove_async().await;
        serve(&mut server, 0, page(250, 151)).await;
        let failing = server
            .mock("GET", "/cgi-bin/browse-edgar")
            .match_query(Matcher::UrlEncoded("start".into(), "100".into()))
            .with_status(503)
            .create_async()
            .await;
        assert!(watch.next().await.is_err());

        failing.remove_async().await;
        serve(&mut server, 100, page(150, 51)).await;
        let new = watch.next().await.unwrap();
        assert_eq!(numbers(&new), (101..=250).collect::<Vec<_>>());
    }

    #[test]
    fn the_oldest_filings_are_forgotten_first() {
        let mut seen = Seen::default();
        for n in 0..=REMEMBERED {
            seen.insert((n.to_string(), None));
        }
        assert_eq!(seen.keys.len(), REMEMBERED);
        assert!(!seen.keys.contains(&("0".to_string(), None)));
        assert!(seen.keys.contains(&("1".to_string(), None)));
    }
}
