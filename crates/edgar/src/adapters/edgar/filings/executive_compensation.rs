//! Executive compensation extracted from DEF 14A proxy statements' Summary
//! Compensation Table (Item 402(c) of Regulation S-K), a plain HTML table,
//! not XBRL-tagged, whose exact column set varies by filer (e.g. Apple
//! omits Bonus/Option Awards entirely; some filers add a pension-value
//! column this parser doesn't model). Best-effort: unrecognized columns are
//! ignored rather than failing the row.

use finance_query_base::init;
use std::sync::LazyLock;

use regex::Regex;

use crate::adapters::edgar::build_client;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::corporate::governance::ExecutiveCompensation;
use finance_query_base::support::scrapers::html;

/// Block-level boundaries produce no text-flow separator when tags are
/// stripped, so `Name<br/>Position` or `<div>Stock</div><div>Awards</div>`
/// would otherwise read as one run-on word. Normalizing to a space before
/// extraction fixes every cell at once, for every filer's line-wrap style.
static BLOCK_BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</?(?:br|div|p)(?:\s[^>]*)?/?>").unwrap());

/// A cell holding only footnote markers (e.g. `(3)(4)`) attached to the
/// figure in an adjacent cell, filtered out like the other empty spacer
/// cells these tables pad column widths with.
static FOOTNOTE_MARKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\(\d{1,3}\))+$").unwrap());

/// A bare footnote number in its own cell, dropped only when a row has more
/// cells than columns since a real "0" or "1" figure looks the same.
static BARE_FOOTNOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,2}$").unwrap());

/// A superscript holding only footnote marks, whose digits would otherwise
/// run into the figure or year beside it once tags are stripped.
static SUP_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<sup\b[^>]*>(?:\s|&#160;|&nbsp;|<[^>]*>|[0-9a-z(),*\u{2020}\u{2021}])*?</sup>",
    )
    .unwrap()
});

/// Parenthesised footnote marks leading or trailing a cell's text.
static EDGE_MARKERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\(\d{1,2}\)\s*)+|(?:\s*\(\d{1,2}\))+$").unwrap());

#[derive(Debug, Clone, Copy, PartialEq)]
enum Column {
    Name,
    Year,
    Salary,
    Bonus,
    StockAward,
    OptionAward,
    IncentivePlan,
    OtherComp,
    Total,
    Unknown,
}

fn classify_header(text: &str) -> Column {
    // Stacked block-boundary replacements can leave runs of whitespace
    // (e.g. "Stock  Awards"), which would break a multi-word match.
    let t = text
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if t.contains("name") {
        Column::Name
    } else if t.contains("year") {
        Column::Year
    } else if t.contains("salary") {
        Column::Salary
    } else if t.contains("bonus") {
        Column::Bonus
    } else if t.contains("stock award") {
        Column::StockAward
    } else if t.contains("option award") {
        Column::OptionAward
    } else if t.contains("incentive") {
        Column::IncentivePlan
    } else if t.contains("other") && t.contains("compensation") {
        Column::OtherComp
    } else if t.contains("total") {
        Column::Total
    } else {
        Column::Unknown
    }
}

fn parse_dollar(s: &str) -> Option<f64> {
    let cleaned: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    (!cleaned.is_empty())
        .then(|| cleaned.parse().ok())
        .flatten()
}

/// Non-empty, non-footnote-marker cell text for one `<tr>`, the same
/// "skip the invisible spacer columns" filtering these SEC tables need for
/// both header and data rows.
fn row_cells(row_html: &str) -> Vec<String> {
    html::find_all(row_html, "td")
        .iter()
        .map(|c| cell_text(c.inner))
        .filter(|t| !t.is_empty() && t != "$" && !FOOTNOTE_MARKER.is_match(t))
        .collect()
}

/// A cell's text with its footnote marks removed.
fn cell_text(cell_html: &str) -> String {
    let unmarked = format!("<td>{}</td>", SUP_MARKER.replace_all(cell_html, ""));
    let text = html::find_first(&unmarked, "td").map_or_else(String::new, |c| c.text());
    EDGE_MARKERS.replace_all(text.trim(), "").trim().to_string()
}

