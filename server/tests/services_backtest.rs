use std::sync::Arc;

use finance_query::Providers;
use finance_query_server::{
    AppState, FeedHub, StreamHub,
    cache::Cache,
    graphql::{self, FinanceSchema},
};

async fn schema() -> FinanceSchema {
    graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    })
}

#[tokio::test]
async fn a_bad_knob_is_a_400_before_any_fetch() {
    let response = graphql::execute(
        &schema().await,
        async_graphql::Request::new(
            r#"{ backtest(symbol: "AAPL", strategy: {id: SMA_CROSSOVER}, config: {initialCapital: -1}) { symbol } }"#,
        ),
    )
    .await;
    let status = response.errors[0]
        .extensions
        .as_ref()
        .and_then(|ext| ext.get("status").cloned());
    assert_eq!(status, Some(async_graphql::Value::from(400)));
}
