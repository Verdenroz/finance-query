use std::sync::Arc;

use finance_query::{Capability, Provider, Providers};
use finance_query_mcp::tools::fred;
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use mockito::{Matcher, Server};
use serde_json::{Value, json};

#[tokio::test]
async fn fred_series_as_of_tool_reports_the_series_id() {
    // Sole test in this binary, so nothing reads the environment concurrently.
    unsafe { std::env::set_var("FRED_API_KEY", "fixture") };
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/fred/series/observations")
        .match_query(Matcher::Any)
        .with_body(json!({"observations": [{"date": "2023-07-01", "value": "1.5"}]}).to_string())
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Fred])
        .api_key(Provider::Fred, "fixture")
        .endpoint(Provider::Fred, server.url())
        .route(Capability::ECONOMIC, [Provider::Fred])
        .build()
        .await
        .unwrap();
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(providers),
    });

    let result = fred::get_fred_series(
        &schema,
        "GDP".into(),
        None,
        None,
        None,
        Some("2024-01-15".into()),
    )
    .await
    .unwrap();

    let body: Value = serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(body["id"], "GDP", "{body}");
}
