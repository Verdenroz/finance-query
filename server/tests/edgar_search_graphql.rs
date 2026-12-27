use finance_query::{Provider, Providers};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use std::sync::Arc;

async fn schema() -> graphql::FinanceSchema {
    let providers = Providers::builder()
        .providers([Provider::Edgar])
        .build()
        .await
        .unwrap();
    graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(providers),
    })
}

#[tokio::test]
async fn edgar_search_rejects_a_size_outside_one_to_one_hundred() {
    let schema = schema().await;

    for size in [0, 101] {
        let query = format!(r#"{{ edgarSearch(query: "iphone", size: {size}) {{ totalHits }} }}"#);
        let response = schema.execute(query).await;
        assert_eq!(
            response.errors[0].message, "`size` must be between 1 and 100",
            "size {size}"
        );
    }
}

#[tokio::test]
async fn edgar_search_caps_the_query_and_forms() {
    let schema = schema().await;
    let query = "x".repeat(513);
    let forms = "x".repeat(129);

    for args in [
        format!(r#"query: "{query}""#),
        format!(r#"query: "iphone", forms: "{forms}""#),
    ] {
        let response = schema
            .execute(format!("{{ edgarSearch({args}) {{ totalHits }} }}"))
            .await;
        assert!(
            response.errors[0].message.contains("must be at most"),
            "{args}"
        );
    }
}
