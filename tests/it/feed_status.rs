use finance_query::feeds::{self, FeedSource};
use mockito::Server;

const RSS: &str = r#"<?xml version="1.0"?><rss><channel><item><title>Rates held</title><link>https://example.com/a</link></item></channel></rss>"#;

#[tokio::test]
async fn a_feed_answering_with_an_error_status_is_an_error() {
    let mut server = Server::new_async().await;
    let missing = server
        .mock("GET", "/missing.rss")
        .with_status(404)
        .with_body("<html><body>Not Found</body></html>")
        .create_async()
        .await;

    let result = feeds::fetch(FeedSource::Custom(format!("{}/missing.rss", server.url()))).await;

    assert!(result.is_err(), "{result:?}");
    missing.assert_async().await;
}

#[tokio::test]
async fn fetch_all_skips_a_failing_feed_and_keeps_the_rest() {
    let mut server = Server::new_async().await;
    let ok = server
        .mock("GET", "/ok.rss")
        .with_body(RSS)
        .create_async()
        .await;
    let down = server
        .mock("GET", "/down.rss")
        .with_status(503)
        .with_body(RSS.replace("/a<", "/b<"))
        .create_async()
        .await;

    let entries = feeds::fetch_all([
        FeedSource::Custom(format!("{}/ok.rss", server.url())),
        FeedSource::Custom(format!("{}/down.rss", server.url())),
    ])
    .await
    .unwrap();

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "Rates held");
    ok.assert_async().await;
    down.assert_async().await;
}
