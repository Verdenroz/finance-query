use finance_query::{Provider, Providers};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use std::sync::Arc;

#[tokio::test]
async fn edgar_search_rejects_a_size_outside_one_to_one_hundred() {
    let providers = Providers::builder()
        .providers([Provider::Edgar])
        .build()
        .await
        .unwrap();
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(providers),
    });

    for size in [0, 101] {
        let query = format!(r#"{{ edgarSearch(query: "iphone", size: {size}) {{ totalHits }} }}"#);
        let response = schema.execute(query).await;
        assert_eq!(
            response.errors[0].message, "`size` must be between 1 and 100",
            "size {size}"
        );
    }
}
