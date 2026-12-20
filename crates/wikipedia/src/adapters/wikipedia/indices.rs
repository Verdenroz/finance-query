//! Index-constituent table scraping.
//!
//! Only `MajorIndex::Sp500`'s Wikipedia article carries an inline
//! constituents table (`table#constituents`, confirmed against the live
//! page). The Nasdaq-100 and Dow Jones articles list their components only
//! inside a navbox template at the bottom of the page (ticker links grouped
//! by sector, no headquarters/CIK/founding-year columns), a meaningfully
//! different and thinner shape not worth a bespoke parser for. Both stay
//! `NotSupported` here rather than shipping a fragile navbox scrape.
//! Constituent changes are similarly S&P-500-only, scraped from a separate
//! article ("Historical components of the S&P 500") whose `table#changes`
//! tracks additions/removals.

use finance_query_base::NaiveDate;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::indices::{IndexConstituent, IndexConstituentChange, MajorIndex};
use finance_query_base::support::common::dates::parse_date;
use finance_query_base::support::common::numbers::parse_cik;
use finance_query_base::support::scrapers::html;

const SP500_ARTICLE: &str = "List_of_S%26P_500_companies";
const SP500_CHANGES_ARTICLE: &str = "Historical_components_of_the_S%26P_500";

pub(crate) async fn fetch_index_constituents_response(
    index: MajorIndex,
) -> Result<Vec<IndexConstituent>> {
    match index {
        MajorIndex::Sp500 => {
            let page = super::client()?.page_html(SP500_ARTICLE).await?;
            parse_sp500_constituents(&page)
        }
        _ => Err(finance_query_base::providers::Operation::IndexConstituents
            .not_supported(finance_query_base::Provider::Wikipedia)),
    }
}

pub(crate) async fn fetch_index_constituent_changes_response(
    index: MajorIndex,
) -> Result<Vec<IndexConstituentChange>> {
    match index {
        MajorIndex::Sp500 => {
            let page = super::client()?.page_html(SP500_CHANGES_ARTICLE).await?;
            parse_sp500_changes(&page)
        }
        _ => Err(
            finance_query_base::providers::Operation::IndexConstituentChanges
                .not_supported(finance_query_base::Provider::Wikipedia),
        ),
    }
}

/// Header row of the S&P 500 constituents table, in the column order the
/// row parser reads.
const SP500_CONSTITUENT_HEADERS: [&str; 8] = [
    "Symbol",
    "Security",
    "GICS Sector",
    "GICS Sub-Industry",
    "Headquarters Location",
    "Date added",
    "CIK",
    "Founded",
];

