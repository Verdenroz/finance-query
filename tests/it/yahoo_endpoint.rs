use finance_query::{
    EquityField, EquityRegion, EquityScreenerQuery, FinanceError, FundField, Interval, Provider,
    Providers, Region, ScreenCriteria, Screener, ScreenerOptions, Sector, TimeRange, finance,
    format::Raw,
};
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::json;

const SUMMARY: &str = include_str!("../fixtures/yahoo/quote_summary_price.json");
const BATCH: &str = include_str!("../fixtures/yahoo/batch_quote.json");

async fn crumb(server: &mut ServerGuard, hits: usize) -> Mock {
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .expect(hits)
        .create_async()
        .await
}

async fn providers(server: &ServerGuard) -> Providers {
    Providers::builder()
        .endpoint(Provider::Yahoo, server.url())
        .build()
        .await
        .unwrap()
}

fn chart_body() -> String {
    json!({"chart": {"result": [{
        "meta": {"symbol": "AAPL", "currency": "USD"},
        "timestamp": [1705276800, 1705363200],
        "indicators": {"quote": [{
            "open": [1.0, 2.0], "high": [2.0, 3.0], "low": [0.5, 1.5],
            "close": [1.5, 2.5], "volume": [10, 20]
        }]}
    }], "error": null}})
    .to_string()
}

#[tokio::test]
async fn ticker_quote_hits_quote_summary_with_one_crumb() {
    let mut server = Server::new_async().await;
    let crumb = crumb(&mut server, 1).await;
    let summary = server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_body(SUMMARY)
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let ticker = providers.ticker("AAPL").build().await.unwrap();
    let quote = ticker.quote::<Raw>().await.unwrap();
    assert_eq!(quote.symbol, "AAPL");
    crumb.assert_async().await;
    summary.assert_async().await;
}

#[tokio::test]
async fn tickers_quotes_and_charts_hit_the_mock() {
    let mut server = Server::new_async().await;
    let crumb = crumb(&mut server, 1).await;
    let quotes = server
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::Any)
        .with_body(BATCH)
        .expect(1)
        .create_async()
        .await;
    let chart = server
        .mock("GET", "/v8/finance/chart/AAPL")
        .match_query(Matcher::Any)
        .with_body(chart_body())
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let tickers = providers.tickers(["AAPL"]).build().await.unwrap();
    assert!(!tickers.quotes().await.unwrap().quotes.is_empty());
    let charts = tickers
        .charts(Interval::OneDay, TimeRange::OneMonth)
        .await
        .unwrap();
    assert_eq!(charts.charts.len(), 1);
    crumb.assert_async().await;
    quotes.assert_async().await;
    chart.assert_async().await;
}

#[tokio::test]
async fn domain_charts_report_the_requested_range() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let _chart = server
        .mock("GET", "/v8/finance/chart/%5EGSPC")
        .match_query(Matcher::Any)
        .with_body(chart_body())
        .create_async()
        .await;
    let providers = providers(&server).await;
    for (interval, range) in [
        (Interval::OneDay, TimeRange::OneMonth),
        (Interval::OneDay, TimeRange::Max),
    ] {
        let chart = providers
            .index("^GSPC")
            .chart(interval, range)
            .await
            .unwrap();
        assert_eq!(chart.range, Some(range));
    }
}

#[tokio::test]
async fn intraday_ranges_yahoo_cannot_serve_fail_before_the_request() {
    let mut server = Server::new_async().await;
    let chart = server
        .mock("GET", "/v8/finance/chart/AAPL")
        .match_query(Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let ticker = providers.ticker("AAPL").build().await.unwrap();
    for (interval, range) in [
        (Interval::OneMinute, TimeRange::OneMonth),
        (Interval::TwoMinutes, TimeRange::ThreeMonths),
        (Interval::FiveMinutes, TimeRange::OneYear),
        (Interval::NinetyMinutes, TimeRange::Max),
        (Interval::OneHour, TimeRange::FiveYears),
    ] {
        let err = ticker.chart(interval, range).await.unwrap_err();
        assert!(
            matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "range"),
            "{interval} {range}: {err}"
        );
    }
    chart.assert_async().await;
}

