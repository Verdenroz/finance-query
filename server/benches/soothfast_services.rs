//! Service-layer benches (`cargo soothfast measure -p finance-query-server`).
//!
//! Each item runs a service against a mockito upstream through the provider
//! endpoint override. The mock serves on another thread, so `perfcnt` counts
//! the client side only (cache key, dispatch, parsing, JSON shaping); `alloc`
//! counts every thread, so its numbers include the mock's allocations.
//! Allocation budgets are the measured count plus 10%, rounded up to two
//! significant figures.

use async_graphql::{Name, Variables};
use finance_query::{Capability, Interval, Provider, Providers, TimeRange};
use finance_query_server::cache::Cache;
use finance_query_server::graphql::{
    self, FinanceSchema,
    fields::{GQL_QUOTE_VALID_FIELDS, unwrap_ticker_field},
};
use finance_query_server::rate_limit::bench_hooks::FullLimiter;
use finance_query_server::services::{chart, market, quote};
use finance_query_server::{AppState, FeedHub, StreamHub};
use mockito::{Matcher, Server, ServerGuard};
use serde_json::json;
use std::sync::Arc;

soothfast::bench_main!();

struct Fixture {
    _upstream: ServerGuard,
    providers: Arc<Providers>,
    cache: Cache,
}

struct GraphqlFixture {
    _fixture: Fixture,
    schema: FinanceSchema,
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
        // A budget no bench reaches, so calls never sleep on the limiter.
        builder = builder
            .api_key(provider, key)
            .requests_per_minute(provider, u32::MAX);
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

async fn graphql_fixture() -> GraphqlFixture {
    let fixture = yahoo_fixture().await;
    let schema = graphql::build_schema(AppState {
        cache: fixture.cache.clone(),
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: fixture.providers.clone(),
    });
    GraphqlFixture {
        _fixture: fixture,
        schema,
    }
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
    alloc = 350,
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
    alloc = 1400,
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
    alloc = 380,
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
    alloc = 190,
    covers = "finance_query_server::services::market::get_sector_performance"
)]
async fn market_get_sector_performance(fx: &Fixture) {
    let value = market::get_sector_performance(&fx.cache, &fx.providers)
        .await
        .unwrap();
    soothfast::keep(value);
}

// Mirrors `GET /v2/quote/{symbol}`: the handler lives in the server binary, so
// the bench rebuilds its query and runs it through the same schema.
async fn rest_quote(fx: &GraphqlFixture, selection: &str) {
    let query = format!(
        "query GetQuote($symbol: String!, $logo: Boolean) {{ ticker(symbol: $symbol) {{ quote(logo: $logo, format: RAW) {selection} }} }}"
    );
    let mut variables = Variables::default();
    variables.insert(Name::new("symbol"), "AAPL".into());
    variables.insert(Name::new("logo"), false.into());
    let response = fx
        ._fixture
        .providers
        .scope(graphql::execute(
            &fx.schema,
            async_graphql::Request::new(query).variables(variables),
        ))
        .await;
    let data = response.data.into_json().unwrap();
    soothfast::keep(unwrap_ticker_field(data, "quote"));
}

#[soothfast::bench(
    group = "services",
    executor = runtime,
    setup = graphql_fixture,
    alloc = 1400,
    covers = "finance_query_server::graphql::build_schema"
)]
async fn rest_quote_default_selection(fx: &GraphqlFixture) {
    rest_quote(fx, &format!("{{ {} }}", GQL_QUOTE_VALID_FIELDS.join(" "))).await;
}

#[soothfast::bench(
    group = "services",
    executor = runtime,
    setup = graphql_fixture,
    alloc = 510,
    covers = "finance_query_server::graphql::build_schema"
)]
async fn rest_quote_fields_subset(fx: &GraphqlFixture) {
    rest_quote(fx, "{ symbol regularMarketPrice }").await;
}

fn full_limiter_small() -> FullLimiter {
    FullLimiter::new(1000)
}

fn full_limiter(clients: usize) -> FullLimiter {
    FullLimiter::new(clients as u32)
}

#[soothfast::bench(
    group = "rate_limit",
    setup = full_limiter_small,
    alloc = 0,
    covers = "finance_query_server::rate_limit::bench_hooks::FullLimiter::check_seen"
)]
fn rate_limit_seen_ip(limiter: &FullLimiter) {
    soothfast::keep(limiter.check_seen());
}

#[soothfast::bench(
    group = "rate_limit",
    setup_sized = full_limiter,
    sizes(1000, 5000, 10000),
    complexity = "1",
    covers = "finance_query_server::rate_limit::bench_hooks::FullLimiter::check_new"
)]
fn rate_limit_new_ip_full_table(limiter: &FullLimiter) {
    soothfast::keep(limiter.check_new());
}
