use finance_query::{Capability, Provider, Providers, Screener, ScreenerOptions, Sector};
use finance_query_server::cache::Cache;
use finance_query_server::services::{commodity_futures, market};
use mockito::{Matcher, Server};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn market_services_reach_the_mocked_yahoo_and_map_errors() {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    let trending = server
        .mock("GET", "/v1/finance/trending/US")
        .match_query(Matcher::Any)
        .with_body(
            json!({"finance": {"result": [{"quotes": [{"symbol": "AAPL"}, {"symbol": "SPY"}]}]}})
                .to_string(),
        )
        .create_async()
        .await;
    let batch = server
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::Any)
        .with_body(include_str!("../../tests/fixtures/yahoo/batch_quote.json"))
        .expect_at_least(2)
        .create_async()
        .await;
    let summary = server
        .mock("GET", "/v6/finance/quote/marketSummary")
        .match_query(Matcher::Any)
        .with_body(json!({"marketSummaryResponse": {"result": []}}).to_string())
        .create_async()
        .await;
    let screener = server
        .mock("GET", "/v1/finance/screener/predefined/saved")
        .match_query(Matcher::Any)
        .with_body(
            json!({"finance": {"result": [{"canonicalName": "DAY_GAINERS", "quotes": []}]}})
                .to_string(),
        )
        .create_async()
        .await;
    let sector = server
        .mock("GET", "/v1/finance/sectors/technology")
        .match_query(Matcher::Any)
        .with_body(json!({"data": {"name": "Technology", "key": "technology"}}).to_string())
        .create_async()
        .await;
    let industry = server
        .mock("GET", "/v1/finance/industries/semiconductors")
        .match_query(Matcher::Any)
        .with_body(json!({"data": {"name": "Semiconductors", "key": "semiconductors"}}).to_string())
        .create_async()
        .await;
    let futures = server
        .mock("GET", "/v10/finance/quoteSummary/ES=F")
        .match_query(Matcher::Any)
        .with_body(include_str!(
            "../../tests/fixtures/yahoo/quote_summary_price.json"
        ))
        .create_async()
        .await;
    let failing = server
        .mock("GET", "/v1/finance/sectors/energy")
        .match_query(Matcher::Any)
        .with_status(500)
        .create_async()
        .await;

    let providers = Arc::new(
        Providers::builder()
            .providers([Provider::Yahoo])
            .endpoint(Provider::Yahoo, server.url())
            .route(Capability::FUTURES, [Provider::Yahoo])
            .build()
            .await
            .unwrap(),
    );
    let cache = Cache::new(None).await;

    let value = providers
        .scope(market::get_trending(&cache, None))
        .await
        .unwrap();
    assert_eq!(value[0]["symbol"], "AAPL");
    trending.assert_async().await;

    providers
        .scope(market::get_indices(&cache, None))
        .await
        .unwrap();
    batch.assert_async().await;

    providers
        .scope(market::get_market_summary(&cache, None, None))
        .await
        .unwrap();
    summary.assert_async().await;

    providers
        .scope(market::get_screener(
            &cache,
            Screener::DayGainers,
            ScreenerOptions::new().count(5).unwrap(),
        ))
        .await
        .unwrap();
    screener.assert_async().await;

    let value = providers
        .scope(market::get_sector(
            &cache,
            Sector::Technology,
            "technology",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(value["name"], "Technology");
    sector.assert_async().await;

    let value = providers
        .scope(market::get_industry(
            &cache,
            finance_query::Industry::Semiconductors,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(value["name"], "Semiconductors");
    industry.assert_async().await;

    providers
        .scope(commodity_futures::get_futures_quote(
            &cache, &providers, "ES=F",
        ))
        .await
        .unwrap();
    futures.assert_async().await;

    let err = providers
        .scope(market::get_sector(&cache, Sector::Energy, "energy", None))
        .await
        .unwrap_err();
    assert!(!err.to_string().is_empty());
    failing.assert_async().await;
}

#[tokio::test]
async fn a_sector_with_no_positive_pe_is_listed_without_one() {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    let mut page: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/yahoo/custom_screener_equity.json"
    ))
    .unwrap();
    page["finance"]["result"][0]["records"] = json!([]);
    let screener = server
        .mock("POST", "/v1/finance/screener")
        .match_query(Matcher::Any)
        .with_body(page.to_string())
        .expect(Sector::all().len())
        .create_async()
        .await;
    let providers = Arc::new(
        Providers::builder()
            .providers([Provider::Yahoo])
            .endpoint(Provider::Yahoo, server.url())
            .build()
            .await
            .unwrap(),
    );
    let cache = Cache::new(None).await;

    let value = providers
        .scope(market::get_sector_pe(&cache, &providers))
        .await
        .unwrap();

    let rows = value.as_array().unwrap();
    assert_eq!(rows.len(), Sector::all().len(), "{value}");
    assert!(rows.iter().all(|row| row["pe"].is_null()), "{value}");
    screener.assert_async().await;
}