fn has_constituent_headers(table: &str) -> bool {
    let headers: Vec<String> = html::find_all(table, "th")
        .iter()
        .map(|th| th.text().split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    headers.starts_with(&SP500_CONSTITUENT_HEADERS.map(String::from))
}

fn parse_sp500_constituents(page: &str) -> Result<Vec<IndexConstituent>> {
    let table = html::find_all(page, "table")
        .into_iter()
        .find(|t| has_constituent_headers(t.inner))
        .ok_or_else(|| {
            FinanceError::response_structure(
                "table",
                "no table on the S&P 500 Wikipedia page has the constituents header columns",
            )
        })?;

    let constituents: Vec<IndexConstituent> = html::find_all(table.inner, "tr")
        .into_iter()
        .filter_map(|row| {
            let cells = html::find_all(row.inner, "td");
            (cells.len() >= 8).then(|| {
                let text: Vec<String> = cells.iter().map(|c| c.text().trim().to_string()).collect();
                init!(IndexConstituent {
                    symbol: text[0].clone(),
                    name: non_empty(&text[1]),
                    sector: non_empty(&text[2]),
                    sub_sector: non_empty(&text[3]),
                    headquarters: non_empty(&text[4]),
                    date_first_added: parse_date(&text[5]),
                    cik: parse_cik(&text[6]),
                    founded: non_empty(&text[7]),
                })
            })
        })
        .collect();

    if constituents.is_empty() {
        return Err(FinanceError::response_structure(
            "table.rows",
            "S&P 500 constituents table had no data rows",
        ));
    }
    Ok(constituents)
}

/// Date, added ticker and security, removed ticker and security, reason.
const CHANGE_COLUMNS: usize = 6;

fn parse_sp500_changes(page: &str) -> Result<Vec<IndexConstituentChange>> {
    let table = html::find_all(page, "table")
        .into_iter()
        .find(|t| t.attr("id").as_deref() == Some("changes"))
        .ok_or_else(|| {
            FinanceError::response_structure(
                "table#changes",
                "no constituent-changes table found on the historical S&P 500 Wikipedia page",
            )
        })?;

    // Rows that share a date (or a reason) span those cells across several
    // `<tr>`s, so later rows carry fewer `<td>`s. Each column remembers a
    // spanning cell's text and how many more rows it covers.
    let mut carried: Vec<Option<(String, usize)>> = vec![None; CHANGE_COLUMNS];
    let mut changes = Vec::new();
    for row in html::find_all(table.inner, "tr") {
        let cells = html::find_all(row.inner, "td");
        if cells.is_empty() {
            continue;
        }
        let mut cells = cells.iter();
        let mut text: Vec<String> = Vec::with_capacity(CHANGE_COLUMNS);
        for carry in &mut carried {
            if let Some((value, remaining)) = carry.as_mut().filter(|(_, left)| *left > 0) {
                text.push(value.clone());
                *remaining -= 1;
                continue;
            }
            let Some(cell) = cells.next() else { break };
            let value = cell.text().trim().to_string();
            let span = cell
                .attr("rowspan")
                .and_then(|span| span.trim().parse::<usize>().ok())
                .unwrap_or(1);
            *carry = (span > 1).then(|| (value.clone(), span - 1));
            text.push(value);
        }
        if text.len() < CHANGE_COLUMNS {
            continue;
        }
        changes.push(init!(IndexConstituentChange {
            date: parse_wiki_date(&text[0]),
            added_symbol: non_empty(&text[1]),
            added_security: non_empty(&text[2]),
            removed_symbol: non_empty(&text[3]),
            removed_security: non_empty(&text[4]),
            reason: non_empty(&text[5]),
        }));
    }

    if changes.is_empty() {
        return Err(FinanceError::response_structure(
            "table#changes.rows",
            "S&P 500 changes table had no data rows",
        ));
    }
    Ok(changes)
}

/// Parse a `"Month D, YYYY"` date (e.g. `"August 5, 2026"`).
fn parse_wiki_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%B %d, %Y").ok()
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_page() -> String {
        format!(
            r#"<html><body>
            <table class="wikitable sortable" id="constituents">
            <tbody><tr>
            <th>Symbol</th><th>Security</th><th>GICS Sector</th><th>GICS Sub-Industry</th>
            <th>Headquarters Location</th><th>Date added</th><th>CIK</th><th>Founded</th>
            </tr>
            <tr>
            <td><a href="/wiki/3M">MMM</a></td>
            <td><a href="/wiki/3M">3M</a></td>
            <td>Industrials</td>
            <td>Industrial Conglomerates</td>
            <td><a href="/wiki/Saint_Paul">Saint Paul, Minnesota</a></td>
            <td>1957-03-04</td>
            <td>0000066740</td>
            <td>1902</td>
            </tr>
            </tbody></table>
            {}
            </body></html>"#,
            "<table><tr><td>unrelated</td></tr></table>"
        )
    }

    #[test]
    fn constituents_table_parses_into_rows_skipping_the_header() {
        let constituents = parse_sp500_constituents(&fixture_page()).unwrap();
        assert_eq!(constituents.len(), 1);
        let mmm = &constituents[0];
        assert_eq!(mmm.symbol, "MMM");
        assert_eq!(mmm.name.as_deref(), Some("3M"));
        assert_eq!(mmm.sector.as_deref(), Some("Industrials"));
        assert_eq!(mmm.sub_sector.as_deref(), Some("Industrial Conglomerates"));
        assert_eq!(mmm.headquarters.as_deref(), Some("Saint Paul, Minnesota"));
        assert_eq!(mmm.date_first_added, NaiveDate::from_ymd_opt(1957, 3, 4));
        assert_eq!(mmm.cik, Some(66740));
        assert_eq!(mmm.founded.as_deref(), Some("1902"));
    }

    const LIVE_TABLE: &str =
        include_str!("../../../../../tests/fixtures/wikipedia/sp500_constituents.html");

    #[test]
    fn constituents_table_is_found_by_its_headers_not_its_position() {
        let decoy = "<table><tr><th>Ticker</th></tr><tr>\
            <td>a</td><td>b</td><td>c</td><td>d</td><td>e</td><td>f</td><td>g</td><td>h</td>\
            </tr></table>";
        let constituents = parse_sp500_constituents(&format!("{decoy}{LIVE_TABLE}")).unwrap();
        let symbols: Vec<&str> = constituents.iter().map(|c| c.symbol.as_str()).collect();
        assert_eq!(symbols, ["MMM", "AOS"]);
        assert_eq!(
            constituents[1].headquarters.as_deref(),
            Some("Milwaukee, Wisconsin")
        );
    }

    #[test]
    fn reordered_constituent_columns_are_a_structure_error() {
        let reordered = LIVE_TABLE.replacen("Security", "Name", 1);
        assert!(matches!(
            parse_sp500_constituents(&reordered),
            Err(FinanceError::ResponseStructure { .. })
        ));
    }

    #[test]
    fn a_page_with_no_table_errors() {
        let err = parse_sp500_constituents("<html><body>no tables here</body></html>").unwrap_err();
        assert!(matches!(err, FinanceError::ResponseStructure { .. }));
    }

    fn changes_fixture_page(row: &str) -> String {
        format!(
            r#"<html><body>
            <table><tr><td>unrelated</td></tr></table>
            <table class="wikitable sortable" id="changes">
            <tbody><tr>
            <th rowspan="2">Effective Date</th><th colspan="2">Added</th><th colspan="2">Removed</th>
            <th rowspan="2">Reason</th><th rowspan="2">Refs</th></tr>
            <tr><th>Ticker</th><th>Security</th><th>Ticker</th><th>Security</th></tr>
            {row}
            </tbody></table>
            </body></html>"#
        )
    }

    #[test]
    fn changes_table_parses_a_full_row() {
        let page = changes_fixture_page(
            r#"<tr>
            <td>August 18, 2026</td>
            <td>RDDT</td>
            <td><a href="/wiki/Reddit">Reddit</a></td>
            <td>AVB</td>
            <td><a href="/wiki/AvalonBay">AvalonBay Communities</a></td>
            <td>Equity Residential acquired AvalonBay Communities.</td>
            <td>[2]</td>
            </tr>"#,
        );

        let changes = parse_sp500_changes(&page).unwrap();
        assert_eq!(changes.len(), 1);
        let change = &changes[0];
        assert_eq!(change.date, NaiveDate::from_ymd_opt(2026, 8, 18));
        assert_eq!(change.added_symbol.as_deref(), Some("RDDT"));
        assert_eq!(change.added_security.as_deref(), Some("Reddit"));
        assert_eq!(change.removed_symbol.as_deref(), Some("AVB"));
        assert_eq!(
            change.removed_security.as_deref(),
            Some("AvalonBay Communities")
        );
        assert_eq!(
            change.reason.as_deref(),
            Some("Equity Residential acquired AvalonBay Communities.")
        );
    }

    #[test]
    fn changes_table_row_without_refs_column_still_parses() {
        let page = changes_fixture_page(
            r#"<tr>
            <td>March 23, 2015</td>
            <td>SLG</td>
            <td>SL Green Realty</td>
            <td>NBR</td>
            <td>Nabors Industries</td>
            <td>Index rebalancing.</td>
            </tr>"#,
        );

        let changes = parse_sp500_changes(&page).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].date, NaiveDate::from_ymd_opt(2015, 3, 23));
    }

    #[test]
    fn rows_sharing_a_spanned_date_and_reason_all_parse() {
        let page = changes_fixture_page(
            r#"<tr>
            <td rowspan="2">June 22, 2026</td>
            <td>AAA</td><td>Aaa Inc</td><td>BBB</td><td>Bbb Inc</td>
            <td rowspan="2">Quarterly rebalance.</td><td>[1]</td>
            </tr>
            <tr>
            <td>CCC</td><td>Ccc Inc</td><td>DDD</td><td>Ddd Inc</td><td>[2]</td>
            </tr>
            <tr>
            <td>June 1, 2026</td><td>EEE</td><td>Eee Inc</td><td></td><td></td>
            <td>Spin-off.</td><td>[3]</td>
            </tr>"#,
        );

        let changes = parse_sp500_changes(&page).unwrap();
        let rows: Vec<_> = changes
            .iter()
            .map(|c| (c.date, c.added_symbol.as_deref(), c.reason.as_deref()))
            .collect();
        let june_22 = NaiveDate::from_ymd_opt(2026, 6, 22);
        assert_eq!(
            rows,
            [
                (june_22, Some("AAA"), Some("Quarterly rebalance.")),
                (june_22, Some("CCC"), Some("Quarterly rebalance.")),
                (
                    NaiveDate::from_ymd_opt(2026, 6, 1),
                    Some("EEE"),
                    Some("Spin-off.")
                ),
            ]
        );
        assert_eq!(changes[1].removed_symbol.as_deref(), Some("DDD"));
        assert_eq!(changes[2].removed_symbol, None);
    }

    #[test]
    fn a_changes_page_with_no_changes_table_errors() {
        let err =
            parse_sp500_changes("<html><body><table><tr><td>x</td></tr></table></body></html>")
                .unwrap_err();
        assert!(matches!(err, FinanceError::ResponseStructure { .. }));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn fetches_changes_from_the_live_wikipedia_article() {
        let changes = fetch_index_constituent_changes_response(MajorIndex::Sp500)
            .await
            .unwrap();
        assert!(changes.len() > 100);
        assert!(changes[0].date >= NaiveDate::from_ymd_opt(2015, 1, 1));
    }

    #[test]
    fn wiki_dates_parse_single_and_double_digit_days() {
        assert_eq!(
            parse_wiki_date("August 5, 2026"),
            NaiveDate::from_ymd_opt(2026, 8, 5)
        );
        assert_eq!(
            parse_wiki_date("August 18, 2026"),
            NaiveDate::from_ymd_opt(2026, 8, 18)
        );
    }
}