#[tokio::test]
async fn intraday_dates_older_than_yahoo_keeps_fail_before_the_request() {
    let mut server = Server::new_async().await;
    let chart = server
        .mock("GET", "/v8/finance/chart/AAPL")
        .match_query(Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let now = chrono::Utc::now().timestamp();
    let (start, end) = (now - 40 * 86_400, now - 39 * 86_400);

    let ticker = providers.ticker("AAPL").build().await.unwrap();
    let err = ticker
        .chart_range(Interval::OneMinute, start, end)
        .await
        .unwrap_err();
    assert!(
        matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "start"),
        "{err}"
    );

    let tickers = providers.tickers(["AAPL"]).build().await.unwrap();
    let response = tickers
        .charts_range(Interval::OneMinute, start, end)
        .await
        .unwrap();
    assert!(response.charts.is_empty());
    assert!(response.errors.contains_key("AAPL"));
    chart.assert_async().await;
}

#[tokio::test]
async fn a_start_on_the_lookback_boundary_day_fails_before_the_request() {
    let mut server = Server::new_async().await;
    let chart = server
        .mock("GET", "/v8/finance/chart/AAPL")
        .match_query(Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let boundary_midnight = (chrono::Utc::now().date_naive() - chrono::Days::new(30))
        .and_time(chrono::NaiveTime::MIN)
        .and_utc()
        .timestamp();

    let ticker = providers.ticker("AAPL").build().await.unwrap();
    let err = ticker
        .chart_range(
            Interval::OneMinute,
            boundary_midnight,
            boundary_midnight + 86_400,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "start"),
        "{err}"
    );
    chart.assert_async().await;
}

#[tokio::test]
async fn one_minute_spans_over_eight_days_fail_before_the_request() {
    let mut server = Server::new_async().await;
    let chart = server
        .mock("GET", "/v8/finance/chart/AAPL")
        .match_query(Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let now = chrono::Utc::now().timestamp();

    let ticker = providers.ticker("AAPL").build().await.unwrap();
    let err = ticker
        .chart_range(Interval::OneMinute, now - 10 * 86_400, now - 86_400)
        .await
        .unwrap_err();
    assert!(
        matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "range"),
        "{err}"
    );
    chart.assert_async().await;
}

#[tokio::test]
async fn ttm_without_trailing_or_quarterly_statements_keeps_quote_fields() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let _summary = server
        .mock("GET", "/v10/finance/quoteSummary/VOD.L")
        .match_query(Matcher::Any)
        .with_body(include_str!("../fixtures/yahoo/quote_summary_full.json"))
        .create_async()
        .await;
    let _timeseries = server
        .mock(
            "GET",
            "/ws/fundamentals-timeseries/v1/finance/timeseries/VOD.L",
        )
        .match_query(Matcher::Any)
        .with_body(json!({"timeseries": {"result": [], "error": null}}).to_string())
        .create_async()
        .await;
    let providers = providers(&server).await;
    let ticker = providers.ticker("VOD.L").build().await.unwrap();

    let metrics = ticker.key_metrics_ttm().await.unwrap();
    assert!(metrics.market_cap.is_some());
    assert_eq!(metrics.return_on_equity, None);
    let ratios = ticker.ratios_ttm().await.unwrap();
    assert!(ratios.dividend_yield.is_some());
    assert_eq!(ratios.net_profit_margin, None);
}

#[tokio::test]
async fn futures_quote_hits_the_mock() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let summary = server
        .mock("GET", "/v10/finance/quoteSummary/ES=F")
        .match_query(Matcher::Any)
        .with_body(SUMMARY)
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;
    providers.futures("ES=F").quote().await.unwrap();
    summary.assert_async().await;
}

