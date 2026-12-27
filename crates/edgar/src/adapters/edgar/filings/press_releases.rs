//! Company-issued press releases from 8-K exhibits (Exhibit 99.1/99.2).

use super::batch::read_each;
use crate::adapters::edgar::build_client;
use crate::adapters::edgar::client::EdgarClient;
use crate::adapters::edgar::filings::sections::html_to_text;
use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::corporate::press_release::PressRelease;
use finance_query_base::models::filings::EdgarFiling;
use finance_query_base::models::filings::filing_index::EdgarFilingIndexItem;

/// Fetch the symbol's most recent 8-K exhibits tagged `EX-99*`, newest first.
pub async fn fetch_press_releases_response(symbol: &str, limit: u32) -> Result<Vec<PressRelease>> {
    let client = build_client()?;
    let cik = client.resolve_cik(symbol).await?;
    let subs = client.submissions(cik).await?;
    let eight_ks: Vec<EdgarFiling> = subs
        .filings
        .map(|f| f.recent)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.form == "8-K")
        .take(limit as usize)
        .collect();

    let releases = read_each(eight_ks, |filing| fetch_one(&client, cik, symbol, filing)).await?;
    Ok(releases.into_iter().flatten().collect())
}

async fn fetch_one(
    client: &EdgarClient,
    cik: u64,
    symbol: &str,
    filing: EdgarFiling,
) -> Result<Option<PressRelease>> {
    let index = client
        .filing_index_under(cik, &filing.accession_number)
        .await?;
    let Some(exhibit) = select_exhibit(&index.directory.item) else {
        return Ok(None);
    };

    let accession_no_dashes = filing.accession_number.replace('-', "");
    let url = format!(
        "https://www.sec.gov/Archives/edgar/data/{cik}/{accession_no_dashes}/{}",
        exhibit.name
    );
    let bytes = client.get_document(&url).await?;
    let text = html_to_text(&String::from_utf8_lossy(&bytes));
    let body = strip_leading_chrome(trim_visible(&text));
    if body.is_empty() {
        return Ok(None);
    }

    Ok(Some(init!(PressRelease {
        symbol: Some(symbol.to_string()),
        published_at: published_at(&filing),
        title: extract_title(&body),
        text: Some(body),
    })))
}

/// The acceptance instant, else the filing date at midnight New York time.
fn published_at(filing: &EdgarFiling) -> Option<i64> {
    filing.acceptance_date_time.or_else(|| {
        filing
            .filing_date?
            .and_hms_opt(0, 0, 0)?
            .and_local_timezone(chrono_tz::America::New_York)
            .single()
            .map(|midnight| midnight.timestamp())
    })
}

/// index.json's `type` field is a file-icon class (e.g. "text.gif"), not the
/// exhibit number, so EX-99 exhibits are identified by filename instead
/// (e.g. "a8-kex991q3202606272026.htm", "msft-ex99_1.htm", "exhibit991.htm").
fn is_ex99_exhibit(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("ex99") || name.contains("ex-99") || name.contains("exhibit99")
}

