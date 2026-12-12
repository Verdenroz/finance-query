use std::sync::Arc;

use finance_query::Providers;
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};

async fn state() -> AppState {
    AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(
            Providers::builder()
                .providers([])
                .build()
                .await
                .expect("an empty provider set builds"),
        ),
    }
}

async fn run(query: &str) -> async_graphql::Response {
    graphql::build_schema(state().await).execute(query).await
}

fn rejection(response: &async_graphql::Response) -> (i64, &str) {
    let error = response.errors.first().expect("the query is rejected");
    let status = error
        .extensions
        .as_ref()
        .and_then(|ext| ext.get("status"))
        .and_then(|v| serde_json::to_value(v).ok())
        .and_then(|v| v.as_i64());
    (status.expect("status extension"), &error.message)
}

#[tokio::test]
async fn naming_both_strategy_and_spec_is_a_bad_request() {
    let query = r#"{ backtest(symbol: "AAPL", strategy: {id: SMA_CROSSOVER}, spec: {entry: {above: ["close", 1]}, exit: {stopLoss: 0.05}}) { symbol } }"#;
    let response = run(query).await;
    let (status, message) = rejection(&response);
    assert_eq!(status, 400);
    assert!(message.contains("strategy") && message.contains("spec"));
}

#[tokio::test]
async fn naming_neither_is_a_bad_request() {
    let response = run(r#"{ backtest(symbol: "AAPL") { symbol } }"#).await;
    assert_eq!(rejection(&response).0, 400);
}

#[tokio::test]
async fn an_invalid_spec_is_a_bad_request_with_its_path() {
    let query = r#"{ backtest(symbol: "AAPL", spec: {entry: {above: ["close", {sma: 0}]}, exit: {stopLoss: 0.05}}) { symbol } }"#;
    let response = run(query).await;
    let (status, message) = rejection(&response);
    assert_eq!(status, 400);
    assert!(message.contains("entry.above[1].sma"), "{message}");
}

#[tokio::test]
async fn an_oversized_request_body_is_refused() {
    let schema = graphql::build_schema(state().await);
    let app = graphql::graphql_routes(schema.clone()).layer(axum::Extension(schema));
    let body = format!(
        r#"{{"query":"{{ __typename }}"{}}}"#,
        " ".repeat(2 * 1024 * 1024 + 1)
    );
    let request = axum::http::Request::post("/graphql")
        .header("content-type", "application/json")
        .header("content-length", body.len())
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = tower::ServiceExt::oneshot(app, request).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::PAYLOAD_TOO_LARGE);
}