#[tokio::test]
async fn a_rejected_crumb_refreshes_once() {
    let mut server = Server::new_async().await;
    let crumb = crumb(&mut server, 2).await;
    let rejected = server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_status(401)
        .expect(1)
        .create_async()
        .await;
    let accepted = server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_body(SUMMARY)
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let ticker = providers.ticker("AAPL").build().await.unwrap();
    ticker.quote::<Raw>().await.unwrap();
    crumb.assert_async().await;
    rejected.assert_async().await;
    accepted.assert_async().await;
}

#[tokio::test]
async fn a_redirect_to_another_host_errors_without_being_followed() {
    let mut other = Server::new_async().await;
    let elsewhere = other
        .mock("GET", Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_status(302)
        .with_header("location", &other.url())
        .create_async()
        .await;
    let providers = providers(&server).await;
    let ticker = providers.ticker("AAPL").build().await.unwrap();
    assert!(ticker.quote::<Raw>().await.is_err());
    elsewhere.assert_async().await;
}

#[tokio::test]
async fn the_builder_validates_a_yahoo_endpoint_without_a_key() {
    for endpoint in [
        "http://example.com",
        "http://127.0.0.1:9/path",
        "http://127.0.0.1:9/?q=1",
    ] {
        let result = Providers::builder()
            .endpoint(Provider::Yahoo, endpoint)
            .build()
            .await;
        assert!(
            matches!(result, Err(FinanceError::InvalidParameter { .. })),
            "{endpoint} should be rejected"
        );
    }
    Providers::builder()
        .endpoint(Provider::Yahoo, "http://127.0.0.1:9")
        .build()
        .await
        .unwrap();
}

#[tokio::test]
async fn scope_points_finance_functions_at_the_mock() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let trending = server
        .mock("GET", "/v1/finance/trending/US")
        .match_query(Matcher::Any)
        .with_body(json!({"finance": {"result": [{"quotes": [{"symbol": "NVDA"}]}]}}).to_string())
        .expect(1)
        .create_async()
        .await;
    let summary = server
        .mock("GET", "/v6/finance/quote/marketSummary")
        .match_query(Matcher::Any)
        .with_body(json!({"marketSummaryResponse": {"result": []}}).to_string())
        .expect(1)
        .create_async()
        .await;
    let screener = server
        .mock("GET", "/v1/finance/screener/predefined/saved")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("count".into(), "5".into()),
            Matcher::UrlEncoded("start".into(), "10".into()),
            Matcher::UrlEncoded("scrIds".into(), "day_gainers".into()),
        ]))
        .with_body(
            json!({"finance": {"result": [{"canonicalName": "DAY_GAINERS", "total": 3, "quotes": []}]}})
                .to_string(),
        )
        .expect(1)
        .create_async()
        .await;
    let sector = server
        .mock("GET", "/v1/finance/sectors/technology")
        .match_query(Matcher::Any)
        .with_body(json!({"data": {"name": "Technology", "key": "technology"}}).to_string())
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;

    let quotes = providers.scope(finance::trending(None)).await.unwrap();
    assert_eq!(quotes[0].symbol, "NVDA");
    providers
        .scope(finance::market_summary(None))
        .await
        .unwrap();
    let gainers = providers
        .scope(finance::screener(
            Screener::DayGainers,
            &ScreenerOptions::new().count(5).unwrap().offset(10),
        ))
        .await
        .unwrap();
    assert_eq!(gainers.screener, Screener::DayGainers);
    assert_eq!(gainers.total, Some(3));
    let data = providers
        .scope(finance::sector(Sector::Technology))
        .await
        .unwrap();
    assert_eq!(data.name, "Technology");
    trending.assert_async().await;
    summary.assert_async().await;
    screener.assert_async().await;
    sector.assert_async().await;
}

#[tokio::test]
async fn predefined_screener_rejects_a_count_above_the_maximum() {
    let result = ScreenerOptions::new().count(251);
    assert!(matches!(
        result,
        Err(FinanceError::InvalidParameter { ref param, .. }) if param == "count"
    ));
}