/// Whether a file is a text document rather than an image or other asset.
fn is_text_document(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".htm", ".html", ".txt"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

/// The sub-number of an EX-99 file name: 1 for `ex99_1`, `ex991`, `ex-99-1`,
/// `ex99d1` or `exhibit991`, and `None` for a plain `ex99`.
fn exhibit_number(name: &str) -> Option<u32> {
    let name = name.to_ascii_lowercase();
    let rest = ["exhibit99", "ex-99", "ex99"]
        .iter()
        .find_map(|marker| name.find(marker).map(|at| &name[at + marker.len()..]))?;
    let rest = rest.strip_prefix(['_', '-', '.', 'd']).unwrap_or(rest);
    let digits: String = rest
        .chars()
        .take_while(char::is_ascii_digit)
        .take(2)
        .collect();
    digits.parse().ok()
}

/// The release is EX-99.1; a bank's larger EX-99.2 is a financial supplement.
/// Lowest exhibit number first, then a plain ex99, the largest file within
/// each, which also passes over an image filed alongside the document.
fn select_exhibit(items: &[EdgarFilingIndexItem]) -> Option<&EdgarFilingIndexItem> {
    items
        .iter()
        .filter(|i| is_ex99_exhibit(&i.name) && is_text_document(&i.name))
        .min_by_key(|i| {
            (
                exhibit_number(&i.name).unwrap_or(u32::MAX),
                std::cmp::Reverse(i.size.unwrap_or(0)),
            )
        })
}

/// Some filers embed the SEC inline-viewer's own chrome (exhibit label,
/// page number, filename) as visible text at the top of the exhibit HTML,
/// ahead of the real headline: skip those lines rather than the content.
fn is_viewer_chrome(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let caption_digits = lower
        .strip_prefix("exhibit ")
        .or_else(|| lower.strip_prefix("ex-"))
        .unwrap_or_default();
    line.chars().all(|c| c.is_ascii_digit())
        || lower.ends_with(".htm")
        || lower.ends_with(".html")
        || lower == "document"
        || (!caption_digits.is_empty()
            && caption_digits
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.'))
}

fn extract_title(text: &str) -> Option<String> {
    text.lines()
        .map(trim_visible)
        .find(|l| !l.is_empty() && !is_viewer_chrome(l))
        .map(str::to_string)
}

/// `line` without surrounding whitespace or zero-width characters, which
/// `str::trim` keeps and some filers use as spacer paragraphs.
fn trim_visible(line: &str) -> &str {
    line.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')
    })
}

