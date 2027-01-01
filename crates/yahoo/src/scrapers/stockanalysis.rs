//! StockAnalysis.com news scraper.
//!
//! Scrapes news from stockanalysis.com

use crate::adapters::yahoo::auth::with_proxy;
use chrono::{DateTime, FixedOffset, NaiveDateTime, Utc};
use finance_query_base::InitOptions;
use finance_query_base::Provider;
use finance_query_base::config::ClientConfig;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::corporate::news::News;
use finance_query_base::support::common::{encode_path_segment, status_error};
use finance_query_base::support::scrapers::html;
use std::collections::HashMap;
use std::sync::LazyLock;
use tracing::info;

/// Yahoo Finance exchange code to StockAnalysis exchange code mapping
static EXCHANGE_MAPPING: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    HashMap::from([
        // Americas
        ("BA", "BCBA"), // Buenos Aires Stock Exchange
        ("MX", "BMV"),  // Mexican Stock Exchange
        ("TO", "TSX"),  // Toronto Stock Exchange
        ("V", "TSXV"),  // TSX Venture Exchange
        ("CN", "CSE"),  // Canadian Securities Exchange
        ("SA", "BVMF"), // Brazil Stock Exchange
        ("CL", "BVC"),  // Colombia Stock Exchange
        ("CR", "CCSE"), // Caracas Stock Exchange
        // Asia Pacific
        ("BO", "BOM"),    // Bombay Stock Exchange
        ("NS", "NSE"),    // National Stock Exchange of India
        ("T", "TYO"),     // Tokyo Stock Exchange
        ("HK", "HKG"),    // Hong Kong Stock Exchange
        ("SZ", "SHE"),    // Shenzhen Stock Exchange
        ("SS", "SHA"),    // Shanghai Stock Exchange
        ("KS", "KRX"),    // Korea Stock Exchange
        ("KQ", "KOSDAQ"), // KOSDAQ
        ("TW", "TPE"),    // Taiwan Stock Exchange
        ("TWO", "TPEX"),  // Taipei Exchange
        ("KL", "KLSE"),   // Bursa Malaysia
        ("BK", "BKK"),    // Stock Exchange of Thailand
        ("JK", "IDX"),    // Indonesia Stock Exchange
        ("AX", "ASX"),    // Australian Securities Exchange
        ("NZ", "NZE"),    // New Zealand Stock Exchange
        ("SI", "SGX"),    // Singapore Exchange
        // Europe
        ("L", "LON"),  // London Stock Exchange
        ("IL", "LON"), // London Stock Exchange
        ("PA", "EPA"), // Euronext Paris
        ("F", "FRA"),  // Frankfurt Stock Exchange
        ("DE", "ETR"), // Deutsche Börse Xetra
        ("MI", "BIT"), // Borsa Italiana
        ("MC", "BME"), // Madrid Stock Exchange
        ("AS", "AMS"), // Euronext Amsterdam
        ("BR", "EBR"), // Euronext Brussels
        ("ST", "STO"), // Nasdaq Stockholm
        ("CO", "CPH"), // Copenhagen Stock Exchange
        ("HE", "HEL"), // Nasdaq Helsinki
        ("OL", "OSL"), // Oslo Børs
        ("SW", "SWX"), // SIX Swiss Exchange
        ("LS", "ELI"), // Euronext Lisbon
        ("AT", "ATH"), // Athens Stock Exchange
        ("VI", "VIE"), // Vienna Stock Exchange
        ("PR", "PRA"), // Prague Stock Exchange
        ("WA", "WSE"), // Warsaw Stock Exchange
        // Middle East & Africa
        ("TA", "TLV"),     // Tel Aviv Stock Exchange
        ("KW", "KWSE"),    // Kuwait Stock Exchange
        ("QA", "QSE"),     // Qatar Stock Exchange
        ("SR", "TADAWUL"), // Saudi Stock Exchange
        ("JO", "JSE"),     // Johannesburg Stock Exchange
        ("CA", "EGX"),     // Egyptian Exchange
    ])
});

/// Build a reqwest client with the StockAnalysis user agent.
fn build_client(timeout: std::time::Duration) -> Result<reqwest::Client> {
    Ok(builder(timeout).build()?)
}

