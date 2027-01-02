#![cfg(feature = "fmp")]
use finance_query::{Capability, Provider, Providers};
use mockito::{Matcher, Server};

#[tokio::test]
async fn fails_to_deliver_sends_the_trimmed_symbol() {
    let mut server = Server::new_async().await;
    let ftd = server
        .mock("GET", "/api/v4/fail_to_deliver")
        .match_query(Matcher::UrlEncoded("symbol".into(), "BRK.B".into()))
        .with_body(r#"[{"symbol":"BRK.B","date":"2024-01-15","quantity":1200.0,"price":410.5}]"#)
        .expect(1)
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Fmp])
        .api_key(Provider::Fmp, "ftd-fixture")
        .endpoint(Provider::Fmp, server.url())
        .route(Capability::FILINGS, [Provider::Fmp])
        .build()
        .await
        .unwrap();

    let records = providers
        .filings(" BRK.B ")
        .fails_to_deliver()
        .await
        .unwrap();

    assert_eq!(records.len(), 1);
    ftd.assert_async().await;
}
