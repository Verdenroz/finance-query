use std::sync::Arc;

use finance_query::translation::{Lang, TranslationBackend, set_backend};
use finance_query::{LookupType, Provider, Providers};
use finance_query_server::cache::Cache;
use finance_query_server::services::search;
use mockito::{Matcher, Server};
use serde_json::json;

struct TaggingBackend;

#[async_trait::async_trait]
impl TranslationBackend for TaggingBackend {
    async fn translate_batch(
        &self,
        texts: &[String],
        target: &Lang,
    ) -> finance_query::Result<Vec<String>> {
        Ok(texts
            .iter()
            .map(|text| format!("[{}] {text}", target.code()))
            .collect())
    }
}

#[tokio::test]
async fn lookup_translates_the_names_enrichment_adds() {
    set_backend(Arc::new(TaggingBackend));
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    server
        .mock("GET", "/v1/finance/lookup")
        .match_query(Matcher::Any)
        .with_body(
            json!({"finance": {"result": [{
                "documents": [{"symbol": "AAPL", "shortName": "Apple"}],
                "start": 0,
                "count": 1
            }]}})
            .to_string(),
        )
        .create_async()
        .await;
    server
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::Any)
        .with_body(include_str!("../../tests/fixtures/yahoo/batch_quote.json"))
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Yahoo])
        .endpoint(Provider::Yahoo, server.url())
        .build()
        .await
        .unwrap();
    let cache = Cache::new(None).await;

    let value = providers
        .scope(search::lookup(
            &cache,
            "apple",
            LookupType::All,
            1,
            false,
            None,
            Some("fr"),
        ))
        .await
        .unwrap();

    let quote = &value["quotes"][0];
    assert_eq!(quote["shortName"], "[fr] Apple", "{value}");
    assert_eq!(quote["longName"], "[fr] Apple Inc.", "{value}");
}