fn builder(timeout: std::time::Duration) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .timeout(timeout)
}

/// Parse a Yahoo Finance symbol into base symbol and StockAnalysis exchange code.
fn parse_symbol_exchange(yahoo_symbol: &str) -> (&str, Option<&'static str>) {
    if let Some(dot_pos) = yahoo_symbol.rfind('.') {
        let base_symbol = &yahoo_symbol[..dot_pos];
        let yahoo_exchange = &yahoo_symbol[dot_pos + 1..];
        let stockanalysis_exchange = EXCHANGE_MAPPING.get(yahoo_exchange).copied();
        (base_symbol, stockanalysis_exchange)
    } else {
        (yahoo_symbol, None)
    }
}

/// Build URLs for a symbol
fn build_symbol_urls(symbol: &str) -> Vec<String> {
    let (base_symbol, exchange) = parse_symbol_exchange(symbol);
    let base_symbol = encode_path_segment(base_symbol);

    if let Some(exchange) = exchange {
        // International symbol with known exchange
        vec![format!(
            "https://stockanalysis.com/quote/{}/{}",
            exchange.to_lowercase(),
            base_symbol
        )]
    } else {
        // US symbol - try stocks, ETF, then OTC
        vec![
            format!("https://stockanalysis.com/stocks/{}", base_symbol),
            format!("https://stockanalysis.com/etf/{}", base_symbol),
            format!("https://stockanalysis.com/quote/otc/{}", base_symbol),
        ]
    }
}

/// Parse news articles from HTML content
fn parse_news(document: &str, now: DateTime<Utc>) -> Vec<News> {
    let mut news_list = Vec::new();
    let mut seen_titles = std::collections::HashSet::new();

    for item in html::find_all(document, "div") {
        let title_elem =
            html::find_first(item.inner, "h3").and_then(|h3| html::find_first(h3.inner, "a"));
        let source_time_elem = html::find_first_with_attr(item.inner, "div", "title");

        if let (Some(title_el), Some(source_time_el)) = (title_elem, source_time_elem) {
            let title = title_el.text().trim().to_string();
            let link = title_el.attr("href").unwrap_or_default();

            if title.is_empty() || link.is_empty() || !seen_titles.insert(title.clone()) {
                continue;
            }

            // "14 hours ago - Seeking Alpha"
            let source_time_text = source_time_el.text();
            let (relative, source) = match source_time_text.split_once(" - ") {
                Some((relative, source)) => (relative.trim(), Some(source.trim().to_string())),
                None => (source_time_text.trim(), None),
            };
            let published_at = source_time_el
                .attr("title")
                .and_then(|stamp| eastern_time(&stamp))
                .or_else(|| News::parse_published_at(relative, now));

            news_list.push(init!(News {
                title,
                link,
                source: source.filter(|s| !s.is_empty()),
                image: html::find_first(item.inner, "img").and_then(|e| e.attr("src")),
                published_at,
                provider_id: Some(Provider::Yahoo),
            }));
        }
    }

    news_list
}

/// Parse a StockAnalysis tooltip stamp such as `"Dec 14, 2026, 8:40 AM EST"` to epoch seconds.
fn eastern_time(stamp: &str) -> Option<i64> {
    let (local, offset_hours) = if let Some(local) = stamp.strip_suffix(" EST") {
        (local, -5)
    } else {
        (stamp.strip_suffix(" EDT")?, -4)
    };
    NaiveDateTime::parse_from_str(local.trim(), "%b %d, %Y, %I:%M %p")
        .ok()?
        .and_local_timezone(FixedOffset::east_opt(offset_hours * 3600)?)
        .single()
        .map(|instant| instant.timestamp())
}

/// Scrape news for a specific stock symbol.
pub(crate) async fn scrape_symbol_news(config: &ClientConfig, symbol: &str) -> Result<Vec<News>> {
    let client = with_proxy(builder(config.timeout), config)?.build()?;
    first_news(&client, symbol, build_symbol_urls(symbol)).await
}

