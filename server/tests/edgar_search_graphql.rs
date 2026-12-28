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

async fn mocked(server: &mockito::ServerGuard) -> (Arc<Providers>, graphql::FinanceSchema) {
    let _ = finance_query::edgar::init("graphql@example.com");
    let providers = Arc::new(
        Providers::builder()
            .providers([Provider::Edgar])
            .endpoint(Provider::Edgar, server.url())
            .build()
            .await
            .unwrap(),
    );
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::clone(&providers),
    });
    (providers, schema)
}

#[tokio::test]
async fn edgar_search_drops_a_blank_forms_value() {
    let mut server = mockito::Server::new_async().await;
    let search = server
        .mock("GET", "/LATEST/search-index")
        .match_query(mockito::Matcher::Regex("^q=iphone&from=0$".into()))
        .with_body(r#"{"hits": {"total": {"value": 0}, "hits": []}}"#)
        .expect_at_least(1)
        .create_async()
        .await;
    let (providers, schema) = mocked(&server).await;

    for forms in ["", " "] {
        let query =
            format!(r#"{{ edgarSearch(query: "iphone", forms: "{forms}") {{ totalHits }} }}"#);
        let response = providers.scope(schema.execute(query)).await;
        assert!(
            response.errors.is_empty(),
            "{forms:?}: {:?}",
            response.errors
        );
    }
    search.assert_async().await;
}

#[tokio::test]
async fn edgar_facts_reads_us_gaap_for_a_blank_taxonomy() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/files/company_tickers.json")
        .with_body(r#"{"0": {"cik_str": 320193, "ticker": "AAPL", "title": "Apple Inc."}}"#)
        .create_async()
        .await;
    server
        .mock("GET", "/api/xbrl/companyfacts/CIK0000320193.json")
        .with_body(
            r#"{"cik": 320193, "entityName": "Apple Inc.", "facts": {"us-gaap": {"Revenues": {
                "label": "Revenues", "description": "Revenue",
                "units": {"USD": [{"end": "2024-09-28", "val": 1.0, "accn": "0000320193-24-000123",
                    "fy": 2024, "fp": "FY", "form": "10-K", "filed": "2024-11-01"}]}
            }}}}"#,
        )
        .create_async()
        .await;
    let (providers, schema) = mocked(&server).await;

    let response = providers
        .scope(schema.execute(
            r#"{ ticker(symbol: "AAPL") { edgarFacts(taxonomy: "") { concept taxonomy } } }"#,
        ))
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    let facts = &data["ticker"]["edgarFacts"];
    assert_eq!(facts[0]["concept"], "Revenues", "{data}");
    assert_eq!(facts[0]["taxonomy"], "us-gaap", "{data}");
}
