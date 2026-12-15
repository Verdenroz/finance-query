use std::sync::Arc;

use finance_query::Providers;
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};

async fn status_of(query: &str) -> Option<i64> {
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    });
    let response = schema.execute(query).await;
    let error = response.errors.first()?;
    error
        .extensions
        .as_ref()
        .and_then(|ext| ext.get("status"))
        .and_then(|v| serde_json::to_value(v).ok())
        .and_then(|v| v.as_i64())
}

#[tokio::test]
async fn an_unknown_region_is_a_bad_request() {
    for query in [
        r#"{ search(query: "apple", region: "XX") { __typename } }"#,
        r#"{ lookup(query: "apple", region: "XX") { __typename } }"#,
        r#"{ marketHours(region: "XX") { __typename } }"#,
        r#"{ trending(region: "XX") { __typename } }"#,
        r#"{ marketSummary(region: "XX") { __typename } }"#,
    ] {
        assert_eq!(status_of(query).await, Some(400), "{query}");
    }
}

#[tokio::test]
async fn an_unknown_treasury_security_type_is_a_bad_request() {
    let query = r#"{ treasuryAuctions(securityType: "Bill,Bnd") { edges { cursor } } }"#;
    assert_eq!(status_of(query).await, Some(400));
}