#[tokio::test]
async fn routed_screen_maps_country_to_the_region_condition() {
    let mut server = Server::new_async().await;
    let crumb = crumb(&mut server, 1).await;
    let screener = server
        .mock("POST", "/v1/finance/screener")
        .match_query(Matcher::Any)
        .match_body(Matcher::PartialJson(json!({
            "query": {"operator": "and", "operands": [{"operator": "eq", "operands": ["region", "gb"]}]}
        })))
        .with_body(CUSTOM_SCREENER)
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;

    let matches = providers
        .discovery()
        .screener(&ScreenCriteria::new().country("GB"))
        .await
        .unwrap();
    assert!(!matches.rows.is_empty());
    crumb.assert_async().await;
    screener.assert_async().await;
}

#[tokio::test]
async fn custom_screener_requests_carry_the_configured_region() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let screener = server
        .mock("POST", "/v1/finance/screener")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("lang".into(), "ja-JP".into()),
            Matcher::UrlEncoded("region".into(), "JP".into()),
        ]))
        .with_body(CUSTOM_SCREENER)
        .expect(1)
        .create_async()
        .await;
    let providers = Providers::builder()
        .endpoint(Provider::Yahoo, server.url())
        .region(Region::Japan)
        .build()
        .await
        .unwrap();

    providers
        .discovery()
        .screener(&ScreenCriteria::new().country("JP"))
        .await
        .unwrap();

    screener.assert_async().await;
}

#[tokio::test]
async fn routed_screen_declines_criteria_yahoo_cannot_filter() {
    let mut server = Server::new_async().await;
    let screener = server
        .mock("POST", "/v1/finance/screener")
        .match_query(Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let providers = providers(&server).await;

    for criteria in [
        ScreenCriteria::new().actively_trading(true),
        ScreenCriteria::new().is_etf(true),
        ScreenCriteria::new().is_fund(false),
        ScreenCriteria::new().country("Atlantis"),
    ] {
        let err = providers.discovery().screener(&criteria).await.unwrap_err();
        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err}");
    }
    screener.assert_async().await;
}

const CUSTOM_SCREENER: &str = include_str!("../fixtures/yahoo/custom_screener_equity.json");

#[tokio::test]
async fn custom_screener_returns_requested_columns_from_a_mock() {
    let mut server = Server::new_async().await;
    let crumb = crumb(&mut server, 1).await;
    let screener = server
        .mock("POST", "/v1/finance/screener")
        .match_query(Matcher::Any)
        .match_body(Matcher::PartialJson(json!({
            "quoteType": "EQUITY",
            "query": {"operator": "and", "operands": [{"operator": "eq", "operands": ["region", "us"]}]}
        })))
        .with_body(CUSTOM_SCREENER)
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;

    let query = EquityScreenerQuery::new()
        .filter(EquityRegion.is(Region::UnitedStates))
        .columns([EquityField::ReturnOnEquity]);
    let page = providers
        .scope(finance::custom_screener(&query))
        .await
        .unwrap();
    assert_eq!(page.rows[0].quote().symbol, "AAPL");
    assert_eq!(
        page.rows[0].get(EquityField::ReturnOnEquity),
        Some(142.2567)
    );
    assert!(page.has_more());
    crumb.assert_async().await;
    screener.assert_async().await;
}

async fn capture_screener(
    quote_type: &str,
    keys: Vec<&str>,
    condition: serde_json::Value,
) -> String {
    let client = finance_query_yahoo::adapters::yahoo::client::YahooClient::new(Default::default())
        .await
        .unwrap();
    let body = json!({
        "size": 5, "offset": 0, "sortType": "DESC", "sortField": keys[0],
        "includeFields": keys, "topOperator": "and",
        "query": {"operator": "and", "operands": [condition]}, "quoteType": quote_type
    });
    client.custom_screener_raw(&body).await.unwrap().to_string()
}