/// Index and cells of the first row carrying real content. Some filers open
/// a table with a `<tr>` of self-closing, content-less `<td/>` cells that
/// exist only to hint column widths via CSS. That row precedes the real
/// header and must be skipped, not read as it.
fn first_nonempty_row(rows: &[html::Element<'_>]) -> Option<(usize, Vec<String>)> {
    rows.iter().enumerate().find_map(|(i, r)| {
        let cells = row_cells(r.inner);
        (!cells.is_empty()).then_some((i, cells))
    })
}

/// Find the Summary Compensation Table by header shape rather than by
/// searching for the heading text. The heading phrase also appears in the
/// table of contents and cross-references, none of which precede a table
/// with this column set.
fn find_summary_compensation_table<'a>(page: &'a str) -> Option<html::Element<'a>> {
    html::find_all(page, "table").into_iter().find(|t| {
        let rows = html::find_all(t.inner, "tr");
        let Some((_, header)) = first_nonempty_row(&rows) else {
            return false;
        };
        let columns: Vec<Column> = header.iter().map(|h| classify_header(h)).collect();
        columns.contains(&Column::Name)
            && columns.contains(&Column::Year)
            && columns.contains(&Column::Salary)
    })
}

fn parse_summary_compensation_table(page: &str) -> Result<Vec<ExecutiveCompensation>> {
    let normalized = BLOCK_BREAK.replace_all(page, " ");

    let table = find_summary_compensation_table(&normalized).ok_or_else(|| {
        FinanceError::not_found("no Summary Compensation Table in the DEF 14A filing")
    })?;

    let rows = html::find_all(table.inner, "tr");
    let Some((header_index, header_cells)) = first_nonempty_row(&rows) else {
        return Err(FinanceError::response_structure(
            "table.rows",
            "Summary Compensation Table had no header row",
        ));
    };
    let columns: Vec<Column> = header_cells.iter().map(|h| classify_header(h)).collect();

    let mut out = Vec::new();
    let mut current_name: Option<String> = None;

    for row in rows.iter().skip(header_index + 1) {
        let mut cells = row_cells(row.inner);
        while cells.len() > columns.len() {
            let Some(i) = cells.iter().rposition(|c| BARE_FOOTNOTE.is_match(c)) else {
                break;
            };
            cells.remove(i);
        }
        if cells.is_empty() {
            continue;
        }

        let offset = columns.len().saturating_sub(cells.len());
        if offset > 1 || cells.len() > columns.len() {
            continue;
        }
        if offset == 0 {
            current_name = Some(cells[0].clone());
        }

        let mut comp = init!(ExecutiveCompensation {
            name_and_position: current_name.clone(),
            ..Default::default()
        });
        for (col, cell) in columns[offset..].iter().zip(cells.iter()) {
            match col {
                Column::Year => comp.year = cell.parse().ok(),
                Column::Salary => comp.salary = parse_dollar(cell),
                Column::Bonus => comp.bonus = parse_dollar(cell),
                Column::StockAward => comp.stock_award = parse_dollar(cell),
                Column::OptionAward => comp.option_award = parse_dollar(cell),
                Column::IncentivePlan => comp.incentive_plan_compensation = parse_dollar(cell),
                Column::OtherComp => comp.other_compensation = parse_dollar(cell),
                Column::Total => comp.total = parse_dollar(cell),
                Column::Name | Column::Unknown => {}
            }
        }

        if comp.year.is_some() {
            out.push(comp);
        }
    }

    if out.is_empty() {
        return Err(FinanceError::response_structure(
            "table.rows",
            "Summary Compensation Table had no parseable data rows",
        ));
    }
    Ok(out)
}

