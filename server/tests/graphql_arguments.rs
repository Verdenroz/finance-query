use std::sync::Arc;

use finance_query::{Interval, Providers, TimeRange};
use finance_query_server::limits::NO_SYMBOLS;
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
async fn symbol_arguments_are_bounded() {
    let long = "a".repeat(129);
    for query in [
        format!(r#"{{ ticker(symbol: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ symbolDetails(symbol: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ commodity(symbol: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ futures(symbol: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ forex(from: "{long}", to: "USD") {{ __typename }} }}"#),
        format!(r#"{{ forex(from: "EUR", to: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ edgarCik(symbol: "{long}") {{ __typename }} }}"#),
        format!(r#"{{ indexConstituents(symbol: "{long}") {{ __typename }} }}"#),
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
async fn an_empty_symbol_list_is_a_bad_request() {
    let roots = [
        "quotes(symbols: LIST) { __typename }",
        "charts(symbols: LIST) { __typename }",
        "spark(symbols: LIST) { __typename }",
        "optionsBatch(symbols: LIST) { __typename }",
        "splitsBatch(symbols: LIST) { __typename }",
        "capitalGainsBatch(symbols: LIST) { __typename }",
        "dividendsBatch(symbols: LIST) { __typename }",
        "indicatorsBatch(symbols: LIST) { __typename }",
        "recommendationsBatch(symbols: LIST) { __typename }",
        "financialsBatch(symbols: LIST, statement: INCOME) { __typename }",
        "calendar(symbols: LIST) { __typename }",
    ];
    for root in roots {
        for list in ["[]", r#"[" ", ""]"#] {
            let query = format!("{{ {} }}", root.replace("LIST", list));
            let response = execute(&query).await;
            let error = response.errors.first().expect(&query);
            assert!(
                error.message.contains(NO_SYMBOLS),
                "{query}: {}",
                error.message
            );
            assert_eq!(status_of(&query).await, Some(400), "{query}");
        }
    }
}

#[tokio::test]
async fn a_present_but_empty_source_list_is_a_bad_request() {
    for list in ["[]", r#"[" "]"#] {
        let query = format!("{{ feeds(sources: {list}) {{ __typename }} }}");
        let response = execute(&query).await;
        let error = response.errors.first().expect(&query);
        assert!(
            error.message.contains("at least one source is required"),
            "{query}: {}",
            error.message
        );
        assert_eq!(status_of(&query).await, Some(400), "{query}");
    }
}

#[tokio::test]
async fn a_zero_news_count_is_a_bad_request() {
    for query in [
        "{ news(count: 0) { __typename } }",
        r#"{ ticker(symbol: "AAPL") { news(count: 0) { __typename } } }"#,
    ] {
        let response = execute(query).await;
        let error = response.errors.first().expect(query);
        assert!(
            error.message.contains("count"),
            "{query}: {}",
            error.message
        );
        assert_eq!(status_of(query).await, Some(400), "{query}");
    }
}

#[tokio::test]
async fn treasury_auctions_from_after_to_is_a_bad_request() {
    let query = r#"{ treasuryAuctions(from: "2026-02-01", to: "2026-01-01") { __typename } }"#;
    let response = execute(query).await;
    let error = response.errors.first().expect(query);
    assert!(error.message.contains("`from`"), "{}", error.message);
    assert_eq!(status_of(query).await, Some(400));
}

#[tokio::test]
async fn edgar_search_start_after_end_is_a_bad_request() {
    let query = r#"{ edgarSearch(query: "x", startDate: "2026-02-01", endDate: "2026-01-01") { __typename } }"#;
    let response = execute(query).await;
    let error = response.errors.first().expect(query);
    assert!(error.message.contains("`startDate`"), "{}", error.message);
    assert_eq!(status_of(query).await, Some(400));
}

#[tokio::test]
async fn a_search_asking_for_nothing_is_a_bad_request() {
    let query = r#"{ search(query: "apple", quotes: 0, news: 0) { __typename } }"#;
    let response = execute(query).await;
    let error = response.errors.first().expect(query);
    assert!(error.message.contains("quotes"), "{}", error.message);
    assert_eq!(status_of(query).await, Some(400));
}

async fn first_stream_error(query: &str) -> async_graphql::ServerError {
    use futures_util::StreamExt;
    let schema = schema().await;
    let mut stream = schema.execute_stream(query);
    let response = stream.next().await.expect(query);
    response.errors.into_iter().next().expect(query)
}

fn status(error: &async_graphql::ServerError) -> Option<i64> {
    error
        .extensions
        .as_ref()
        .and_then(|ext| ext.get("status"))
        .and_then(|v| serde_json::to_value(v).ok())
        .and_then(|v| v.as_i64())
}

#[tokio::test]
async fn input_errors_carry_a_bad_request_status() {
    let query = r#"{ feeds(sources: ["nope"]) { __typename } }"#;
    assert_eq!(status_of(query).await, Some(400), "{query}");
    for query in [
        r#"subscription { feedStream(sources: ["nope"]) { title } }"#,
        "subscription { feedStream(sources: []) { title } }",
        "subscription { priceAlerts(rules: []) { threshold } }",
        "subscription { priceStream(symbols: []) { symbol } }",
        r#"subscription { priceStream(symbols: [" "]) { symbol } }"#,
    ] {
        let error = first_stream_error(query).await;
        assert_eq!(status(&error), Some(400), "{query}: {}", error.message);
    }
}

#[tokio::test]
async fn a_blank_symbol_is_a_bad_request() {
    let roots = [
        "ticker(symbol: SYMBOL) { quote { __typename } }",
        "edgarCik(symbol: SYMBOL) { __typename }",
        "symbolDetails(symbol: SYMBOL) { __typename }",
        "commodity(symbol: SYMBOL) { __typename }",
        "futures(symbol: SYMBOL) { __typename }",
        "indexConstituents(symbol: SYMBOL) { __typename }",
    ];
    for root in roots {
        for symbol in [r#""""#, r#""  ""#] {
            let query = format!("{{ {} }}", root.replace("SYMBOL", symbol));
            let response = execute(&query).await;
            let error = response.errors.first().expect(&query);
            assert!(
                error.message.contains(NO_SYMBOLS),
                "{query}: {}",
                error.message
            );
            assert_eq!(status_of(&query).await, Some(400), "{query}");
        }
    }
}

#[tokio::test]
async fn a_blank_risk_benchmark_means_no_benchmark() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    server
        .mock("GET", "/v8/finance/chart/AAPL")
        .match_query(mockito::Matcher::Any)
        .with_body(
            serde_json::json!({"chart": {"result": [{
                "meta": {"symbol": "AAPL", "currency": "USD"},
                "timestamp": [1705276800, 1705363200, 1705449600, 1705536000, 1705622400],
                "indicators": {"quote": [{
                    "open": [1.0, 2.0, 2.0, 3.0, 2.5], "high": [2.0, 3.0, 3.0, 3.5, 3.0],
                    "low": [0.5, 1.5, 1.5, 2.5, 2.0], "close": [1.5, 2.5, 2.0, 3.0, 2.8],
                    "volume": [10, 20, 30, 40, 50]
                }]}
            }], "error": null}})
            .to_string(),
        )
        .create_async()
        .await;
    let providers = Arc::new(
        Providers::builder()
            .providers([finance_query::Provider::Yahoo])
            .endpoint(finance_query::Provider::Yahoo, server.url())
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

    for benchmark in ["", " "] {
        let query = format!(
            r#"{{ ticker(symbol: "AAPL") {{ risk(benchmark: "{benchmark}") {{ __typename }} }} }}"#
        );
        let response = providers.scope(schema.execute(query)).await;
        assert!(
            response.errors.is_empty(),
            "{benchmark:?}: {:?}",
            response.errors
        );
    }
}

#[tokio::test]
async fn a_batch_symbol_with_a_comma_is_a_bad_request() {
    for query in [
        r#"{ quotes(symbols: ["AAPL,MSFT"]) { __typename } }"#,
        r#"{ spark(symbols: ["AAPL", "MSFT,GOOG"]) { __typename } }"#,
        r#"{ calendar(symbols: ["AAPL,MSFT"]) { __typename } }"#,
    ] {
        let response = execute(query).await;
        let error = response.errors.first().expect(query);
        assert!(
            error.message.contains("comma"),
            "{query}: {}",
            error.message
        );
        assert_eq!(status_of(query).await, Some(400), "{query}");
    }
}

#[tokio::test]
async fn a_crypto_coin_id_with_a_comma_is_a_bad_request() {
    let query = r#"{ cryptoCoin(id: "bitcoin,ethereum") { __typename } }"#;
    assert_eq!(status_of(query).await, Some(400), "{query}");
}

#[tokio::test]
async fn a_blank_symbol_is_a_bad_request_on_every_single_symbol_root() {
    let roots = [
        "indexConstituentChanges(symbol: SYMBOL) { __typename }",
        "gdeltNews(symbol: SYMBOL) { __typename }",
        "commitmentsOfTraders(symbol: SYMBOL) { __typename }",
        "quoteType(symbol: SYMBOL) { __typename }",
        "backtest(symbol: SYMBOL) { __typename }",
    ];
    for root in roots {
        let query = format!("{{ {} }}", root.replace("SYMBOL", r#"" ""#));
        let response = execute(&query).await;
        let error = response.errors.first().expect(&query);
        assert!(
            error.message.contains(NO_SYMBOLS),
            "{query}: {}",
            error.message
        );
        assert_eq!(status_of(&query).await, Some(400), "{query}");
    }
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
