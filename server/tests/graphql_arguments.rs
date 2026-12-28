use std::sync::Arc;

use finance_query::{Interval, Providers, TimeRange};
use finance_query_server::params::RiskQuery;
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};

async fn schema() -> graphql::FinanceSchema {
    graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    })
}

async fn execute(query: &str) -> async_graphql::Response {
    schema().await.execute(query).await
}

async fn status_of(query: &str) -> Option<i64> {
    let response = execute(query).await;
    let error = response.errors.first()?;
    error
        .extensions
        .as_ref()
        .and_then(|ext| ext.get("status"))
        .and_then(|v| serde_json::to_value(v).ok())
        .and_then(|v| v.as_i64())
}

#[tokio::test]
async fn an_unknown_region_is_a_bad_request() {
    for query in [
        r#"{ search(query: "apple", region: "XX") { __typename } }"#,
        r#"{ lookup(query: "apple", region: "XX") { __typename } }"#,
        r#"{ marketHours(region: "XX") { __typename } }"#,
        r#"{ trending(region: "XX") { __typename } }"#,
        r#"{ marketSummary(region: "XX") { __typename } }"#,
    ] {
        assert_eq!(status_of(query).await, Some(400), "{query}");
    }
}

#[tokio::test]
async fn an_unknown_treasury_security_type_is_a_bad_request() {
    let query = r#"{ treasuryAuctions(securityType: "Bill,Bnd") { edges { cursor } } }"#;
    assert_eq!(status_of(query).await, Some(400));
}

#[tokio::test]
async fn cache_keyed_arguments_are_bounded() {
    let long = "a".repeat(129);
    for query in [
        format!(r#"{{ search(query: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ lookup(query: "apple", lang: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ cryptoSearch(query: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ cryptoCoin(id: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ treasuryAuctions(securityTerm: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ protocolTvl(id: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ protocolTvlHistory(id: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ fredSeries(id: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ commitmentsOfTraders(symbol: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ quoteType(symbol: "{long}") {{ __typename }} }}"#),
        r#"{ search(query: "apple", quotes: 101) { __typename } }"#.to_string(),
        r#"{ lookup(query: "apple", count: 101) { __typename } }"#.to_string(),
        r#"{ cryptoCoins(count: 251) { __typename } }"#.to_string(),
        r#"{ cryptoNews(limit: 251) { __typename } }"#.to_string(),
        r#"{ forexNews(limit: 251) { __typename } }"#.to_string(),
        r#"{ treasuryAuctions(count: 1001) { __typename } }"#.to_string(),
        r#"{ ticker(symbol: "AAPL") { pressReleases(limit: 51) { __typename } } }"#.to_string(),
    ] {
        let response = execute(&query).await;
        let message = &response.errors.first().expect(&query).message;
        assert!(message.contains("must be at most"), "{query}: {message}");
    }
}

#[tokio::test]
async fn risk_defaults_to_one_day_over_one_year_as_on_rest() {
    let rest: RiskQuery = serde_json::from_str("{}").unwrap();
    assert_eq!(rest.interval, Interval::OneDay);
    assert_eq!(rest.range, TimeRange::OneYear);

    let sdl = schema().await.sdl();
    assert!(
        sdl.contains("risk(interval: GqlInterval! = ONE_DAY, range: GqlTimeRange! = ONE_YEAR,")
    );
}

#[tokio::test]
async fn a_negative_treasury_year_is_a_bad_request() {
    let query = r#"{ treasuryYields(year: -1) { pageInfo { hasNextPage } } }"#;
    assert_eq!(status_of(query).await, Some(400));
}

#[tokio::test]
async fn a_negative_count_argument_is_a_bad_request() {
    use finance_query::Provider;

    // Nothing listens on the discard port, so an accepted call stays offline.
    let mut builder = Providers::builder().providers([Provider::Yahoo, Provider::Edgar]);
    for provider in [Provider::Yahoo, Provider::Edgar] {
        builder = builder.endpoint(provider, "http://127.0.0.1:9");
    }
    let providers = Arc::new(builder.build().await.unwrap());
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::clone(&providers),
    });
    for (query, param) in [
        (
            r#"{ ticker(symbol: "AAPL") { transcripts(limit: -1) { __typename } } }"#,
            "`limit`",
        ),
        (
            r#"{ edgarSearch(query: "iphone", from: -50) { totalHits } }"#,
            "`from`",
        ),
    ] {
        let response = providers.scope(schema.execute(query)).await;
        let error = response.errors.first().expect(query);
        assert!(error.message.contains(param), "{query}: {}", error.message);
        let status = error
            .extensions
            .as_ref()
            .and_then(|ext| ext.get("status"))
            .and_then(|v| serde_json::to_value(v).ok());
        assert_eq!(status, Some(serde_json::json!(400)), "{query}");
    }
}
