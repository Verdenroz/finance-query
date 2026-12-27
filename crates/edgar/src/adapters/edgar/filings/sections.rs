//! Sectioned filing text and risk factors from 10-K/8-K HTML documents.
//! Heuristic heading detection; returns best-effort results on malformed filings.

use chrono::NaiveDate;
use finance_query_base::init;
use std::sync::LazyLock;

use regex::Regex;

use crate::adapters::edgar::client::EdgarClient;
use crate::adapters::edgar::{accession_parts, build_client};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::filings::{
    EdgarFilingIndex, FilingSection, FilingSectionForm, RiskFactor,
};

/// Block-level tags become line breaks; inline tags are stripped without breaks
/// to keep words split across them adjacent.
static BLOCK_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)</?(?:p|div|tr|li|br|table|h[1-6])(?:\s[^>]*)?/?>").unwrap()
});

/// Markup with no visible text, including the hidden inline XBRL header that
/// carries a filing's dei facts.
static NON_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<script\b[^>]*>.*?</script>|<style\b[^>]*>.*?</style>|<ix:header\b[^>]*>.*?</ix:header>",
    )
    .unwrap()
});

static ANY_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<[^>]+>").unwrap());

/// Matches 10-K/10-Q item headings at line start, handling varied title placement.
static TEN_K_ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?mi)^[ \t]*item[ \t]+(\d{1,2}[a-c]?)\b").unwrap());

/// Matches an 8-K item heading ("Item 5.02", "ITEM 9.01").
static EIGHT_K_ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?mi)^[ \t]*item[ \t]+(\d{1,2}\.\d{2})\b").unwrap());

/// Matches an exhibit filename ("ex99_1.htm", "a8-kex991...htm",
/// "exhibit991.htm"). The directory listing's `type` field is a file-icon
/// class, not the exhibit number, so exhibits are excluded by filename
/// instead.
static EXHIBIT_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)ex(?:hibit)?[-_]?\d").unwrap());

/// An inline XBRL primary document ("trex-20260930.htm"). A ticker ending in
/// "ex" makes these look like exhibits to [`EXHIBIT_NAME`].
static INLINE_XBRL_PRIMARY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[a-z]+-\d{8}\.html?$").unwrap());

/// Matches SEC's auto-generated per-fact XBRL viewer pages ("R1.htm",
/// "R23.htm"). These can be larger than the actual filed document.
static XBRL_VIEWER_PAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^r\d+\.html?$").unwrap());

/// Numeric HTML entities (e.g. `&#8212;`, `&#x2014;`). Filed HTML leans on
/// these for curly quotes and dashes far more than the named entities below.
static NUMERIC_ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)&#(x[0-9a-f]+|[0-9]+);").unwrap());

/// Flatten filing HTML to plain text with block tags as line breaks for heading extraction.
pub(super) fn html_to_text(html: &str) -> String {
    let no_script = NON_TEXT.replace_all(html, "");
    let with_breaks = BLOCK_TAG.replace_all(&no_script, "\n");
    let flat = ANY_TAG.replace_all(&with_breaks, "");
    decode_entities(&flat)
}

fn decode_entities(text: &str) -> String {
    let named = text
        .replace("&nbsp;", " ")
        .replace("&rsquo;", "'")
        .replace("&lsquo;", "'")
        .replace("&rdquo;", "\"")
        .replace("&ldquo;", "\"")
        .replace("&mdash;", "-")
        .replace("&ndash;", "-")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    NUMERIC_ENTITY
        .replace_all(&named, |caps: &regex::Captures| {
            let code = &caps[1];
            let codepoint = code
                .strip_prefix('x')
                .or_else(|| code.strip_prefix('X'))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| code.parse().ok());
            codepoint
                .and_then(char::from_u32)
                .map(String::from)
                .unwrap_or_else(|| caps[0].to_string())
        })
        // A non-breaking space, written `&#160;` or as the raw character, is
        // the usual gap in "Item 1A." headings; the heading patterns match on
        // plain spaces.
        .replace('\u{a0}', " ")
}

fn heading_matches(text: &str, heading: &Regex) -> Vec<(String, usize)> {
    heading
        .captures_iter(text)
        .map(|c| {
            let label = c.get(1).unwrap().as_str().to_uppercase();
            (label, c.get(0).unwrap().start())
        })
        .collect()
}

/// Keep only the last occurrence of each item label (real section after TOC).
fn last_occurrence_per_label(matches: Vec<(String, usize)>) -> Vec<(String, usize)> {
    use std::collections::HashMap;
    let mut last: HashMap<String, usize> = HashMap::new();
    for (label, start) in matches {
        last.insert(label, start);
    }
    let mut out: Vec<(String, usize)> = last.into_iter().collect();
    out.sort_by_key(|(_, start)| *start);
    out
}