fn request_keys<F: finance_query_yahoo::adapters::yahoo::discovery::screeners::WireField>()
-> Vec<&'static str> {
    F::all()
        .iter()
        .filter_map(|f| f.keys())
        .map(|(request, _)| request)
        .collect()
}

#[tokio::test]
#[ignore = "requires network access"]
async fn capture_custom_screener_equity() {
    let mut keys = request_keys::<EquityField>();
    keys.extend([
        "ticker",
        "companyshortname",
        "region",
        "sector",
        "industry",
        "exchange",
        "peer_group",
    ]);
    let region = json!({"operator": "eq", "operands": ["region", "us"]});
    println!("{}", capture_screener("EQUITY", keys, region).await);
}

#[tokio::test]
#[ignore = "requires network access"]
async fn capture_custom_screener_fund() {
    let mut keys = request_keys::<FundField>();
    keys.extend(["ticker", "companyshortname", "exchange", "categoryname"]);
    let rated = json!({"operator": "gt", "operands": ["performanceratingoverall", 0]});
    println!("{}", capture_screener("MUTUALFUND", keys, rated).await);
}

#[tokio::test]
#[ignore = "requires network access"]
async fn probe_custom_screener_percent_filter_units() {
    for threshold in [3.0, 0.03] {
        let query = EquityScreenerQuery::new()
            .count(1)
            .unwrap()
            .filter(EquityRegion.is(Region::UnitedStates))
            .filter(EquityField::ForwardDividendYield.gt(threshold));
        let page = finance::custom_screener(&query).await.unwrap();
        println!(
            "forward dividend yield gt {threshold}: total {:?}",
            page.total
        );
    }
}

fn spark_body(symbols: &[String]) -> String {
    let result: Vec<_> = symbols
        .iter()
        .map(|symbol| {
            json!({"symbol": symbol, "response": [{
                "meta": {"symbol": symbol, "currency": "USD"},
                "timestamp": [1797541201],
                "indicators": {"quote": [{"close": [1.0]}]}
            }]})
        })
        .collect();
    json!({"spark": {"result": result, "error": null}}).to_string()
}

#[tokio::test]
async fn sparks_for_more_than_twenty_symbols_are_split_into_requests() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let symbols: Vec<String> = (0..21).map(|i| format!("S{i}")).collect();
    let mut mocks = Vec::new();
    for chunk in symbols.chunks(20) {
        mocks.push(
            server
                .mock("GET", "/v7/finance/spark")
                .match_query(Matcher::UrlEncoded("symbols".into(), chunk.join(",")))
                .with_body(spark_body(chunk))
                .expect(1)
                .create_async()
                .await,
        );
    }
    let providers = providers(&server).await;
    let tickers = providers.tickers(symbols.clone()).build().await.unwrap();

    let sparks = tickers
        .sparks(Interval::OneDay, TimeRange::FiveDays)
        .await
        .unwrap();

    assert_eq!(sparks.sparks.keys().cloned().collect::<Vec<_>>(), symbols);
    for mock in mocks {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn batch_quotes_are_keyed_by_the_requested_symbol_case() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let _quotes = server
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::Any)
        .with_body(BATCH)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let tickers = providers
        .tickers(["aapl", "Spy", "7203.t"])
        .build()
        .await
        .unwrap();

    let response = tickers.quotes().await.unwrap();

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        response.quotes.keys().cloned().collect::<Vec<_>>(),
        ["aapl", "Spy", "7203.t"]
    );
    assert_eq!(response.quotes["aapl"].symbol, "AAPL");
    assert_eq!(tickers.quote::<Raw>("aapl").await.unwrap().symbol, "AAPL");
}

#[tokio::test]
async fn sector_performance_history_fails_when_a_sector_chart_fails() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let _charts = server
        .mock("GET", Matcher::Regex("^/v8/finance/chart/".into()))
        .match_query(Matcher::Any)
        .with_status(500)
        .create_async()
        .await;
    let providers = providers(&server).await;

    let result = providers.market().sector_performance_history(5).await;

    assert!(result.is_err(), "{result:?}");
}

