use std::sync::Arc;

use finance_query::{Provider, Providers};
use finance_query_mcp::tools::{calendar, market, quotes};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use rmcp::model::CallToolResult;
use serde_json::Value;

fn body(result: CallToolResult) -> Value {
    serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap()
}

#[tokio::test]
async fn calendar_and_indices_tools_return_errors_beside_results() {
    // Nothing listens on the discard port, so every symbol fails offline.
    let providers = Providers::builder()
        .providers([Provider::Yahoo])
        .endpoint(Provider::Yahoo, "http://127.0.0.1:9")
        .build()
        .await
        .unwrap();
    let providers = Arc::new(providers);
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: providers.clone(),
    });

    let events = providers
        .scope(calendar::get_calendar(&schema, "AAPL".into(), None, None))
        .await
        .unwrap();
    let events = body(events);
    assert!(events["events"].is_array(), "{events}");
    assert_eq!(events["errors"][0]["symbol"], "AAPL", "{events}");

    let indices = providers
        .scope(market::get_indices(&schema, None, None))
        .await
        .unwrap();
    let indices = body(indices);
    assert!(indices["quotes"].is_array(), "{indices}");
    assert!(indices["errors"][0]["message"].is_string(), "{indices}");
}

#[tokio::test]
async fn batch_quote_errors_hide_a_refused_credential() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    server
        .mock("GET", "/v7/finance/quote")
        .match_query(mockito::Matcher::Any)
        .with_status(500)
        .create_async()
        .await;
    server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(mockito::Matcher::Any)
        .with_body(include_str!(
            "../../tests/fixtures/yahoo/quote_summary_price.json"
        ))
        .create_async()
        .await;
    server
        .mock("GET", "/v10/finance/quoteSummary/BAD")
        .match_query(mockito::Matcher::Any)
        .with_status(401)
        .create_async()
        .await;
    let providers = Arc::new(
        Providers::builder()
            .providers([Provider::Yahoo])
            .endpoint(Provider::Yahoo, server.url())
            .build()
            .await
            .unwrap(),
    );
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: providers.clone(),
    });

    let quotes = providers
        .scope(quotes::get_quote(
            &schema,
            "AAPL,BAD".into(),
            None,
            Some("symbol".into()),
            None,
            None,
        ))
        .await
        .unwrap();

    let quotes = body(quotes);
    assert_eq!(
        quotes["errors"],
        serde_json::json!([{"symbol": "BAD", "message": "yahoo refused the server's credentials"}]),
        "{quotes}"
    );
}
