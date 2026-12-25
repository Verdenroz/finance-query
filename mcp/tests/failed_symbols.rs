use std::sync::Arc;

use finance_query::{Provider, Providers};
use finance_query_mcp::tools::{calendar, market};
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
