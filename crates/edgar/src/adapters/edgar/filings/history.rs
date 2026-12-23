//! A company's filings by form and filing date, over its whole EDGAR history.

use crate::adapters::edgar::client::EdgarClient;
use crate::adapters::edgar::{attributed, build_client};
use chrono::NaiveDate;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::filings::{EdgarFiling, EdgarFilingFile};
use futures::stream::{self, StreamExt, TryStreamExt};
use std::cmp::Reverse;
use std::collections::HashSet;

/// History pages requested at once. The shared pace still spaces them.
const CONCURRENCY: usize = 4;

struct Wanted<'a> {
    form: &'a str,
    from: NaiveDate,
    to: NaiveDate,
}

impl<'a> Wanted<'a> {
    fn new(form: &'a str, from: NaiveDate, to: NaiveDate) -> Result<Self> {
        let form = form.trim();
        if form.is_empty() {
            return Err(FinanceError::invalid_parameter("form", "must not be empty"));
        }
        if from > to {
            return Err(FinanceError::invalid_parameter(
                "from",
                format!("{from} is after {to}"),
            ));
        }
        Ok(Self { form, from, to })
    }

    fn matches(&self, filing: &EdgarFiling) -> bool {
        filing.form.eq_ignore_ascii_case(self.form)
            && filing
                .filing_date
                .is_some_and(|date| (self.from..=self.to).contains(&date))
    }

    /// Whether a history page can hold a match. One without dates always can.
    fn overlaps(&self, page: &EdgarFilingFile) -> bool {
        page.filing_from.is_none_or(|from| from <= self.to)
            && page.filing_to.is_none_or(|to| to >= self.from)
    }
}

