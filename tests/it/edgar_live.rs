//! Checks against the live SEC site. Set `EDGAR_EMAIL` to a real contact and run:
//! `cargo test -p finance-query --test it --features full edgar_live -- --ignored --nocapture`

use finance_query::streaming::FilingStream;
use finance_query::{FilingSectionForm, NaiveDate, Providers, edgar};
use futures::StreamExt;

fn init() {
    let email = std::env::var("EDGAR_EMAIL").unwrap_or_else(|_| "test@example.com".to_string());
    let _ = edgar::init(email);
}

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

#[tokio::test]
#[ignore = "requires network access"]
async fn apples_1990s_annual_reports_are_found_and_open() {
    init();
    let filings = edgar::find_filings("AAPL", "10-K", day("1994-01-01"), day("2000-12-31"))
        .await
        .unwrap();
    for filing in &filings {
        println!("{:?} {}", filing.filing_date, filing.edgar_url());
    }
    assert!(filings.len() >= 4, "{}", filings.len());

    let oldest = filings.last().unwrap();
    let text = edgar::archive(&oldest.edgar_url()).await.unwrap();
    assert!(String::from_utf8_lossy(&text).contains("APPLE COMPUTER"));
}

async fn newest_sections(
    symbol: &str,
    name: &str,
    form: FilingSectionForm,
) -> Vec<(String, usize)> {
    init();
    let today = chrono::Utc::now().date_naive();
    let newest = edgar::find_filings(symbol, name, today - chrono::Days::new(500), today)
        .await
        .unwrap()
        .remove(0);
    let providers = Providers::builder().build().await.unwrap();
    let sections = providers
        .filings(symbol)
        .sections(&newest.accession_number, form)
        .await
        .unwrap();
    let sizes: Vec<_> = sections
        .into_iter()
        .map(|s| (s.section.unwrap(), s.content.unwrap_or_default().len()))
        .collect();
    println!("{symbol} {name} {}: {sizes:?}", newest.edgar_url());
    sizes
}

#[tokio::test]
#[ignore = "requires network access"]
async fn a_report_that_only_lists_page_numbers_has_no_sections() {
    let sections = newest_sections("INTC", "10-Q", FilingSectionForm::TenQ).await;
    assert!(sections.is_empty(), "{sections:?}");
}

#[tokio::test]
#[ignore = "requires network access"]
async fn a_reorganised_company_keeps_its_older_filings_under_its_old_cik() {
    init();
    let filings = edgar::find_filings_under(34088, "10-K", day("2020-01-01"), day("2025-12-31"))
        .await
        .unwrap();
    assert_eq!(filings.len(), 6, "{filings:?}");
}

fn size(sections: &[(String, usize)], key: &str) -> usize {
    sections.iter().find(|(k, _)| k == key).map_or(0, |s| s.1)
}

#[tokio::test]
#[ignore = "requires network access"]
async fn annual_reports_have_a_full_risk_section_and_discussion() {
    let mut short = Vec::new();
    for symbol in ["AAPL", "MSFT", "AMZN", "KO", "TSLA", "WMT"] {
        let sections = newest_sections(symbol, "10-K", FilingSectionForm::TenK).await;
        let first = sections.first().map(|(key, _)| key.as_str());
        if first != Some("item_1") {
            short.push(format!("{symbol} opens with {first:?}"));
        }
        for key in ["risk_factors", "mdna"] {
            if size(&sections, key) < 10_000 {
                short.push(format!("{symbol} {key}: {}", size(&sections, key)));
            }
        }
    }
    assert!(short.is_empty(), "{short:?}");
}

#[tokio::test]
#[ignore = "requires network access"]
async fn quarterly_reports_split_into_both_parts() {
    let mut short = Vec::new();
    for symbol in ["AAPL", "MSFT", "AMZN", "KO", "ADM"] {
        let sections = newest_sections(symbol, "10-Q", FilingSectionForm::TenQ).await;
        for (key, least) in [
            ("part_1_item_1", 5_000),
            ("part_1_item_2", 5_000),
            ("part_2_item_1a", 50),
        ] {
            if size(&sections, key) < least {
                short.push(format!("{symbol} {key}: {}", size(&sections, key)));
            }
        }
    }
    assert!(short.is_empty(), "{short:?}");
}

#[tokio::test]
#[ignore = "requires network access"]
async fn new_insiders_and_their_trades_are_read_from_the_filed_xml() {
    init();
    let statements = edgar::initial_insider_holdings("AAPL", 3).await.unwrap();
    println!("{statements:#?}");
    assert!(!statements.is_empty());
    assert!(statements.iter().all(|s| !s.reporting_owners.is_empty()));

    let providers = Providers::builder().build().await.unwrap();
    let trades = providers.filings("AAPL").insider_trades(5).await.unwrap();
    assert!(!trades.is_empty());
    assert!(trades.iter().all(|t| !t.reporting_owners.is_empty()));
}

#[tokio::test]
#[ignore = "requires network access"]
async fn a_fund_ticker_resolves() {
    init();
    assert_eq!(edgar::resolve_cik("LACAX").await.unwrap(), 2110);
}

#[tokio::test]
#[ignore = "requires network access"]
async fn daily_lists_are_read_in_every_era() {
    init();
    for (date, at_least) in [
        ("1994-07-01", 300),
        ("1995-01-03", 100),
        ("1998-05-18", 100),
        ("1998-06-25", 100),
        ("2012-04-02", 1_000),
        ("2026-12-21", 4_000),
    ] {
        let filings = edgar::filings_on(day(date)).await.unwrap();
        println!(
            "{date}: {} rows, first {:?}",
            filings.len(),
            filings.first()
        );
        assert!(filings.len() >= at_least, "{date}: {}", filings.len());
    }
    for closed in ["2026-11-26", "2026-12-19"] {
        assert!(edgar::filings_on(day(closed)).await.unwrap().is_empty());
    }
}

#[tokio::test]
#[ignore = "requires network access"]
async fn the_live_feed_opens_with_its_newest_filings() {
    init();
    let stream = FilingStream::subscribe().await.unwrap();
    let filings: Vec<_> = stream.take(50).collect().await;
    for filing in filings.iter().flatten().rev().take(5) {
        println!(
            "{} {:?} {}",
            filing.form,
            filing.company_name,
            filing.edgar_url()
        );
    }
    assert!(filings.iter().all(Result::is_ok), "{filings:?}");
}