/// Fetch canonical executive compensation from the most recent DEF 14A,
/// most recent fiscal year first.
pub async fn fetch_executive_compensation_response(
    symbol: &str,
) -> Result<Vec<ExecutiveCompensation>> {
    let client = build_client()?;
    let cik = client.resolve_cik(symbol).await?;
    let subs = client.submissions(cik).await?;
    let company_name = subs.name.clone();
    let filing = subs
        .filings
        .map(|f| f.recent)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.form == "DEF 14A")
        .find_map(|f| f.primary_document.clone().map(|document| (f, document)));

    let Some((filing, document)) = filing else {
        return Err(FinanceError::symbol_not_found(symbol, "no DEF 14A filing"));
    };

    // Uses the registrant's own CIK, not the accession number's filer-agent
    // prefix. Proxy statements are often filed through a third-party agent.
    let accession_no_dashes = filing.accession_number.replace('-', "");
    let url =
        format!("https://www.sec.gov/Archives/edgar/data/{cik}/{accession_no_dashes}/{document}");
    let bytes = client.get_document(&url).await?;
    let page = String::from_utf8_lossy(&bytes);

    let mut rows = parse_summary_compensation_table(&page).map_err(|e| e.with_symbol(symbol))?;
    for row in &mut rows {
        row.symbol = Some(symbol.to_string());
        row.cik = Some(cik);
        row.company_name = company_name.clone();
        row.filing_date = filing.filing_date;
        row.url = Some(url.clone());
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.year));
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_page(rows: &str) -> String {
        format!(
            r#"<html><body>
            <p>See "Summary Compensation Table" below.</p>
            <table><tr><td>Summary Compensation Table</td><td>12</td></tr></table>
            <table>
            <tr>
            <td><b>Name and Principal Position</b></td>
            <td>&#160;&#160;</td>
            <td><b>Year</b></td>
            <td>&#160;&#160;</td>
            <td><b>Salary</b><br/><b>($)</b></td>
            <td>&#160;&#160;</td>
            <td><b>Stock Awards</b><br/><b>($)</b></td>
            <td>&#160;&#160;</td>
            <td><b>Non-Equity Incentive Plan Compensation</b><br/><b>($)</b></td>
            <td>&#160;&#160;</td>
            <td><b>All Other Compensation</b><br/><b>($)</b></td>
            <td>&#160;&#160;</td>
            <td><b>Total</b><br/><b>($)</b></td>
            </tr>
            {rows}
            </table>
            </body></html>"#
        )
    }

    #[test]
    fn parses_a_full_row_with_name_and_a_continuation_row_without_one() {
        let page = table_page(
            r#"<tr>
            <td rowspan="2">Tim&#160;Cook<br/>Chief Executive Officer</td>
            <td>&#160;</td><td>2025</td><td>&#160;</td><td>3,000,000</td><td>&#160;</td>
            <td>57,535,293</td><td>&#160;</td><td>12,000,000</td><td>&#160;</td>
            <td>1,759,518</td><td>(3)(4)</td><td>74,294,811</td>
            </tr>
            <tr>
            <td>2024</td><td>&#160;</td><td>3,000,000</td><td>&#160;</td>
            <td>58,088,946</td><td>&#160;</td><td>12,000,000</td><td>&#160;</td>
            <td>1,520,856</td><td>&#160;</td><td>74,609,802</td>
            </tr>"#,
        );

        let rows = parse_summary_compensation_table(&page).unwrap();
        assert_eq!(rows.len(), 2);

        let first = &rows[0];
        assert_eq!(
            first.name_and_position.as_deref(),
            Some("Tim\u{a0}Cook Chief Executive Officer")
        );
        assert_eq!(first.year, Some(2025));
        assert_eq!(first.salary, Some(3_000_000.0));
        assert_eq!(first.stock_award, Some(57_535_293.0));
        assert_eq!(first.incentive_plan_compensation, Some(12_000_000.0));
        assert_eq!(first.other_compensation, Some(1_759_518.0));
        assert_eq!(first.total, Some(74_294_811.0));
        assert_eq!(first.bonus, None);
        assert_eq!(first.option_award, None);

        let second = &rows[1];
        assert_eq!(
            second.name_and_position.as_deref(),
            Some("Tim\u{a0}Cook Chief Executive Officer"),
            "continuation row without its own name cell inherits the prior row's name"
        );
        assert_eq!(second.year, Some(2024));
        assert_eq!(second.total, Some(74_609_802.0));
    }

    #[test]
    fn a_page_with_no_matching_table_errors() {
        let page = "<html><body><table><tr><td>unrelated</td></tr></table></body></html>";
        let err = parse_summary_compensation_table(page).unwrap_err();
        assert!(matches!(err, FinanceError::SymbolNotFound { .. }));
    }

    #[test]
    fn extra_columns_this_parser_does_not_model_are_ignored() {
        let page = r#"<html><body>
            <table>
            <tr>
            <td>Name &amp; Principal Position</td><td>Year</td><td>Salary($)</td>
            <td>Change in Pension Value and Non-Qualified Deferred Compensation Earnings</td>
            <td>All Other Compensation($)</td><td>Total ($)</td>
            </tr>
            <tr>
            <td>Jane Doe, CEO</td><td>2025</td><td>1,000,000</td><td>500,000</td>
            <td>10,000</td><td>1,510,000</td>
            </tr>
            </table>
            </body></html>"#;

        let rows = parse_summary_compensation_table(page).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].salary, Some(1_000_000.0));
        assert_eq!(rows[0].other_compensation, Some(10_000.0));
        assert_eq!(rows[0].total, Some(1_510_000.0));
    }

    #[test]
    fn a_leading_column_width_hint_row_is_skipped_not_read_as_the_header() {
        let page = r#"<html><body>
            <table>
            <tr><td style="width:1%"/><td style="width:20%"/><td style="width:10%"/><td style="width:10%"/></tr>
            <tr>
            <td>Name &amp; Principal Position</td><td>Year</td><td>Salary($)</td><td>Total ($)</td>
            </tr>
            <tr>
            <td>Jane Doe, CEO</td><td>2025</td><td>1,000,000</td><td>1,200,000</td>
            </tr>
            </table>
            </body></html>"#;

        let rows = parse_summary_compensation_table(page).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name_and_position.as_deref(), Some("Jane Doe, CEO"));
        assert_eq!(rows[0].salary, Some(1_000_000.0));
        assert_eq!(rows[0].total, Some(1_200_000.0));
    }

    #[test]
    fn a_header_split_across_block_elements_with_irregular_spacing_still_classifies() {
        let page = r#"<html><body>
            <table>
            <tr>
            <td>Name</td><td>Year</td><td>Salary($)</td>
            <td><div>Stock</div>  <div>Awards</div>  ($)</td>
            <td>Total ($)</td>
            </tr>
            <tr>
            <td>Jane Doe, CEO</td><td>2025</td><td>1,000,000</td><td>250,000</td><td>1,250,000</td>
            </tr>
            </table>
            </body></html>"#;

        let rows = parse_summary_compensation_table(page).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].stock_award, Some(250_000.0));
    }

    fn jpm_page(rows: &str) -> String {
        format!(
            r#"<html><body><table>
            <tr>
            <td>Name and principal position</td><td>Year</td><td>Salary</td><td>Bonus</td>
            <td>Stock awards</td><td>Change in pension value</td>
            <td>All other compensation</td><td>Total</td>
            </tr>
            {rows}
            </table></body></html>"#
        )
    }

    #[test]
    fn dollar_sign_cells_and_a_bare_footnote_cell_do_not_shift_columns() {
        let page = jpm_page(
            r#"<tr>
            <td>James Dimon Chairman and CEO</td><td>2025</td>
            <td>$</td><td>1,500,000</td><td>$</td><td>5,000,000</td>
            <td>$</td><td>32,500,000</td><td>$</td><td>44,872</td>
            <td>$</td><td>1,587,852</td><td>6</td><td>$</td><td>40,632,724</td>
            </tr>
            <tr>
            <td>2024</td><td>1,500,000</td><td>5,000,000</td><td>30,000,000</td>
            <td>40,000</td><td>1,400,000</td><td>37,940,000</td>
            </tr>
            <tr>
            <td>2023</td><td>1,500,000</td><td>5,000,000</td><td>28,000,000</td>
            <td>30,000</td><td>1,300,000</td><td>35,830,000</td>
            </tr>"#,
        );

        let rows = parse_summary_compensation_table(&page).unwrap();
        assert_eq!(rows.len(), 3);
        for (row, year) in rows.iter().zip([2025, 2024, 2023]) {
            assert_eq!(row.year, Some(year));
            assert_eq!(
                row.name_and_position.as_deref(),
                Some("James Dimon Chairman and CEO")
            );
            assert_eq!(row.salary, Some(1_500_000.0));
        }
        assert_eq!(rows[0].other_compensation, Some(1_587_852.0));
        assert_eq!(rows[0].total, Some(40_632_724.0));
        assert_eq!(rows[2].total, Some(35_830_000.0));
    }

    #[test]
    fn a_fitting_row_keeps_its_zero_bonus_cell() {
        let page = jpm_page(
            r#"<tr>
            <td>Jane Doe, CEO</td><td>2025</td><td>1,000,000</td><td>0</td>
            <td>2,000,000</td><td>5,000</td><td>10,000</td><td>3,015,000</td>
            </tr>"#,
        );

        let rows = parse_summary_compensation_table(&page).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].bonus, Some(0.0));
        assert_eq!(rows[0].stock_award, Some(2_000_000.0));
        assert_eq!(rows[0].total, Some(3_015_000.0));
    }

    #[test]
    fn parse_dollar_ignores_commas_and_dashes() {
        assert_eq!(parse_dollar("3,000,000"), Some(3_000_000.0));
        assert_eq!(parse_dollar("\u{2014}"), None);
        assert_eq!(parse_dollar(""), None);
    }

    #[test]
    fn footnote_marks_inside_a_cell_are_not_read_as_digits() {
        let cells = row_cells(
            r#"<tr>
            <td>1,759,518(3)</td><td>1,759,518<sup>3</sup></td><td>(3) 1,759,518</td>
            <td>950<sup>(3)</sup></td><td>&#8212;<sup>3</sup></td><td>&#8212;(3)</td>
            <td>2025(1)</td><td>2025<sup>1,2</sup></td><td>4,200 (12)(13)</td>
            <td>(3)(4)</td><td><sup>*</sup></td>
            <td>Tim Cook<sup>(1)</sup> Chief Executive Officer<sup>(2)</sup></td>
            <td><sup>(1)</sup>1,759,518<sup>(2)</sup></td>
            </tr>"#,
        );
        assert_eq!(
            cells,
            [
                "1,759,518",
                "1,759,518",
                "1,759,518",
                "950",
                "\u{2014}",
                "\u{2014}",
                "2025",
                "2025",
                "4,200",
                "Tim Cook Chief Executive Officer",
                "1,759,518"
            ]
        );
        assert_eq!(parse_dollar(&cells[3]), Some(950.0));
        assert_eq!(parse_dollar(&cells[4]), None);
    }

    #[test]
    fn a_footnoted_year_and_figure_still_parse_the_row() {
        let page = table_page(
            r#"<tr>
            <td>Tim&#160;Cook</td><td>2025<sup>(1)</sup></td><td>3,000,000</td>
            <td>57,535,293</td><td>12,000,000</td>
            <td>1,759,518(3)</td><td>74,294,811</td>
            </tr>"#,
        );
        let rows = parse_summary_compensation_table(&page).unwrap();
        assert_eq!(rows[0].year, Some(2025));
        assert_eq!(rows[0].other_compensation, Some(1_759_518.0));
        assert_eq!(rows[0].total, Some(74_294_811.0));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn fetches_apple_compensation_from_live_edgar() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let rows = fetch_executive_compensation_response("AAPL").await.unwrap();
        assert!(
            rows.len() >= 3,
            "expected multiple NEOs, got {}",
            rows.len()
        );

        let cook_2025 = rows
            .iter()
            .find(|r| {
                r.year == Some(2025)
                    && r.name_and_position
                        .as_deref()
                        .is_some_and(|n| n.contains("Cook"))
            })
            .expect("Tim Cook FY2025 row");
        assert_eq!(cook_2025.salary, Some(3_000_000.0));
        assert_eq!(cook_2025.stock_award, Some(57_535_293.0));
        assert_eq!(cook_2025.incentive_plan_compensation, Some(12_000_000.0));
        assert_eq!(cook_2025.other_compensation, Some(1_759_518.0));
        assert_eq!(cook_2025.total, Some(74_294_811.0));
        assert_eq!(cook_2025.cik, Some(320193));

        let cook_2024 = rows
            .iter()
            .find(|r| {
                r.year == Some(2024)
                    && r.name_and_position
                        .as_deref()
                        .is_some_and(|n| n.contains("Cook"))
            })
            .expect("Tim Cook FY2024 continuation row");
        assert_eq!(cook_2024.total, Some(74_609_802.0));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn fetches_huntington_ingalls_compensation_from_live_edgar() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let rows = fetch_executive_compensation_response("HII").await.unwrap();
        assert!(!rows.is_empty());

        let kastner_2025 = rows
            .iter()
            .find(|r| {
                r.year == Some(2025)
                    && r.name_and_position
                        .as_deref()
                        .is_some_and(|n| n.contains("Kastner"))
            })
            .expect("Kastner FY2025 row");
        assert_eq!(kastner_2025.salary, Some(1_303_745.0));
        assert_eq!(kastner_2025.stock_award, Some(8_499_752.0));
        assert_eq!(kastner_2025.incentive_plan_compensation, Some(2_769_000.0));
        assert_eq!(kastner_2025.other_compensation, Some(170_482.0));
        assert_eq!(kastner_2025.total, Some(13_809_406.0));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn fetches_microsoft_compensation_from_live_edgar() {
        let _ = crate::adapters::edgar::init("test@example.com");
        let rows = fetch_executive_compensation_response("MSFT").await.unwrap();
        assert!(!rows.is_empty());

        let nadella_2025 = rows
            .iter()
            .find(|r| {
                r.year == Some(2025)
                    && r.name_and_position
                        .as_deref()
                        .is_some_and(|n| n.contains("Nadella"))
            })
            .expect("Nadella FY2025 row");
        assert_eq!(nadella_2025.salary, Some(2_500_000.0));
        assert_eq!(nadella_2025.bonus, Some(0.0));
        assert_eq!(nadella_2025.stock_award, Some(84_245_496.0));
        assert_eq!(nadella_2025.incentive_plan_compensation, Some(9_555_000.0));
        assert_eq!(nadella_2025.other_compensation, Some(196_294.0));
        assert_eq!(nadella_2025.total, Some(96_496_790.0));
    }

    async fn fetch_from_mock(recent: serde_json::Value, document: &str) -> FinanceError {
        let _ = crate::adapters::edgar::init("test@example.com");
        let mut server = mockito::Server::new_async().await;
        let _tickers = server
            .mock("GET", "/files/company_tickers.json")
            .with_body(r#"{"0":{"cik_str":42,"ticker":"MOCK","title":"Mock Inc"}}"#)
            .create_async()
            .await;
        let _submissions = server
            .mock("GET", "/submissions/CIK0000000042.json")
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "filings": { "recent": recent } }).to_string())
            .create_async()
            .await;
        let _document = server
            .mock(
                "GET",
                "/Archives/edgar/data/42/000000004226000001/proxy.htm",
            )
            .with_body(document)
            .create_async()
            .await;

        crate::adapters::edgar::tests::scoped(
            &server.url(),
            fetch_executive_compensation_response("MOCK"),
        )
        .await
        .unwrap_err()
    }

    #[tokio::test]
    async fn a_filer_without_a_proxy_statement_is_not_found() {
        let err = fetch_from_mock(serde_json::json!({}), "").await;

        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "MOCK"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn a_proxy_statement_without_the_compensation_table_is_not_found() {
        let recent = serde_json::json!({
            "accessionNumber": ["0000000042-26-000001"],
            "filingDate": ["2026-04-01"],
            "form": ["DEF 14A"],
            "primaryDocument": ["proxy.htm"]
        });

        let err = fetch_from_mock(recent, "<html><body>Proxy</body></html>").await;

        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "MOCK"),
            "{err:?}"
        );
    }
}