/// Drop the inline-viewer chrome lines from the front of the body, not just
/// when picking a title: the same junk otherwise leads every extracted
/// press release's `text`.
fn strip_leading_chrome(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| {
            let trimmed = trim_visible(l);
            !trimmed.is_empty() && !is_viewer_chrome(trimmed)
        })
        .unwrap_or(lines.len());
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_at_falls_back_to_the_filing_date_in_new_york() {
        let filing = |accepted, date| {
            init!(EdgarFiling {
                accession_number: "0000320193-25-000001".to_string(),
                filing_date: chrono::NaiveDate::from_ymd_opt(2025, date, 15),
                report_date: None,
                acceptance_date_time: accepted,
                form: "8-K".to_string(),
                size: None,
                is_xbrl: false,
                is_inline_xbrl: false,
                primary_document: None,
                primary_doc_description: None,
                cik: None,
            })
        };
        assert_eq!(published_at(&filing(Some(42), 1)), Some(42));
        assert_eq!(published_at(&filing(None, 1)), Some(1_736_917_200));
        assert_eq!(published_at(&filing(None, 7)), Some(1_752_552_000));
    }

    #[test]
    fn title_is_the_first_non_empty_line_of_the_exhibit_text() {
        let text = "\n  \nApple Reports Fourth Quarter Results\n\nCUPERTINO, Calif. ...";
        assert_eq!(
            extract_title(text),
            Some("Apple Reports Fourth Quarter Results".to_string())
        );
    }

    #[test]
    fn blank_text_has_no_title() {
        assert_eq!(extract_title("   \n\n  "), None);
    }

    #[test]
    fn title_skips_the_inline_viewers_own_chrome() {
        let text = "EX-99.1\n2\na8-kex991q3202606272026.htm\nEX-99.1\n\nDocument\n\nExhibit 99.1\n\nApple reports third quarter results\n\nCUPERTINO, CALIFORNIA...";
        assert_eq!(
            extract_title(text),
            Some("Apple reports third quarter results".to_string())
        );
    }

    #[test]
    fn strip_leading_chrome_drops_viewer_boilerplate_and_keeps_the_body() {
        let text = "EX-99.1\n2\na8-kex991q3202606272026.htm\nEX-99.1\n\nDocument\n\nExhibit 99.1\n\nApple reports third quarter results\n\nCUPERTINO, CALIFORNIA...";
        assert_eq!(
            strip_leading_chrome(text),
            "Apple reports third quarter results\n\nCUPERTINO, CALIFORNIA..."
        );
    }

    #[test]
    fn zero_width_spacer_lines_are_not_the_title() {
        let text = "\u{200b}\n\n\u{200b}\nCitigroup Reports Fourth Quarter Results\n\nNEW YORK ...";
        assert_eq!(
            extract_title(&strip_leading_chrome(text)).as_deref(),
            Some("Citigroup Reports Fourth Quarter Results")
        );
    }

    #[test]
    fn strip_leading_chrome_is_a_no_op_when_there_is_none() {
        let text = "Apple reports third quarter results\n\nCUPERTINO, CALIFORNIA...";
        assert_eq!(strip_leading_chrome(text), text);
    }

    #[test]
    fn select_exhibit_picks_the_largest_when_multiple_ex99_entries_match() {
        let item = |name: &str, size: u64| {
            init!(EdgarFilingIndexItem {
                name: name.to_string(),
                item_type: "text.gif".to_string(),
                size: Some(size),
            })
        };
        let items = vec![
            item("aapl-ex99_2.htm", 1_200),
            item("aapl-ex99_1.htm", 45_000),
            item("aapl-ex99_1_g1.jpg", 8_000),
        ];
        assert_eq!(
            select_exhibit(&items).map(|i| &i.name),
            Some(&"aapl-ex99_1.htm".to_string())
        );
    }

    #[test]
    fn select_exhibit_skips_an_image_larger_than_the_document() {
        let item = |name: &str, size: u64| {
            init!(EdgarFilingIndexItem {
                name: name.to_string(),
                item_type: "text.gif".to_string(),
                size: Some(size),
            })
        };
        let items = vec![
            item("aapl-ex99_1.htm", 45_000),
            item("aapl-ex99_1_g1.jpg", 380_000),
        ];
        assert_eq!(
            select_exhibit(&items).map(|i| &i.name),
            Some(&"aapl-ex99_1.htm".to_string())
        );
    }

    #[test]
    fn select_exhibit_prefers_the_release_over_a_larger_supplement() {
        let item = |name: &str, size: u64| {
            init!(EdgarFilingIndexItem {
                name: name.to_string(),
                item_type: "text.gif".to_string(),
                size: Some(size),
            })
        };
        let items = vec![
            item("a3q26erfex992supplement.htm", 3_388_051),
            item("a3q26erfexhibit991narrative.htm", 206_054),
        ];
        assert_eq!(
            select_exhibit(&items).map(|i| &i.name),
            Some(&"a3q26erfexhibit991narrative.htm".to_string())
        );
    }

    #[test]
    fn select_exhibit_takes_the_largest_unnumbered_ex99() {
        let item = |name: &str, size: u64| {
            init!(EdgarFilingIndexItem {
                name: name.to_string(),
                item_type: "text.gif".to_string(),
                size: Some(size),
            })
        };
        let items = vec![item("d123ex99.htm", 9_000), item("d123ex99a.htm", 40_000)];
        assert_eq!(
            select_exhibit(&items).map(|i| &i.name),
            Some(&"d123ex99a.htm".to_string())
        );
    }

    #[test]
    fn exhibit_numbers_are_read_from_every_filer_spelling() {
        for (name, number) in [
            ("msft-ex99_1.htm", Some(1)),
            ("a8-kex991q3202606272026.htm", Some(1)),
            ("ex-99-1.htm", Some(1)),
            ("EX-99.1.htm", Some(1)),
            ("d555ex99d2.htm", Some(2)),
            ("exhibit991.htm", Some(1)),
            ("a3q26erfex992supplement.htm", Some(2)),
            ("d123ex99.htm", None),
        ] {
            assert_eq!(exhibit_number(name), number, "{name}");
        }
    }

    #[test]
    fn ex99_exhibit_names_are_recognized_regardless_of_filer_convention() {
        assert!(is_ex99_exhibit("a8-kex991q3202606272026.htm"));
        assert!(is_ex99_exhibit("msft-ex99_1.htm"));
        assert!(is_ex99_exhibit("EX-99.1.htm"));
        assert!(is_ex99_exhibit("exhibit991.htm"));
        assert!(!is_ex99_exhibit("aapl-20260730.htm"));
        assert!(!is_ex99_exhibit("aapl-20260730_g1.jpg"));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_live_press_releases() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let releases = fetch_press_releases_response("AAPL", 10).await.unwrap();
        assert!(!releases.is_empty());
        assert!(releases[0].title.is_some());
        let text = releases[0].text.as_deref().unwrap();
        assert!(!text.starts_with("EX-99"));
        assert_eq!(text.lines().next(), releases[0].title.as_deref());
    }
}
