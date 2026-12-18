//! Yahoo Finance exchanges scraper.
//!
//! Scrapes the Yahoo Finance help page to get a list of supported exchanges
//! with their suffixes and data providers.

use finance_query_base::InitOptions;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::market::exchanges::Exchange;
use finance_query_base::support::scrapers::html;
use tracing::info;

const EXCHANGES_URL: &str = "https://help.yahoo.com/kb/finance-for-web/SLN2310.html";

/// Scrape the Yahoo Finance help page for supported exchanges.
///
/// Returns a list of exchanges with their suffixes and data delay information.
pub async fn scrape_exchanges() -> Result<Vec<Exchange>> {
    info!(target: log_target!(), "Fetching exchanges from Yahoo Finance help page");

    let client = build_client(InitOptions::default().request_timeout())?;
    let response = client.get(EXCHANGES_URL).send().await?;

    if !response.status().is_success() {
        return Err(FinanceError::server(
            response.status().as_u16(),
            "Failed to fetch exchanges page",
        )
        .with_provider(finance_query_base::Provider::Yahoo));
    }

    let html = response.text().await?;

    parse_exchanges_html(&html)
}

fn build_client(timeout: std::time::Duration) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36")
        .timeout(timeout)
        .build()?)
}

/// Parse the exchanges HTML table.
fn parse_exchanges_html(document: &str) -> Result<Vec<Exchange>> {
    let table = html::find_first(document, "table").ok_or_else(|| {
        FinanceError::response_structure("table", "No table found in exchanges page")
    })?;

    let mut exchanges = Vec::new();

    for row in html::find_all(table.inner, "tr") {
        let cells = html::find_all(row.inner, "td");

        // Skip header rows (they use <th> not <td>)
        if cells.len() != 5 {
            continue;
        }

        let country = cells[0].text().trim().to_string();
        let market = cells[1].text().trim().to_string();
        let suffix = Some(cells[2].text().trim())
            .filter(|s| !s.is_empty() && *s != "N/A")
            .map(str::to_string);
        let delay = cells[3].text().trim().to_string();
        let data_provider = cells[4].text().trim().to_string();

        exchanges.push(init!(Exchange {
            country,
            market,
            suffix,
            delay,
            data_provider,
        }));
    }

    if exchanges.is_empty() {
        return Err(FinanceError::response_structure(
            "exchanges",
            "No exchanges found in table",
        ));
    }

    info!(target: log_target!(), "Found {} exchanges", exchanges.len());
    Ok(exchanges)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn client_gives_up_on_a_stalled_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let client = build_client(std::time::Duration::from_millis(200)).unwrap();
        let err = tokio::time::timeout(std::time::Duration::from_secs(5), client.get(url).send())
            .await
            .expect("request outlived the client timeout")
            .unwrap_err();
        assert!(err.is_timeout());
    }

    #[test]
    fn parses_exchanges_table_offline() {
        let html = r#"
            <html><body>
            <table>
              <tr><th>Country</th><th>Market</th><th>Suffix</th><th>Delay</th><th>Provider</th></tr>
              <tr><td>United States of America</td><td>Blue Ocean ATS (BOATS)</td><td>N/A</td><td>Real-time</td><td>ICE Data Services</td></tr>
              <tr><td>United States of America</td><td>NASDAQ</td><td></td><td>Real-time</td><td>Nasdaq</td></tr>
              <tr><td>Japan</td><td>Tokyo Stock Exchange</td><td>.T</td><td>20 min</td><td>Tokyo</td></tr>
            </table>
            </body></html>
        "#;

        let exchanges = parse_exchanges_html(html).unwrap();
        assert_eq!(exchanges.len(), 3);
        assert_eq!(exchanges[0].country, "United States of America");
        assert_eq!(exchanges[0].suffix, None);
        assert_eq!(exchanges[1].suffix, None);
        assert_eq!(exchanges[2].suffix.as_deref(), Some(".T"));
    }

    #[test]
    fn errors_when_no_table_present() {
        let result = parse_exchanges_html("<html><body>no table here</body></html>");
        assert!(result.is_err());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_scrape_exchanges() {
        let result = scrape_exchanges().await;
        assert!(result.is_ok(), "Failed: {:?}", result.err());

        let exchanges = result.unwrap();
        assert!(!exchanges.is_empty());

        // Check for some known exchanges
        let has_nyse = exchanges
            .iter()
            .any(|e| e.market.contains("Nasdaq") && e.country == "United States of America");
        assert!(has_nyse, "Should have US Nasdaq");

        let has_tokyo = exchanges
            .iter()
            .any(|e| e.market.contains("Tokyo") && e.suffix.as_deref() == Some(".T"));
        assert!(has_tokyo, "Should have Tokyo Stock Exchange with .T suffix");
    }
}
