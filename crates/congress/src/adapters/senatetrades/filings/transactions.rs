//! Report-page transaction table extraction.
//!
//! A born-digital filing renders `table.table-striped` with columns `#`,
//! Transaction Date, Owner, Ticker, Asset Name, Asset Type, Type, Amount,
//! Comment. Older/scanned ("paper") filings render no such table; they are
//! recognised by their path and produce no rows.

use chromiumoxide::element::Element;
use chrono::NaiveDate;
use finance_query_base::error::Result;
use finance_query_base::init;

use finance_query_base::models::filings::{Chamber, CongressionalTrade};

use super::super::client::{SENATE_BASE, SenateTradesClient, wait_for_elements};
use super::super::models::SenateFilingEntry;
use super::cell_text;
use super::search::parse_us_date;

struct ParsedTransaction {
    symbol: Option<String>,
    asset_description: Option<String>,
    trade_type: Option<String>,
    transaction_date: Option<NaiveDate>,
    amount: Option<String>,
}

/// Open one filing's report page and return every transaction matching
/// `symbol`. A paper filing has no transaction table and is skipped; a page
/// that fails to load or render its table is an error.
pub(super) async fn matching_transactions(
    client: &SenateTradesClient,
    entry: SenateFilingEntry,
    symbol: &str,
) -> Result<Vec<CongressionalTrade>> {
    if is_paper(&entry.path) {
        return Ok(Vec::new());
    }
    let page = client
        .new_page(&format!("{SENATE_BASE}{}", entry.path))
        .await?;
    let rows = wait_for_elements(&page, "table.table-striped tbody tr").await;
    let trades = match rows {
        Ok(rows) => matching_rows(&rows, &entry, symbol).await,
        Err(e) => {
            page.close().await.ok();
            return Err(e);
        }
    };
    page.close().await.ok();
    Ok(trades)
}

async fn matching_rows(
    rows: &[Element],
    entry: &SenateFilingEntry,
    symbol: &str,
) -> Vec<CongressionalTrade> {
    let mut trades = Vec::new();
    for row in rows {
        if let Some(tx) = parse_row(row).await
            && tx
                .symbol
                .as_deref()
                .is_some_and(|s| crate::adapters::same_ticker(s, symbol))
        {
            trades.push(to_congressional_trade(entry, tx));
        }
    }
    trades
}

/// Scanned paper filings are served under `/search/view/paper/`.
fn is_paper(path: &str) -> bool {
    path.contains("/view/paper/")
}

async fn parse_row(row: &Element) -> Option<ParsedTransaction> {
    let cells = row.find_elements("td").await.ok()?;
    let texts = [
        cell_text(&cells, 1).await?,
        cell_text(&cells, 3).await?,
        cell_text(&cells, 4).await?,
        cell_text(&cells, 6).await?,
        cell_text(&cells, 7).await?,
    ];
    transaction_from_cells(&texts)
}

/// `cells` holds the transaction date, ticker, asset name, type and amount,
/// in that order.
fn transaction_from_cells(cells: &[Option<String>; 5]) -> Option<ParsedTransaction> {
    let [transaction_date, ticker, asset_name, trade_type, amount] = cells;
    let transaction_date = transaction_date.as_deref()?;
    let ticker = ticker.as_deref().unwrap_or_default();
    let asset_name = asset_name.as_deref()?;
    let trade_type = trade_type.as_deref()?;
    let amount = amount.as_deref()?;

    let ticker = ticker.trim();
    Some(ParsedTransaction {
        symbol: (!ticker.is_empty() && ticker != "--").then(|| ticker.to_uppercase()),
        asset_description: normalize_whitespace(asset_name),
        trade_type: normalize_whitespace(trade_type),
        transaction_date: parse_us_date(transaction_date),
        amount: normalize_whitespace(amount),
    })
}

