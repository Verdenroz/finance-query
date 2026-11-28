//! Service-layer benches (`cargo soothfast measure -p finance-query-server`).
//!
//! Each item runs a service against a mockito upstream through the provider
//! endpoint override. The mock serves on another thread, so `perfcnt` counts
//! the client side only (cache key, dispatch, parsing, JSON shaping).

use finance_query::{Capability, Interval, Provider, Providers, TimeRange};
use finance_query_server::cache::Cache;
use finance_query_server::services::{chart, crypto, edgar, fred, market, quote};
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

async fn fred_fixture() -> Fixture {
    let mut upstream = Server::new_async().await;
    upstream
        .mock("GET", "/fred/series/observations")
        .match_query(Matcher::Any)
        .with_body(
            json!({"observations": [
                {"date": "2023-07-01", "value": "27610.1"},
                {"date": "2023-10-01", "value": "."}
            ]})
            .to_string(),
        )
        .create_async()
        .await;
    fixture(
        upstream,
        Provider::Fred,
        Capability::ECONOMIC,
        Some("bench"),
    )
    .await
}

async fn edgar_fixture() -> Fixture {
    let _ = finance_query::edgar::init("bench@example.com");
    let mut upstream = Server::new_async().await;
    upstream
        .mock("GET", "/files/company_tickers.json")
        .with_body(
            json!({"0": {"cik_str": 320193, "ticker": "AAPL", "title": "Apple Inc."}}).to_string(),
        )
        .create_async()
        .await;
    upstream
        .mock("GET", "/submissions/CIK0000320193.json")
        .with_body(
            json!({
                "cik": "320193", "name": "Apple Inc.", "tickers": ["AAPL"],
                "filings": {"recent": {
                    "accessionNumber": ["0000320193-24-000123"],
                    "filingDate": ["2024-11-01"], "reportDate": ["2024-09-28"],
                    "acceptanceDateTime": ["2024-11-01T06:01:36.000Z"],
                    "form": ["10-K"], "size": [1000], "isXBRL": [1], "isInlineXBRL": [1],
                    "primaryDocument": ["aapl-20240928.htm"],
                    "primaryDocDescription": ["10-K"]
                }}
            })
            .to_string(),
        )
        .create_async()
        .await;
    fixture(upstream, Provider::Edgar, Capability::FILINGS, None).await
}

async fn coingecko_fixture() -> Fixture {
    let mut upstream = Server::new_async().await;
    upstream
        .mock("GET", "/api/v3/search/trending")
        .with_body(
            json!({"coins": [{"item": {
                "id": "bitcoin", "name": "Bitcoin", "symbol": "btc",
                "market_cap_rank": 1, "price_btc": 1.0, "score": 0
            }}]})
            .to_string(),
        )
        .create_async()
        .await;
    fixture(upstream, Provider::CoinGecko, Capability::CRYPTO, None).await
}

#[soothfast::bench(group = "services", executor = runtime, setup = yahoo_fixture, alloc = 317)]
async fn quote_get_quote(fx: &Fixture) {
    let value = fx
        .providers
        .scope(quote::get_quote(&fx.cache, "AAPL", false, None))
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(group = "services", executor = runtime, setup = yahoo_fixture, alloc = 1191)]
async fn quote_get_quotes(fx: &Fixture) {
    let value = fx
        .providers
        .scope(quote::get_quotes(&fx.cache, vec!["AAPL"], false, None))
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(group = "services", executor = runtime, setup = yahoo_fixture, alloc = 339)]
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

#[soothfast::bench(group = "services", executor = runtime, setup = fmp_fixture, alloc = 172)]
async fn market_get_sector_performance(fx: &Fixture) {
    let value = market::get_sector_performance(&fx.cache, &fx.providers)
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(group = "services", executor = runtime, setup = fred_fixture)]
async fn fred_get_series_as_of(fx: &Fixture) {
    let value = fred::get_series_as_of(&fx.cache, &fx.providers, "GDP", "2024-01-15")
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(group = "services", executor = runtime, setup = edgar_fixture)]
async fn edgar_get_submissions(fx: &Fixture) {
    let value = fx
        .providers
        .scope(edgar::get_submissions(&fx.cache, "AAPL"))
        .await
        .unwrap();
    soothfast::keep(value);
}

#[soothfast::bench(group = "services", executor = runtime, setup = coingecko_fixture)]
async fn crypto_get_trending(fx: &Fixture) {
    let value = crypto::get_trending(&fx.cache, &fx.providers)
        .await
        .unwrap();
    soothfast::keep(value);
}