#[tokio::test]
async fn sector_performance_history_rejects_a_zero_limit() {
    let server = Server::new_async().await;
    let providers = providers(&server).await;

    let err = providers
        .market()
        .sector_performance_history(0)
        .await
        .unwrap_err();

    assert!(
        matches!(err, FinanceError::InvalidParameter { .. }),
        "{err}"
    );
}

#[tokio::test]
async fn a_rate_limited_batch_quote_does_not_fan_out_per_symbol() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let batch = server
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::Any)
        .with_status(429)
        .expect(1)
        .create_async()
        .await;
    let per_symbol = server
        .mock("GET", Matcher::Regex("^/v10/finance/quoteSummary/".into()))
        .match_query(Matcher::Any)
        .with_body(SUMMARY)
        .expect(0)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let tickers = providers.tickers(["AAPL", "MSFT"]).build().await.unwrap();

    let err = tickers.quotes().await.unwrap_err();

    assert!(matches!(err, FinanceError::RateLimited { .. }), "{err}");
    batch.assert_async().await;
    per_symbol.assert_async().await;
}

#[tokio::test]
async fn sector_requests_carry_the_configured_region() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let sectors = server
        .mock("GET", Matcher::Regex("^/v1/finance/sectors/".into()))
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("lang".into(), "ja-JP".into()),
            Matcher::UrlEncoded("region".into(), "JP".into()),
        ]))
        .with_body(json!({"data": {"name": "Technology", "key": "technology"}}).to_string())
        .expect(11)
        .create_async()
        .await;
    let providers = Providers::builder()
        .endpoint(Provider::Yahoo, server.url())
        .region(Region::Japan)
        .build()
        .await
        .unwrap();

    providers.market().sector_performance().await.unwrap();

    sectors.assert_async().await;
}

#[tokio::test]
async fn sector_performance_fails_when_every_sector_fails() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let _sectors = server
        .mock("GET", Matcher::Regex("^/v1/finance/sectors/".into()))
        .match_query(Matcher::Any)
        .with_status(500)
        .create_async()
        .await;
    let providers = providers(&server).await;

    let result = providers.market().sector_performance().await;

    assert!(result.is_err(), "{result:?}");
}

#[tokio::test]
async fn sector_performance_omits_a_sector_that_is_not_found() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let _energy = server
        .mock("GET", "/v1/finance/sectors/energy")
        .match_query(Matcher::Any)
        .with_status(404)
        .create_async()
        .await;
    let _sectors = server
        .mock("GET", Matcher::Regex("^/v1/finance/sectors/".into()))
        .match_query(Matcher::Any)
        .with_body(json!({"data": {"name": "Technology", "key": "technology"}}).to_string())
        .create_async()
        .await;
    let providers = providers(&server).await;

    let sectors = providers.market().sector_performance().await.unwrap();

    assert_eq!(sectors.len(), 10);
}

#[tokio::test]
async fn sector_performance_fails_when_a_sector_fails_transiently() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let _energy = server
        .mock("GET", "/v1/finance/sectors/energy")
        .match_query(Matcher::Any)
        .with_status(500)
        .create_async()
        .await;
    let _sectors = server
        .mock("GET", Matcher::Regex("^/v1/finance/sectors/".into()))
        .match_query(Matcher::Any)
        .with_body(json!({"data": {"name": "Technology", "key": "technology"}}).to_string())
        .create_async()
        .await;
    let providers = providers(&server).await;

    let err = providers.market().sector_performance().await.unwrap_err();

    assert!(err.is_retriable(), "{err:?}");
}

