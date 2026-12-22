//! Checks against the live SEC site. Set `EDGAR_EMAIL` to a real contact and run:
//! `cargo test -p finance-query --test it --features full edgar_live -- --ignored --nocapture`

use finance_query::{NaiveDate, edgar};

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
