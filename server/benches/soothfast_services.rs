//! Service-layer benches (`cargo soothfast measure -p finance-query-server`).
//!
//! Each item runs a service against a mockito upstream through the provider
//! endpoint override. The mock serves on another thread, so `perfcnt` counts
//! the client side only (cache key, dispatch, parsing, JSON shaping); `alloc`
//! counts every thread, so its numbers include the mock's allocations.

use finance_query::{Capability, Interval, Provider, Providers, TimeRange};
use finance_query_server::cache::Cache;
use finance_query_server::services::{chart, market, quote};
use mockito::{Matcher, Server, ServerGuard};
use serde_json::json;
use std::sync::Arc;

soothfast::bench_main!();

struct Fixture {
    _upstream: ServerGuard,
    providers: Arc<Providers>,
    cache: Cache,
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

async fn fixture(
    upstream: ServerGuard,
    provider: Provider,
    capability: Capability,
    api_key: Option<&str>,
) -> Fixture {
    let mut builder = Providers::builder()
        .providers([provider])
        .endpoint(provider, upstream.url())
        .route(capability, [provider]);
    if let Some(key) = api_key {
        builder = builder.api_key(provider, key);
    }
    Fixture {
        providers: Arc::new(builder.build().await.unwrap()),
        cache: Cache::new(None).await,
        _upstream: upstream,
    }
}

async fn yahoo_fixture() -> Fixture {
    let mut upstream = Server::new_async().await;
    upstream
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    upstream
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_body(include_str!(
            "../../tests/fixtures/yahoo/quote_summary_price.json"
        ))
        .create_async()
        .await;
    upstream
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::Any)
        .with_body(include_str!("../../tests/fixtures/yahoo/batch_quote.json"))
        .create_async()
        .await;
    upstream
        .mock("GET", "/v8/finance/chart/AAPL")
        .match_query(Matcher::Any)
        .with_body(
            json!({"chart": {"result": [{
                "meta": {"symbol": "AAPL", "currency": "USD"},
                "timestamp": [1705276800, 1705363200],
                "indicators": {"quote": [{
                    "open": [1.0, 2.0], "high": [2.0, 3.0], "low": [0.5, 1.5],
                    "close": [1.5, 2.5], "volume": [10, 20]
                }]}
            }], "error": null}})
            .to_string(),
        )
        .create_async()
        .await;
    fixture(upstream, Provider::Yahoo, Capability::QUOTE, None).await
}

async fn fmp_fixture() -> Fixture {
    let mut upstream = Server::new_async().await;
    upstream
        .mock("GET", "/stable/sector-performance-snapshot")
        .match_query(Matcher::Any)
        .with_body(
            json!([
                {"date": "2025-01-15", "sector": "Technology", "exchange": "NASDAQ", "averageChange": 1.25},
                {"date": "2025-01-15", "sector": "Energy", "exchange": "NYSE", "averageChange": -0.5}
            ])
            .to_string(),
        )
        .create_async()
        .await;
    fixture(upstream, Provider::Fmp, Capability::MARKET, Some("bench")).await
}

#[soothfast::bench(
    group = "services",
    executor = runtime,
    setup = yahoo_fixture,
    alloc = 317,
    covers = "finance_query_server::services::quote::get_quote"
)]
async fn quote_get_quote(fx: &Fixture) {
    let value = fx
        .providers
        .scope(quote::get_quote(&fx.cache, "AAPL", false, None))
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(
    group = "services",
    executor = runtime,
    setup = yahoo_fixture,
    alloc = 1191,
    covers = "finance_query_server::services::quote::get_quotes"
)]
async fn quote_get_quotes(fx: &Fixture) {
    let value = fx
        .providers
        .scope(quote::get_quotes(&fx.cache, vec!["AAPL"], false, None))
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(
    group = "services",
    executor = runtime,
    setup = yahoo_fixture,
    alloc = 339,
    covers = "finance_query_server::services::chart::get_chart"
)]
async fn chart_get_chart(fx: &Fixture) {
    let value = fx
        .providers
        .scope(chart::get_chart(
            &fx.cache,
            "AAPL",
            Interval::OneDay,
            TimeRange::OneMonth,
            None,
            None,
            false,
            false,
        ))
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(
    group = "services",
    executor = runtime,
    setup = fmp_fixture,
    alloc = 172,
    covers = "finance_query_server::services::market::get_sector_performance"
)]
async fn market_get_sector_performance(fx: &Fixture) {
    let value = market::get_sector_performance(&fx.cache, &fx.providers)
        .await
        .unwrap();
    soothfast::keep(value);
}