#[tokio::test]
async fn a_failed_spark_chunk_keeps_the_other_chunks() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let symbols: Vec<String> = (0..41).map(|i| format!("S{i}")).collect();
    for (index, chunk) in symbols.chunks(20).enumerate() {
        let mock = server
            .mock("GET", "/v7/finance/spark")
            .match_query(Matcher::UrlEncoded("symbols".into(), chunk.join(",")));
        let mock = if index == 1 {
            mock.with_status(500)
        } else {
            mock.with_body(spark_body(chunk))
        };
        mock.create_async().await;
    }
    let providers = providers(&server).await;
    let tickers = providers.tickers(symbols.clone()).build().await.unwrap();

    let sparks = tickers
        .sparks(Interval::OneDay, TimeRange::FiveDays)
        .await
        .unwrap();

    let failed: Vec<String> = symbols[20..40].to_vec();
    assert_eq!(sparks.errors.keys().cloned().collect::<Vec<_>>(), failed);
    assert!(
        sparks.errors["S20"].message.contains("500"),
        "{}",
        sparks.errors["S20"]
    );
    assert_eq!(sparks.success_count(), 21);
    assert!(sparks.sparks.contains_key("S0") && sparks.sparks.contains_key("S40"));
}

#[tokio::test]
async fn a_rate_limited_first_spark_chunk_stops_the_rest() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let symbols: Vec<String> = (0..41).map(|i| format!("S{i}")).collect();
    let first = server
        .mock("GET", "/v7/finance/spark")
        .match_query(Matcher::UrlEncoded(
            "symbols".into(),
            symbols[..20].join(","),
        ))
        .with_status(429)
        .expect(1)
        .create_async()
        .await;
    let rest = server
        .mock("GET", "/v7/finance/spark")
        .match_query(Matcher::Any)
        .with_body(spark_body(&symbols))
        .expect(0)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let tickers = providers.tickers(symbols.clone()).build().await.unwrap();

    let sparks = tickers
        .sparks(Interval::OneDay, TimeRange::FiveDays)
        .await
        .unwrap();

    assert_eq!(sparks.error_count(), 41);
    assert_eq!(
        sparks.errors["S40"].category,
        finance_query::ErrorCategory::RateLimit
    );
    first.assert_async().await;
    rest.assert_async().await;
}

#[tokio::test]
async fn a_later_rate_limited_spark_chunk_does_not_relabel_missing_symbols() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let symbols: Vec<String> = (0..41).map(|i| format!("S{i}")).collect();
    for (index, chunk) in symbols.chunks(20).enumerate() {
        let mock = server
            .mock("GET", "/v7/finance/spark")
            .match_query(Matcher::UrlEncoded("symbols".into(), chunk.join(",")));
        let mock = match index {
            0 => mock.with_body(spark_body(&chunk[1..])),
            1 => mock.with_body(spark_body(chunk)),
            _ => mock.with_status(429),
        };
        mock.create_async().await;
    }
    let providers = providers(&server).await;
    let tickers = providers.tickers(symbols.clone()).build().await.unwrap();

    let sparks = tickers
        .sparks(Interval::OneDay, TimeRange::FiveDays)
        .await
        .unwrap();

    assert_eq!(sparks.success_count(), 39);
    assert_eq!(
        sparks.errors["S0"].category,
        finance_query::ErrorCategory::NotFound
    );
    assert_eq!(
        sparks.errors["S40"].category,
        finance_query::ErrorCategory::RateLimit
    );
}

#[tokio::test]
async fn an_invalid_symbol_does_not_fail_its_spark_chunk() {
    let mut server = Server::new_async().await;
    let _crumb = crumb(&mut server, 1).await;
    let spark = server
        .mock("GET", "/v7/finance/spark")
        .match_query(Matcher::UrlEncoded("symbols".into(), "AAPL".into()))
        .with_body(spark_body(&["AAPL".to_string()]))
        .expect(1)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let tickers = providers.tickers(["AAPL", "."]).build().await.unwrap();

    let sparks = tickers
        .sparks(Interval::OneDay, TimeRange::FiveDays)
        .await
        .unwrap();

    assert!(sparks.sparks.contains_key("AAPL"), "{:?}", sparks.errors);
    assert_eq!(sparks.errors.keys().cloned().collect::<Vec<_>>(), ["."]);
    spark.assert_async().await;
}