/// Neutral names for the items other providers also key by name; the rest stay `item_*`.
fn section_key(label: &str) -> String {
    match label {
        "1A" => "risk_factors".to_string(),
        "7" => "mdna".to_string(),
        _ => format!("item_{}", label.to_lowercase().replace('.', "_")),
    }
}

fn slice_sections(text: &str, heading: &Regex) -> Vec<FilingSection> {
    let matches = last_occurrence_per_label(heading_matches(text, heading));
    matches
        .iter()
        .enumerate()
        .map(|(i, (label, start))| {
            let heading_end = text[*start..]
                .find('\n')
                .map(|off| start + off)
                .unwrap_or(text.len());
            let content_end = matches.get(i + 1).map(|(_, s)| *s).unwrap_or(text.len());
            let content = text[heading_end..content_end].trim();
            init!(FilingSection {
                section: Some(section_key(label)),
                content: (!content.is_empty()).then(|| content.to_string()),
            })
        })
        .collect()
}

fn primary_document_name(
    index: &finance_query_base::models::filings::EdgarFilingIndex,
) -> Option<String> {
    index
        .directory
        .item
        .iter()
        .filter(|i| {
            let name = i.name.to_lowercase();
            (name.ends_with(".htm") || name.ends_with(".html"))
                && (INLINE_XBRL_PRIMARY.is_match(&name) || !EXHIBIT_NAME.is_match(&name))
                && !XBRL_VIEWER_PAGE.is_match(&name)
        })
        .max_by_key(|i| i.size.unwrap_or(0))
        .map(|i| i.name.clone())
}

