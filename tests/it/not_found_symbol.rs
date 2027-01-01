#![cfg(feature = "massive")]

use finance_query::{Capability, FinanceError, Provider, Providers};
use mockito::{Matcher, Server};
use serde_json::json;

async fn massive_only(server: &Server) -> Providers {
    Providers::builder()
        .providers([Provider::Massive])
        .api_key(Provider::Massive, "not-found-fixture")
        .endpoint(Provider::Massive, server.url())
        .requests_per_minute(Provider::Massive, 600_000)
        .route(Capability::FUNDAMENTALS, [Provider::Massive])
        .route(Capability::FILINGS, [Provider::Massive])
        .build()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_massive_404_names_the_ticker_symbol() {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/stocks/v1/short-interest")
        .match_query(Matcher::Any)
        .with_status(404)
        .create_async()
        .await;
    let ticker = massive_only(&server)
        .await
        .ticker("ZZZZNOTREAL")
        .build()
        .await
        .unwrap();

    let err = ticker.short_interest().await.unwrap_err();

    assert!(err.is_not_found(), "{err:?}");
    assert_eq!(err.to_string(), "Symbol not found: ZZZZNOTREAL");
}

#[tokio::test]
async fn a_massive_not_found_envelope_names_the_domain_symbol_and_keeps_its_message() {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/stocks/filings/vX/index")
        .match_query(Matcher::Any)
        .with_body(json!({"status": "NOT_FOUND", "message": "Ticker not found."}).to_string())
        .create_async()
        .await;

    let err = massive_only(&server)
        .await
        .filings("ZZZZNOTREAL")
        .get()
        .await
        .unwrap_err();

    assert_eq!(err.to_string(), "Symbol not found: ZZZZNOTREAL");
    let FinanceError::SymbolNotFound { context, .. } = err else {
        panic!("expected SymbolNotFound, got {err:?}");
    };
    assert_eq!(context, "Ticker not found.");
}