/// News from the first of `urls` that has any. Not found only when every page
/// answered without news; otherwise the first failure.
async fn first_news(
    client: &reqwest::Client,
    symbol: &str,
    urls: Vec<String>,
) -> Result<Vec<News>> {
    let mut failure = None;
    for url in urls {
        info!(target: log_target!(), "Trying URL: {}", url);

        match client.get(&url).send().await {
            Ok(response) if response.status().is_success() => {
                let news = parse_news(&response.text().await?, Utc::now());
                if !news.is_empty() {
                    return Ok(news);
                }
            }
            Ok(response) if response.status() == reqwest::StatusCode::NOT_FOUND => {}
            Ok(response) => {
                failure.get_or_insert_with(|| status_error(Provider::Yahoo, response.status()));
            }
            Err(error) => {
                failure.get_or_insert(error.into());
            }
        }
    }

    Err(failure.unwrap_or_else(|| {
        FinanceError::symbol_not_found(symbol, "Could not find news for symbol")
    }))
}

/// Scrape general market news.
pub async fn scrape_general_news() -> Result<Vec<News>> {
    let url = "https://stockanalysis.com/news/";

    info!(target: log_target!(), "Fetching general news");

    let client = build_client(InitOptions::default().request_timeout())?;

    let response = client.get(url).send().await?;

    if !response.status().is_success() {
        return Err(
            FinanceError::server(response.status().as_u16(), "Failed to fetch news")
                .with_provider(finance_query_base::Provider::Yahoo),
        );
    }

    let html = response.text().await?;

    let news = parse_news(&html, Utc::now());

    if news.is_empty() {
        return Err(FinanceError::response_structure(
            "news",
            "No news articles found",
        ));
    }

    Ok(news)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_symbol_exchange() {
        assert_eq!(parse_symbol_exchange("AAPL"), ("AAPL", None));
        assert_eq!(parse_symbol_exchange("VOD.L"), ("VOD", Some("LON")));
        assert_eq!(parse_symbol_exchange("7203.T"), ("7203", Some("TYO")));
        assert_eq!(parse_symbol_exchange("NVDA.TO"), ("NVDA", Some("TSX")));
        assert_eq!(parse_symbol_exchange("INVALID.XX"), ("INVALID", None));
    }

    #[test]
    fn yahoo_suffixes_map_to_the_matching_stockanalysis_exchange() {
        assert_eq!(parse_symbol_exchange("NPN.JO"), ("NPN", Some("JSE")));
        assert_eq!(parse_symbol_exchange("COMI.CA"), ("COMI", Some("EGX")));
        assert_eq!(
            parse_symbol_exchange("ECOPETROL.CL"),
            ("ECOPETROL", Some("BVC"))
        );
        assert_eq!(parse_symbol_exchange("BVCC.CR"), ("BVCC", Some("CCSE")));
        assert_eq!(parse_symbol_exchange("2222.SR"), ("2222", Some("TADAWUL")));
        assert_eq!(parse_symbol_exchange("BMW.BE"), ("BMW", None));
        assert_eq!(parse_symbol_exchange("NPN.J"), ("NPN", None));
        assert_eq!(parse_symbol_exchange("NSRGY.OTC"), ("NSRGY", None));
    }

    #[test]
    fn test_build_symbol_urls() {
        let urls = build_symbol_urls("AAPL");
        assert_eq!(urls.len(), 3);
        assert!(urls[0].contains("stocks/AAPL"));

        let urls = build_symbol_urls("VOD.L");
        assert_eq!(urls.len(), 1);
        assert!(urls[0].contains("quote/lon/VOD"));
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-14T15:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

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
    fn symbol_urls_encode_the_symbol() {
        assert_eq!(
            build_symbol_urls("A/B?x"),
            [
                "https://stockanalysis.com/stocks/A%2FB%3Fx",
                "https://stockanalysis.com/etf/A%2FB%3Fx",
                "https://stockanalysis.com/quote/otc/A%2FB%3Fx",
            ]
        );
    }

    #[tokio::test]
    async fn an_outage_is_not_reported_as_an_unknown_symbol() {
        let mut server = mockito::Server::new_async().await;
        let _missing = server
            .mock("GET", "/stocks/acme")
            .with_status(404)
            .create_async()
            .await;
        let _down = server
            .mock("GET", "/etf/acme")
            .with_status(503)
            .create_async()
            .await;
        let urls = vec![
            format!("{}/stocks/acme", server.url()),
            format!("{}/etf/acme", server.url()),
        ];

        let error = first_news(&reqwest::Client::new(), "ACME", urls)
            .await
            .unwrap_err();

        assert!(
            !matches!(error, FinanceError::SymbolNotFound { .. }),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn a_symbol_with_no_pages_is_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _missing = server
            .mock("GET", "/stocks/acme")
            .with_status(404)
            .create_async()
            .await;
        let urls = vec![format!("{}/stocks/acme", server.url())];

        let error = first_news(&reqwest::Client::new(), "ACME", urls)
            .await
            .unwrap_err();

        assert!(
            matches!(error, FinanceError::SymbolNotFound { .. }),
            "{error:?}"
        );
    }

    #[test]
    fn parses_news_offline() {
        let html = r#"
            <div class="feed">
              <div class="item">
                <img src="/logo1.png">
                <h3><a href="/news/fed-holds-rates">Fed holds rates steady</a></h3>
                <div title="Dec 14, 2026, 8:40 AM EST">25 minutes ago - Reuters</div>
              </div>
              <div class="item">
                <h3><a href="/news/earnings-beat">Earnings beat expectations</a></h3>
                <div title="Jul 8, 2026, 4:05 PM EDT">2 days ago</div>
              </div>
              <div class="not-a-news-item">just some other div</div>
            </div>
        "#;

        let news = parse_news(html, now());
        assert_eq!(news.len(), 2);
        assert_eq!(news[0].title, "Fed holds rates steady");
        assert_eq!(news[0].link, "/news/fed-holds-rates");
        assert_eq!(news[0].source.as_deref(), Some("Reuters"));
        assert_eq!(news[0].image.as_deref(), Some("/logo1.png"));
        assert_eq!(news[0].published_at, Some(1_797_255_600));
        assert_eq!(news[0].provider_id, Some(Provider::Yahoo));
        assert_eq!(news[1].source, None);
        assert_eq!(news[1].image, None);
        assert_eq!(news[1].published_at, Some(1_783_541_100));
    }

    #[test]
    fn an_unknown_stamp_falls_back_to_the_relative_text() {
        let html = r#"
            <div>
              <h3><a href="/news/1">Headline</a></h3>
              <div title="sometime">2 hours ago - Source</div>
            </div>
        "#;

        let news = parse_news(html, now());
        assert_eq!(news[0].published_at, Some(now().timestamp() - 7_200));
    }

    #[test]
    fn parse_news_dedupes_repeated_titles() {
        let html = r#"
            <div>
              <h3><a href="/news/1">Same headline</a></h3>
              <div title="x">1 hour ago - Source</div>
            </div>
            <div>
              <h3><a href="/news/1-repost">Same headline</a></h3>
              <div title="y">2 hours ago - Source</div>
            </div>
        "#;

        let news = parse_news(html, now());
        assert_eq!(news.len(), 1);
    }

    #[tokio::test]
    async fn symbol_news_goes_through_the_configured_proxy() {
        let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = ClientConfig {
            proxy: Some(format!("http://{}", proxy.local_addr().unwrap())),
            timeout: std::time::Duration::from_millis(500),
            ..ClientConfig::default()
        };
        let scrape = tokio::spawn(async move { scrape_symbol_news(&config, "AAPL").await });

        let (mut conn, _) = tokio::time::timeout(std::time::Duration::from_secs(5), proxy.accept())
            .await
            .expect("no request reached the proxy")
            .unwrap();
        let mut head = [0u8; 256];
        let n = tokio::io::AsyncReadExt::read(&mut conn, &mut head)
            .await
            .unwrap();
        drop(conn);
        assert!(String::from_utf8_lossy(&head[..n]).contains("stockanalysis.com"));
        assert!(scrape.await.unwrap().is_err());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_scrape_symbol_news() {
        let news = scrape_symbol_news(&ClientConfig::default(), "AAPL").await;
        assert!(news.is_ok(), "Failed: {:?}", news.err());
        let articles = news.unwrap();
        assert!(!articles.is_empty());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_scrape_general_news() {
        let news = scrape_general_news().await;
        assert!(news.is_ok());
        let articles = news.unwrap();
        assert!(!articles.is_empty());
    }
}