/// The filing's index under `symbol`'s folder, or `None` when the symbol is
/// unknown to EDGAR or its folder has no such filing.
async fn index_under_symbol(
    client: &EdgarClient,
    symbol: &str,
    accession_number: &str,
) -> Result<Option<(String, EdgarFilingIndex)>> {
    let cik = match client.resolve_cik(symbol).await {
        Ok(cik) => cik,
        Err(FinanceError::SymbolNotFound { .. }) => return Ok(None),
        Err(err) => return Err(err),
    };
    match client.filing_index_under(cik, accession_number).await {
        Ok(index) => Ok(Some((cik.to_string(), index))),
        Err(FinanceError::SymbolNotFound { .. }) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Fetch one filing's sections from the accession's filer folder, or from
/// `symbol`'s folder when the filer folder has no such filing.
pub async fn fetch_filing_sections_response(
    symbol: Option<&str>,
    accession_number: &str,
    form: FilingSectionForm,
) -> Result<Vec<FilingSection>> {
    let client = build_client()?;
    let (filer, accession_no_dashes) = accession_parts(accession_number)?;
    let (cik, index) = match client.filing_index(accession_number).await {
        Ok(index) => (filer, index),
        Err(missing @ FinanceError::SymbolNotFound { .. }) => {
            let under_symbol = match symbol {
                Some(symbol) => index_under_symbol(&client, symbol, accession_number).await?,
                None => None,
            };
            under_symbol.ok_or(missing)?
        }
        Err(err) => return Err(err),
    };

    let (form_str, heading) = match form {
        FilingSectionForm::TenK => ("10-K", &*TEN_K_ITEM),
        FilingSectionForm::EightK => ("8-K", &*EIGHT_K_ITEM),
        other => {
            return Err(FinanceError::invalid_parameter(
                "form",
                format!("filing sections are not available for {other:?}"),
            ));
        }
    };
    let filename = primary_document_name(&index).ok_or_else(|| {
        FinanceError::response_structure(
            "directory.item",
            format!("no primary {form_str} document found for {accession_number}"),
        )
    })?;

    let url =
        format!("https://www.sec.gov/Archives/edgar/data/{cik}/{accession_no_dashes}/{filename}");
    let bytes = client.get_document(&url).await?;
    let text = html_to_text(&String::from_utf8_lossy(&bytes));

    Ok(slice_sections(&text, heading))
}

/// Split text into risk factors on heading-shaped lines; fallback to one factor with full text.
fn split_risk_factors(content: &str, filing_date: Option<NaiveDate>) -> Vec<RiskFactor> {
    fn looks_like_heading(line: &str) -> bool {
        let len = line.chars().count();
        (10..140).contains(&len)
            && !line.ends_with(['.', ',', ';'])
            && line.chars().next().is_some_and(char::is_uppercase)
    }

    let mut factors = Vec::new();
    let mut title: Option<String> = None;
    let mut body = String::new();

    for line in content.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if looks_like_heading(line) {
            if title.is_some() || !body.is_empty() {
                factors.push(init!(RiskFactor {
                    title: title.take(),
                    text: (!body.is_empty()).then(|| body.trim().to_string()),
                    category: None,
                    filing_date,
                }));
                body.clear();
            }
            title = Some(line.to_string());
        } else {
            if !body.is_empty() {
                body.push(' ');
            }
            body.push_str(line);
        }
    }
    if title.is_some() || !body.is_empty() {
        factors.push(init!(RiskFactor {
            title,
            text: (!body.is_empty()).then(|| body.trim().to_string()),
            category: None,
            filing_date,
        }));
    }
    factors
}

/// Fetch risk factors from a symbol's most recent 10-K.
pub async fn fetch_risk_factors_response(symbol: &str) -> Result<Vec<RiskFactor>> {
    let client = build_client()?;
    let cik = client.resolve_cik(symbol).await?;
    let subs = client.submissions(cik).await?;
    let filing = subs
        .filings
        .map(|f| f.recent)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.form == "10-K")
        .find_map(|f| f.primary_document.clone().map(|document| (f, document)));

    let Some((filing, document)) = filing else {
        return Err(FinanceError::symbol_not_found(
            symbol,
            format!("{symbol} has no 10-K filing on EDGAR"),
        ));
    };

    let accession_no_dashes = filing.accession_number.replace('-', "");
    let url =
        format!("https://www.sec.gov/Archives/edgar/data/{cik}/{accession_no_dashes}/{document}");
    let bytes = client.get_document(&url).await?;
    let text = html_to_text(&String::from_utf8_lossy(&bytes));

    let risk_section = slice_sections(&text, &TEN_K_ITEM)
        .into_iter()
        .find(|s| s.section.as_deref() == Some("risk_factors"));

    Ok(match risk_section.and_then(|s| s.content) {
        Some(content) => split_risk_factors(&content, filing.filing_date),
        None => Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text_skips_the_hidden_inline_xbrl_header() {
        let html = r#"<div style="display:none"><ix:header><ix:hidden>false0000831001</ix:hidden></ix:header></div><p>Microsoft Announces Results</p>"#;
        assert_eq!(html_to_text(html).trim(), "Microsoft Announces Results");
    }

    #[test]
    fn block_tags_become_breaks_inline_tags_stay_adjacent() {
        let html = "<html><body><p><span>Item 1A.</span> <span>Risk Factors</span></p>\
                     <p>We face intense competition.</p></body></html>";
        let text = html_to_text(html);
        assert!(text.contains("Item 1A. Risk Factors"));
        assert!(text.contains("We face intense competition."));
    }

    #[test]
    fn entities_decode() {
        assert_eq!(
            decode_entities("Tom&#39;s &amp; Jerry&nbsp;Co."),
            "Tom's & Jerry Co."
        );
    }

    #[test]
    fn primary_document_ignores_exhibits_and_xbrl_viewer_pages() {
        use finance_query_base::models::filings::EdgarFilingIndex;
        use finance_query_base::models::filings::filing_index::{
            EdgarFilingIndexDirectory, EdgarFilingIndexItem,
        };

        let item = |name: &str, size: u64| {
            init!(EdgarFilingIndexItem {
                name: name.to_string(),
                item_type: "text.gif".to_string(),
                size: Some(size),
            })
        };
        let index = init!(EdgarFilingIndex {
            directory: init!(EdgarFilingIndexDirectory {
                item: vec![
                    item("a8-kex991q3202606272026.htm", 173_484),
                    item("exhibit991.htm", 120_000),
                    item("aapl-20260730.htm", 38_350),
                    item("R1.htm", 55_284),
                ],
            }),
        });
        assert_eq!(
            primary_document_name(&index),
            Some("aapl-20260730.htm".to_string())
        );
    }

    #[test]
    fn a_heading_spaced_with_a_non_breaking_space_is_a_section() {
        let html = "<p>Item&#160;1A.&#160;Risk Factors</p><p>Competition is intense.</p>\
                    <p>ITEM\u{a0}7. Management's Discussion</p><p>Revenue grew.</p>";
        let sections = slice_sections(&html_to_text(html), &TEN_K_ITEM);
        let keys: Vec<_> = sections
            .iter()
            .filter_map(|s| s.section.as_deref())
            .collect();
        assert_eq!(keys, ["risk_factors", "mdna"]);
        assert_eq!(
            sections[0].content.as_deref(),
            Some("Competition is intense.")
        );
    }

    #[test]
    fn numeric_entities_decode_decimal_and_hex() {
        assert_eq!(
            decode_entities("Tim Cook&#8217;s &#8220;record&#8221; quarter&#8212;strong"),
            "Tim Cook\u{2019}s \u{201c}record\u{201d} quarter\u{2014}strong"
        );
        assert_eq!(decode_entities("&#x2014;"), "\u{2014}");
    }

    #[test]
    fn last_occurrence_wins_over_a_table_of_contents_entry() {
        let text = "Item 1A. Risk Factors .......... 12\n\
                     \n\
                     Item 1A. Risk Factors\n\
                     Our business faces many risks.\n\
                     Item 2. Properties\n\
                     We lease office space.\n";
        let sections = slice_sections(text, &TEN_K_ITEM);
        let risk = sections
            .iter()
            .find(|s| s.section.as_deref() == Some("risk_factors"))
            .unwrap();
        assert_eq!(
            risk.content.as_deref(),
            Some("Our business faces many risks.")
        );
    }

    #[test]
    fn ten_k_items_use_neutral_names_where_one_exists() {
        let text = "Item 1. Business\nWe make phones.\n\
                     Item 1A. Risk Factors\nCompetition.\n\
                     Item 7. Management's Discussion and Analysis\nRevenue grew.\n\
                     Item 7A. Market Risk\nRates.\n";
        let keys: Vec<_> = slice_sections(text, &TEN_K_ITEM)
            .into_iter()
            .filter_map(|s| s.section)
            .collect();
        assert_eq!(keys, ["item_1", "risk_factors", "mdna", "item_7a"]);
    }

    #[test]
    fn eight_k_items_use_dotted_labels() {
        let text = "Item 5.02. Departure of Directors\n\
                     Jane Doe resigned as CFO.\n\
                     Item 9.01. Financial Statements and Exhibits\n\
                     See attached exhibits.\n";
        let sections = slice_sections(text, &EIGHT_K_ITEM);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].section.as_deref(), Some("item_5_02"));
        assert_eq!(sections[1].section.as_deref(), Some("item_9_01"));
    }

    #[test]
    fn risk_factors_split_on_heading_shaped_lines() {
        let content = "Risks Related to Our Business\n\
                        We face intense competition from larger rivals.\n\
                        Our margins may decline as a result.\n\
                        Our Supply Chain Is Concentrated\n\
                        A single supplier accounts for most of our inventory.\n";
        let factors =
            split_risk_factors(content, Some(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()));
        assert_eq!(factors.len(), 2);
        assert_eq!(
            factors[0].title.as_deref(),
            Some("Risks Related to Our Business")
        );
        assert_eq!(
            factors[0].text.as_deref(),
            Some(
                "We face intense competition from larger rivals. Our margins may decline as a result."
            )
        );
        assert_eq!(factors[0].filing_date, NaiveDate::from_ymd_opt(2026, 2, 1));
        assert_eq!(
            factors[1].title.as_deref(),
            Some("Our Supply Chain Is Concentrated")
        );
    }

    #[test]
    fn a_ticker_ending_in_ex_is_still_the_primary_document() {
        use finance_query_base::models::filings::EdgarFilingIndex;
        use finance_query_base::models::filings::filing_index::{
            EdgarFilingIndexDirectory, EdgarFilingIndexItem,
        };

        let item = |name: &str, size: u64| {
            init!(EdgarFilingIndexItem {
                name: name.to_string(),
                item_type: "text.gif".to_string(),
                size: Some(size),
            })
        };
        for primary in ["trex-20260930.htm", "wex-20261231.htm", "flex-20260331.htm"] {
            let index = init!(EdgarFilingIndex {
                directory: init!(EdgarFilingIndexDirectory {
                    item: vec![
                        item("ex31-1.htm", 20_000),
                        item(primary, 900_000),
                        item("trex-20260930xex321.htm", 1_200_000),
                        item("ex99-20260930.htm", 1_500_000),
                    ],
                }),
            });
            assert_eq!(primary_document_name(&index), Some(primary.to_string()));
        }
    }

    #[test]
    fn risk_factors_without_heading_shaped_lines_fall_back_to_one_factor() {
        let content = "This is a single long paragraph with no clear sub-headings, \
                        just prose that keeps going and going about risk in general.";
        let factors = split_risk_factors(content, None);
        assert_eq!(factors.len(), 1);
        assert_eq!(factors[0].title, None);
        assert_eq!(factors[0].text.as_deref(), Some(content));
    }
}
