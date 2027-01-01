use finance_query::{Capability, Provider, Providers};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use mockito::{Matcher, Server, ServerGuard};
use serde_json::{Value, json};
use std::sync::Arc;

async fn execute(server: &ServerGuard, query: &str) -> Value {
    let providers = Providers::builder()
        .providers([Provider::Yahoo])
        .endpoint(Provider::Yahoo, server.url())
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
    let response = providers.scope(schema.execute(query)).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap()
}

async fn yahoo() -> ServerGuard {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    server
}

#[tokio::test]
async fn calendar_lists_a_failed_symbol_beside_the_events() {
    let mut server = yahoo().await;
    let earnings = chrono::Utc::now().timestamp() + 5 * 86_400;
    let mut summary: Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/yahoo/quote_summary_price.json"
    ))
    .unwrap();
    summary["quoteSummary"]["result"][0]["calendarEvents"] =
        json!({"earnings": {"earningsDate": [{"raw": earnings}]}});
    server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_body(summary.to_string())
        .create_async()
        .await;
    server
        .mock("GET", "/v7/finance/options/AAPL")
        .match_query(Matcher::Any)
        .with_body(json!({"optionChain": {"result": [], "error": null}}).to_string())
        .create_async()
        .await;
    server
        .mock("GET", "/v10/finance/quoteSummary/BADSYM")
        .match_query(Matcher::Any)
        .with_status(404)
        .create_async()
        .await;

    let data = execute(
        &server,
        r#"{ calendar(symbols: ["AAPL", "BADSYM"]) { events { symbol } errors { symbol message } } }"#,
    )
    .await;

    assert_eq!(data["calendar"]["events"], json!([{"symbol": "AAPL"}]));
    let errors = data["calendar"]["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["symbol"], "BADSYM");
    assert!(!errors[0]["message"].as_str().unwrap().is_empty());
}

/// The calendar for AAPL from a mocked Yahoo, with release dates from FRED at `fred`.
async fn economic_calendar(server: &mut ServerGuard, fred: String) -> Value {
    server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_body(include_str!(
            "../../tests/fixtures/yahoo/quote_summary_price.json"
        ))
        .create_async()
        .await;
    server
        .mock("GET", "/v7/finance/options/AAPL")
        .match_query(Matcher::Any)
        .with_body(json!({"optionChain": {"result": [], "error": null}}).to_string())
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Yahoo, Provider::Fred])
        .endpoint(Provider::Yahoo, server.url())
        .api_key(Provider::Fred, "fixture")
        .endpoint(Provider::Fred, fred)
        .route(Capability::ECONOMIC, [Provider::Fred])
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

    let response = providers
        .scope(schema.execute(
            r#"{ calendar(symbols: ["AAPL"]) { errors { symbol } economicError { message } } }"#,
        ))
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap()
}

#[tokio::test]
async fn calendar_reports_a_transient_economic_failure() {
    let mut server = yahoo().await;
    server
        .mock("GET", "/fred/releases/dates")
        .match_query(Matcher::Any)
        .with_status(503)
        .create_async()
        .await;
    let fred = server.url();

    let data = economic_calendar(&mut server, fred).await;

    assert_eq!(data["calendar"]["errors"], json!([]));
    let message = data["calendar"]["economicError"]["message"].as_str();
    assert!(message.is_some_and(|m| !m.is_empty()), "{data}");
}

#[tokio::test]
async fn an_unreachable_economic_provider_names_no_host() {
    let mut server = yahoo().await;

    let data = economic_calendar(&mut server, "http://127.0.0.1:9".to_string()).await;

    assert_eq!(
        data["calendar"]["economicError"]["message"], "Request to upstream failed",
        "{data}"
    );
    assert!(!data.to_string().contains("127.0.0.1"), "{data}");
}

#[tokio::test]
async fn calendar_trims_symbols_and_drops_blanks() {
    let mut server = yahoo().await;
    let earnings = chrono::Utc::now().timestamp() + 5 * 86_400;
    let mut summary: Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/yahoo/quote_summary_price.json"
    ))
    .unwrap();
    summary["quoteSummary"]["result"][0]["calendarEvents"] =
        json!({"earnings": {"earningsDate": [{"raw": earnings}]}});
    server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_body(summary.to_string())
        .create_async()
        .await;
    server
        .mock("GET", "/v7/finance/options/AAPL")
        .match_query(Matcher::Any)
        .with_body(json!({"optionChain": {"result": [], "error": null}}).to_string())
        .create_async()
        .await;

    let data = execute(
        &server,
        r#"{ calendar(symbols: [" AAPL ", " "]) { events { symbol } errors { symbol message } } }"#,
    )
    .await;

    assert_eq!(data["calendar"]["errors"], json!([]));
    assert_eq!(data["calendar"]["events"], json!([{"symbol": "AAPL"}]));
}

#[tokio::test]
async fn indices_lists_failed_symbols_beside_the_quotes() {
    let mut server = yahoo().await;
    let mut batch: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/yahoo/batch_quote.json")).unwrap();
    let mut quote = batch["quoteResponse"]["result"][0].take();
    quote["symbol"] = json!("DX-Y.NYB");
    batch["quoteResponse"]["result"] = json!([quote]);
    server
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::Any)
        .with_body(batch.to_string())
        .create_async()
        .await;

    let data = execute(
        &server,
        "{ indices(region: CURRENCIES) { quotes { symbol } errors { symbol message } } }",
    )
    .await;

    assert_eq!(data["indices"]["quotes"], json!([{"symbol": "DX-Y.NYB"}]));
    let mut failed: Vec<&str> = data["indices"]["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["symbol"].as_str().unwrap())
        .collect();
    failed.sort_unstable();
    assert_eq!(failed, ["^XDA", "^XDB", "^XDE", "^XDN"]);
}