fn normalize_whitespace(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

fn to_congressional_trade(entry: &SenateFilingEntry, tx: ParsedTransaction) -> CongressionalTrade {
    let (amount_low, amount_high) = tx
        .amount
        .as_deref()
        .map(CongressionalTrade::amount_range)
        .unwrap_or_default();
    init!(CongressionalTrade {
        symbol: tx.symbol,
        first_name: Some(entry.first_name.clone()),
        last_name: Some(entry.last_name.clone()),
        office: Some("Senate".to_string()),
        chamber: Some(Chamber::Senate),
        district: None,
        trade_type: tx.trade_type.and_then(|t| t.parse().ok()),
        amount_low,
        amount_high,
        amount: tx.amount,
        asset_description: tx.asset_description,
        transaction_date: tx.transaction_date,
        disclosure_date: parse_us_date(&entry.filed_date),
        link: Some(format!("{SENATE_BASE}{}", entry.path)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_filings_are_recognised_by_their_path() {
        assert!(is_paper(
            "/search/view/paper/0A1B2C3D-0000-0000-0000-000000000000/"
        ));
        assert!(!is_paper(
            "/search/view/ptr/0A1B2C3D-0000-0000-0000-000000000000/"
        ));
    }

    fn entry() -> SenateFilingEntry {
        SenateFilingEntry {
            first_name: "Jane".into(),
            last_name: "Doe".into(),
            filed_date: "03/14/2025".into(),
            path: "/search/view/ptr/abc/".into(),
        }
    }

    use super::super::cells;

    #[test]
    fn transaction_from_cells_reads_columns() {
        let row = cells([
            "03/10/2025",
            " aapl ",
            "Apple  Inc.\n Common Stock",
            "Purchase",
            "$1,001 - $15,000",
        ]);
        let tx = transaction_from_cells(&row).unwrap();
        assert_eq!(tx.symbol.as_deref(), Some("AAPL"));
        assert_eq!(
            tx.asset_description.as_deref(),
            Some("Apple Inc. Common Stock")
        );
        assert_eq!(tx.trade_type.as_deref(), Some("Purchase"));
        assert_eq!(tx.transaction_date, NaiveDate::from_ymd_opt(2025, 3, 10));
        assert_eq!(tx.amount.as_deref(), Some("$1,001 - $15,000"));
    }

    #[test]
    fn transaction_from_cells_treats_dashes_and_blank_ticker_as_no_symbol() {
        for ticker in ["--", "", "  "] {
            let row = cells(["03/10/2025", ticker, "Bond", "Sale", "$1 - $2"]);
            assert_eq!(transaction_from_cells(&row).unwrap().symbol, None);
        }
    }

    #[test]
    fn transaction_from_cells_missing_ticker_text_is_no_symbol() {
        let mut row = cells(["03/10/2025", "x", "Bond", "Sale", "$1 - $2"]);
        row[1] = None;
        assert_eq!(transaction_from_cells(&row).unwrap().symbol, None);
    }

    #[test]
    fn transaction_from_cells_bad_date_keeps_row_without_date() {
        let row = cells(["soon", "AAPL", "Apple", "Sale", "$1 - $2"]);
        assert_eq!(transaction_from_cells(&row).unwrap().transaction_date, None);
    }

    #[test]
    fn transaction_from_cells_rejects_missing_amount_text() {
        let mut row = cells(["03/10/2025", "AAPL", "Apple", "Sale", "x"]);
        row[4] = None;
        assert!(transaction_from_cells(&row).is_none());
    }

    #[test]
    fn normalize_whitespace_collapses_runs() {
        assert_eq!(
            normalize_whitespace("  Apple \n  Inc.\t Common "),
            Some("Apple Inc. Common".to_string())
        );
    }

    #[test]
    fn normalize_whitespace_drops_blank() {
        assert_eq!(normalize_whitespace(" \n\t"), None);
    }

    #[test]
    fn trade_carries_filing_metadata() {
        let tx = ParsedTransaction {
            symbol: Some("AAPL".into()),
            asset_description: Some("Apple Inc.".into()),
            trade_type: Some("Purchase".into()),
            transaction_date: NaiveDate::from_ymd_opt(2025, 3, 10),
            amount: Some("$1,001 - $15,000".into()),
        };
        let trade = to_congressional_trade(&entry(), tx);
        assert_eq!(trade.symbol.as_deref(), Some("AAPL"));
        assert_eq!(trade.office.as_deref(), Some("Senate"));
        assert_eq!(trade.chamber, Some(Chamber::Senate));
        assert_eq!(trade.district, None);
        assert_eq!(trade.disclosure_date, NaiveDate::from_ymd_opt(2025, 3, 14));
        assert_eq!(
            trade.link.as_deref(),
            Some("https://efdsearch.senate.gov/search/view/ptr/abc/")
        );
    }

    #[test]
    fn trade_with_unparseable_filed_date_has_no_disclosure_date() {
        let mut filing = entry();
        filing.filed_date = "not a date".into();
        let tx = ParsedTransaction {
            symbol: None,
            asset_description: None,
            trade_type: None,
            transaction_date: None,
            amount: None,
        };
        assert_eq!(to_congressional_trade(&filing, tx).disclosure_date, None);
    }
}
