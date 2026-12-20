//! Search-page workflow: accept the disclaimer, filter to Senator PTRs, and
//! read the resulting filer/report rows out of the DataTable.

use chromiumoxide::element::Element;
use chrono::NaiveDate;

use finance_query_base::error::Result;

use super::super::client::{
    SENATE_BASE, SenateTradesClient, find_element_if_present, wait_for_element, wait_for_elements,
};
use super::super::models::SenateFilingEntry;
use super::cell_text;

/// Redraw the results newest filing first, 100 rows per page, and resolve
/// once that draw has landed.
///
/// The table is server-side: each draw asks the site for one page in the
/// requested order. Its default order is alphabetical by filer, so without
/// re-sorting on the filed-date column (index 4) the first page holds the
/// filers whose names sort first rather than the most recent filings. 100 is
/// the largest built-in page length. Waiting for the `draw` event keeps the
/// rows read afterwards from being the stale first draw; the timer resolves
/// anyway if the event never fires.
const DRAW_NEWEST_FIRST: &str = "new Promise((resolve) => {
    const table = $('#filedReports').DataTable();
    table.one('draw', () => resolve(true));
    setTimeout(() => resolve(false), 15000);
    table.order([[4, 'desc']]).page.len(100).draw();
})";

/// `MM/DD/YYYY` to `NaiveDate`.
pub(super) fn parse_us_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%m/%d/%Y").ok()
}

/// Run the search and return the newest filer/report rows (one 100-row page),
/// newest filing first. The page is requested in filed-date order, and the
/// rows are still sorted here, since rows filed on the same day come back in
/// no particular order.
pub(super) async fn search_recent_ptrs(
    client: &SenateTradesClient,
) -> Result<Vec<SenateFilingEntry>> {
    let page = client
        .new_page(&format!("{SENATE_BASE}/search/home/"))
        .await?;

    if let Some(checkbox) = find_element_if_present(&page, "#agree_statement").await {
        checkbox.click().await.ok();
    }

    wait_for_element(&page, "#filerTypeLabelSenator")
        .await?
        .click()
        .await
        .ok();
    wait_for_element(&page, "#reportTypeLabelPtr")
        .await?
        .click()
        .await
        .ok();
    wait_for_element(&page, "#searchForm button[type=submit]")
        .await?
        .click()
        .await
        .ok();

    wait_for_elements(&page, "#filedReports tbody tr").await?;
    page.evaluate(DRAW_NEWEST_FIRST).await.ok();
    let rows = wait_for_elements(&page, "#filedReports tbody tr").await?;

    let mut entries = Vec::with_capacity(rows.len());
    for row in &rows {
        if let Some(entry) = parse_row(row).await {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(parse_us_date(&e.filed_date)));
    Ok(entries)
}

async fn parse_row(row: &Element) -> Option<SenateFilingEntry> {
    let cells = row.find_elements("td").await.ok()?;
    let texts = [
        cell_text(&cells, 0).await?,
        cell_text(&cells, 1).await?,
        cell_text(&cells, 4).await?,
    ];
    if texts.iter().any(Option::is_none) {
        return None;
    }
    let link = cells.get(3)?.find_element("a").await.ok()?;
    let href = link.attribute("href").await.ok()?;
    entry_from_cells(&texts, href)
}

/// `cells` holds the first name, last name and filed date, in that order.
fn entry_from_cells(
    cells: &[Option<String>; 3],
    href: Option<String>,
) -> Option<SenateFilingEntry> {
    let [first_name, last_name, filed_date] = cells;
    Some(SenateFilingEntry {
        first_name: first_name.as_deref()?.trim().to_string(),
        last_name: last_name.as_deref()?.trim().to_string(),
        filed_date: filed_date.as_deref()?.trim().to_string(),
        path: href?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::cells;

    #[test]
    fn entry_from_cells_reads_name_date_and_link() {
        let row = cells([" Jane ", "Doe", " 03/14/2025 "]);
        let entry = entry_from_cells(&row, Some("/search/view/ptr/abc/".into())).unwrap();
        assert_eq!(entry.first_name, "Jane");
        assert_eq!(entry.last_name, "Doe");
        assert_eq!(entry.filed_date, "03/14/2025");
        assert_eq!(entry.path, "/search/view/ptr/abc/");
    }

    #[test]
    fn entry_from_cells_rejects_missing_link() {
        assert!(entry_from_cells(&cells(["Jane", "Doe", "03/14/2025"]), None).is_none());
    }

    #[test]
    fn entry_from_cells_rejects_empty_cell_text() {
        let mut row = cells(["Jane", "Doe", "03/14/2025"]);
        row[1] = None;
        assert!(entry_from_cells(&row, Some("/x/".into())).is_none());
    }

    #[test]
    fn the_redraw_orders_by_the_filed_date_column_newest_first() {
        assert!(DRAW_NEWEST_FIRST.contains("order([[4, 'desc']])"));
        assert!(DRAW_NEWEST_FIRST.contains("page.len(100)"));
        assert!(DRAW_NEWEST_FIRST.contains("table.one('draw'"));
    }

    #[test]
    fn parses_us_date() {
        assert_eq!(
            parse_us_date("03/14/2025"),
            NaiveDate::from_ymd_opt(2025, 3, 14)
        );
    }

    #[test]
    fn parse_us_date_trims_whitespace() {
        assert_eq!(
            parse_us_date("  12/01/2024\n"),
            NaiveDate::from_ymd_opt(2024, 12, 1)
        );
    }

    #[test]
    fn parse_us_date_rejects_non_us_formats() {
        assert_eq!(parse_us_date("2025-03-14"), None);
        assert_eq!(parse_us_date("14/03/2025"), None);
        assert_eq!(parse_us_date(""), None);
    }
}