/// The page's file name, refused unless it is one of `cik`'s own history pages.
fn page_name(page: &EdgarFilingFile, cik: u64) -> Result<&str> {
    page.name
        .as_deref()
        .filter(|name| {
            name.strip_prefix(&format!("CIK{cik:010}-submissions-"))
                .and_then(|rest| rest.strip_suffix(".json"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .ok_or_else(|| {
            FinanceError::response_structure(
                "filings.files.name",
                format!(
                    "{:?} is not a history page of CIK {cik}",
                    page.name.as_deref().unwrap_or_default()
                ),
            )
        })
}

/// Find a company's filings of one form filed from `from` to `to`, both included.
///
/// Reaches back to the company's first EDGAR filing: dates older than the
/// inline list of [`submissions`](crate::adapters::edgar::submissions) cost one more request per older page they
/// touch. Filings come back newest first, and a page that cannot be read fails
/// the call rather than leaving filings out.
///
/// `form` is SEC's exact form name, ignoring case, so `"10-K"` returns neither
/// the amendments filed as `"10-K/A"` nor the older `"10-K405"`. A company
/// that no longer trades has no ticker to resolve; use [`find_filings_under`]
/// with its CIK.
///
/// # Example
///
/// ```no_run
/// use finance_query::{edgar, NaiveDate};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let from = NaiveDate::from_ymd_opt(1995, 1, 1).unwrap();
/// let to = NaiveDate::from_ymd_opt(2000, 12, 31).unwrap();
/// for filing in edgar::find_filings("AAPL", "10-K", from, to).await? {
///     println!("{:?} {}", filing.filing_date, filing.edgar_url());
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error for an empty form, a `from` after `to`, an unknown symbol
/// or a failed request.
pub async fn find_filings(
    symbol: &str,
    form: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<EdgarFiling>> {
    attributed(async {
        let wanted = Wanted::new(form, from, to)?;
        let client = build_client()?;
        let cik = client.resolve_cik(symbol).await?;
        read_history(&client, cik, &wanted).await
    })
    .await
}

/// [`find_filings`] for a filer known by its CIK, listed or not.
///
/// # Errors
///
/// Returns an error for an empty form, a `from` after `to` or a failed request.
pub async fn find_filings_under(
    cik: u64,
    form: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<EdgarFiling>> {
    attributed(async {
        let wanted = Wanted::new(form, from, to)?;
        read_history(&build_client()?, cik, &wanted).await
    })
    .await
}

async fn read_history(
    client: &EdgarClient,
    cik: u64,
    wanted: &Wanted<'_>,
) -> Result<Vec<EdgarFiling>> {
    let submissions = client.submissions(cik).await?;
    let Some(filings) = submissions.filings else {
        return Ok(Vec::new());
    };
    let pages: Vec<&str> = filings
        .files
        .iter()
        .filter(|page| wanted.overlaps(page))
        .map(|page| page_name(page, cik))
        .collect::<Result<_>>()?;
    let older: Vec<Vec<EdgarFiling>> = stream::iter(pages)
        .map(|name| client.older_filings(cik, name))
        .buffered(CONCURRENCY)
        .try_collect()
        .await?;

    let mut seen = HashSet::new();
    let mut found: Vec<EdgarFiling> = filings
        .recent
        .into_iter()
        .chain(older.into_iter().flatten())
        .filter(|filing| wanted.matches(filing))
        .filter(|filing| seen.insert(filing.accession_number.clone()))
        .map(|mut filing| {
            filing.company_name.clone_from(&submissions.name);
            filing
        })
        .collect();
    found.sort_by_key(|filing| Reverse(filing.filing_date));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::edgar::client::EdgarClientBuilder;
    use mockito::{Mock, Server, ServerGuard};
    use serde_json::json;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn columns(rows: &[(&str, &str, &str, &str)]) -> serde_json::Value {
        json!({
            "accessionNumber": rows.iter().map(|r| r.0).collect::<Vec<_>>(),
            "filingDate": rows.iter().map(|r| r.1).collect::<Vec<_>>(),
            "form": rows.iter().map(|r| r.2).collect::<Vec<_>>(),
            "primaryDocument": rows.iter().map(|r| r.3).collect::<Vec<_>>(),
        })
    }

    async fn mock_apple(server: &mut ServerGuard, page_name: &str) {
        server
            .mock("GET", "/submissions/CIK0000320193.json")
            .with_body(
                json!({
                    "cik": "0000320193", "name": "Apple Inc.",
                    "filings": {
                        "recent": columns(&[
                            ("0000320193-24-000123", "2024-11-01", "10-K", "aapl-20240928.htm"),
                            ("0000320193-24-000081", "2024-08-02", "10-Q", "aapl-20240629.htm"),
                            ("0000320193-23-000106", "2023-11-03", "10-K", "aapl-20230930.htm"),
                        ]),
                        "files": [
                            {"name": page_name, "filingCount": 3,
                             "filingFrom": "1994-01-26", "filingTo": "2015-08-18"},
                        ],
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;
    }

    async fn mock_older(server: &mut ServerGuard, times: usize) -> Mock {
        server
            .mock("GET", "/submissions/CIK0000320193-submissions-001.json")
            .with_body(
                columns(&[
                    ("0000320193-23-000106", "2023-11-03", "10-K", "repeat.htm"),
                    ("0000320193-97-000023", "1997-12-05", "10-K", ""),
                    ("0000320193-96-000023", "1996-12-19", "10-K", ""),
                    ("0000320193-96-000018", "1996-08-12", "10-Q", ""),
                ])
                .to_string(),
            )
            .expect(times)
            .create_async()
            .await
    }

    async fn find(
        server: &ServerGuard,
        form: &str,
        from: &str,
        to: &str,
    ) -> Result<Vec<EdgarFiling>> {
        let client = EdgarClientBuilder::new("test@example.com")
            .origin(Some(server.url().into()))
            .build()?;
        read_history(&client, 320193, &Wanted::new(form, day(from), day(to))?).await
    }

    fn accessions(filings: &[EdgarFiling]) -> Vec<&str> {
        filings
            .iter()
            .map(|f| f.accession_number.as_str())
            .collect()
    }

    const PAGE: &str = "CIK0000320193-submissions-001.json";

    #[tokio::test]
    async fn dates_inside_the_recent_list_open_no_older_page() {
        let mut server = Server::new_async().await;
        mock_apple(&mut server, PAGE).await;
        let older = mock_older(&mut server, 0).await;

        let found = find(&server, "10-k", "2023-01-01", "2024-12-31")
            .await
            .unwrap();

        assert_eq!(
            accessions(&found),
            ["0000320193-24-000123", "0000320193-23-000106"]
        );
        assert_eq!(found[0].company_name.as_deref(), Some("Apple Inc."));
        older.assert_async().await;
    }

    #[tokio::test]
    async fn older_dates_read_the_page_that_covers_them_and_link_the_full_text() {
        let mut server = Server::new_async().await;
        mock_apple(&mut server, PAGE).await;
        let older = mock_older(&mut server, 1).await;

        let found = find(&server, "10-K", "1995-01-01", "2000-12-31")
            .await
            .unwrap();

        assert_eq!(
            accessions(&found),
            ["0000320193-97-000023", "0000320193-96-000023"]
        );
        assert_eq!(
            found[0].edgar_url(),
            "https://www.sec.gov/Archives/edgar/data/320193/0000320193-97-000023.txt"
        );
        older.assert_async().await;
    }

    #[tokio::test]
    async fn a_filing_listed_twice_is_returned_once_newest_first() {
        let mut server = Server::new_async().await;
        mock_apple(&mut server, PAGE).await;
        mock_older(&mut server, 1).await;

        let found = find(&server, "10-K", "1990-01-01", "2030-01-01")
            .await
            .unwrap();

        assert_eq!(
            accessions(&found),
            [
                "0000320193-24-000123",
                "0000320193-23-000106",
                "0000320193-97-000023",
                "0000320193-96-000023"
            ]
        );
        assert_eq!(
            found[1].primary_document.as_deref(),
            Some("aapl-20230930.htm")
        );
    }

    #[tokio::test]
    async fn an_unreadable_older_page_fails_the_search_instead_of_shortening_it() {
        let mut server = Server::new_async().await;
        mock_apple(&mut server, PAGE).await;
        server
            .mock("GET", "/submissions/CIK0000320193-submissions-001.json")
            .with_status(503)
            .create_async()
            .await;

        let result = find(&server, "10-K", "1995-01-01", "2024-12-31").await;

        assert!(
            matches!(result, Err(FinanceError::Server { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn a_page_name_outside_the_companys_history_is_refused() {
        for name in ["../other.json", "CIK0000000042-submissions-001.json"] {
            let mut server = Server::new_async().await;
            mock_apple(&mut server, name).await;

            let result = find(&server, "10-K", "1995-01-01", "2000-12-31").await;

            assert!(
                matches!(result, Err(FinanceError::ResponseStructure { .. })),
                "{name}: {result:?}"
            );
        }
    }

    #[test]
    fn an_empty_form_or_reversed_dates_are_refused() {
        let (early, late) = (day("2024-01-01"), day("2024-12-31"));
        for wanted in [
            Wanted::new(" ", early, late),
            Wanted::new("10-K", late, early),
        ] {
            assert!(matches!(wanted, Err(FinanceError::InvalidParameter { .. })));
        }
    }
}
