//! GDELT DOC 2.0: keyless global news search and monitoring.
//!
//! Requires the `gdelt` feature flag.
//!
//! GDELT indexes worldwide online news across 65 languages, updated roughly
//! every 15 minutes, with no API key. It serves the news slice of
//! `Capability::CORPORATE`.
//!
//! # Query derivation
//!
//! GDELT has no ticker vocabulary of its own, so [`fetch_news_response`]
//! (via [`corporate::build_query`]) searches GDELT for the ticker symbol
//! itself, quoted for an exact phrase match. See that function's doc comment
//! for the precision/recall tradeoff this implies.
//!
//! GDELT rejects phrases under 5 characters, so symbols shorter than that
//! (`AAPL`, `TSLA`, `AMD`, …) return `NotSupported` and dispatch
//! falls through to another CORPORATE provider. In practice GDELT serves
//! longer tickers and non-US symbols.
//!
//! GDELT has no concept of a corporate calendar (earnings/dividends/splits),
//! so the provider bridge reports [`finance_query_base::error::FinanceError::NotSupported`]
//! for that operation rather than implementing it here.

pub(crate) mod client;
pub(crate) mod corporate;
pub(crate) mod crypto;
pub(crate) mod forex;
pub(crate) mod models;

use std::time::Duration;

use client::GdeltClient;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::support::singleton::keyless_limiter;

/// Self-imposed pacing: GDELT asks callers to keep requests to roughly one
/// every 5 seconds.
const GDELT_RATE_PER_SEC: f64 = 0.2;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

keyless_limiter!(rate = GDELT_RATE_PER_SEC);

/// GDELT's `maxrecords` ceiling.
const MAX_ARTICLES: u32 = 250;

/// Build a client against the live API, reusing the shared token bucket.
fn client() -> Result<GdeltClient> {
    GdeltClient::new(DEFAULT_TIMEOUT, shared_limiter(), client::GDELT_BASE)
}

/// Reject an article count GDELT cannot serve as asked.
fn check_limit(limit: u32) -> Result<u32> {
    if limit == 0 || limit > MAX_ARTICLES {
        return Err(FinanceError::invalid_parameter(
            "limit",
            format!("GDELT serves 1 to {MAX_ARTICLES} articles, got {limit}"),
        ));
    }
    Ok(limit)
}

pub use corporate::fetch_news_response;
pub use crypto::fetch_crypto_news_response;
pub use forex::fetch_forex_news_response;

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::rate_limiter::RateLimiter;
    use std::sync::Arc;

    fn test_client(base_url: &str) -> GdeltClient {
        GdeltClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn a_failed_request_names_gdelt() {
        let error = test_client("http://127.0.0.1:1")
            .article_search("apple", "1w", 10)
            .await
            .unwrap_err();
        assert_eq!(error.provider(), Some(finance_query_base::Provider::Gdelt));
    }

    #[tokio::test]
    async fn news_limit_outside_gdelt_range_is_rejected() {
        for limit in [0, MAX_ARTICLES + 1] {
            assert!(matches!(
                fetch_crypto_news_response(limit).await,
                Err(FinanceError::InvalidParameter { .. })
            ));
            assert!(matches!(
                fetch_forex_news_response(limit).await,
                Err(FinanceError::InvalidParameter { .. })
            ));
        }
        assert_eq!(check_limit(MAX_ARTICLES).unwrap(), MAX_ARTICLES);
    }

    /// Verbatim shape from `api.gdeltproject.org/api/v2/doc/doc`, trimmed to
    /// two articles.
    fn articles_payload() -> String {
        serde_json::json!({
            "articles": [
                {
                    "url": "https://example.com/news/aapl-earnings",
                    "url_mobile": "",
                    "title": "Apple (NASDAQ: AAPL) beats earnings estimates",
                    "seendate": "20260805T113000Z",
                    "socialimage": "https://example.com/img.jpg",
                    "domain": "example.com",
                    "language": "English",
                    "sourcecountry": "United States"
                },
                {
                    "url": "https://example.fr/actu/aapl",
                    "title": "Apple annonce des resultats records",
                    "seendate": "20260805T090000Z",
                    "domain": "example.fr",
                    "language": "French",
                    "sourcecountry": "France"
                }
            ]
        })
        .to_string()
    }

    #[tokio::test]
    async fn articles_map_to_canonical_news() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(articles_payload())
            .create_async()
            .await;

        let response = test_client(&server.url())
            .article_search("\"AAPL\"", "2w", 50)
            .await
            .unwrap();

        assert_eq!(response.articles.len(), 2);
        let news: Vec<_> = response
            .articles
            .into_iter()
            .filter_map(super::corporate::to_news)
            .collect();
        assert_eq!(news[0].link, "https://example.com/news/aapl-earnings");
        assert_eq!(news[0].source.as_deref(), Some("example.com"));
        assert_eq!(
            news[0].image.as_deref(),
            Some("https://example.com/img.jpg")
        );
        assert_eq!(news[1].image, None);
        assert_eq!(news[1].published_at, Some(1_785_920_400));
    }

    #[tokio::test]
    async fn article_search_asks_for_the_newest_first() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::UrlEncoded(
                "sort".into(),
                "datedesc".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({"articles": []}).to_string())
            .create_async()
            .await;

        test_client(&server.url())
            .article_search("\"AAPL\"", "2w", 50)
            .await
            .unwrap();
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn throttled_response_maps_to_rate_limited() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(429)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .article_search("\"AAPL\"", "2w", 50)
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::RateLimited { .. }), "{err:?}");
    }

    #[tokio::test]
    async fn plain_text_throttle_message_is_not_treated_as_valid_json() {
        // GDELT answers over-quota requests with a 200 and a plain-text
        // message rather than JSON, which must not silently parse as zero articles.
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_body("Please limit requests to one every 5 seconds")
            .create_async()
            .await;

        let err = test_client(&server.url())
            .article_search("\"AAPL\"", "2w", 50)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                FinanceError::RateLimited {
                    retry_after: Some(d),
                    ..
                } if d == std::time::Duration::from_secs(5)
            ),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn http_error_maps_to_external_api_error() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(503)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .article_search("\"AAPL\"", "2w", 50)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::ExternalApi { status: 503, .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn empty_articles_array_maps_to_an_empty_vec() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({"articles": []}).to_string())
            .create_async()
            .await;

        let response = test_client(&server.url())
            .article_search("\"NOSUCHTICKER\"", "2w", 50)
            .await
            .unwrap();
        assert!(response.articles.is_empty());
    }
}
