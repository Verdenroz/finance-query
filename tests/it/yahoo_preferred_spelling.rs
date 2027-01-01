use finance_query::{
    Frequency, Interval, Provider, Providers, StatementType, TimeRange, format::Raw,
};
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::json;

async fn yahoo(server: &mut ServerGuard) -> Providers {
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    Providers::builder()
        .endpoint(Provider::Yahoo, server.url())
        .build()
        .await
        .unwrap()
}

fn summary(symbol: &str, price: f64) -> String {
    json!({"quoteSummary": {"result": [{"price": {
        "symbol": symbol,
        "regularMarketPrice": {"raw": price, "fmt": price.to_string()}
    }}], "error": null}})
    .to_string()
}

async fn batch(server: &mut ServerGuard, symbols: &str, rows: serde_json::Value) -> Mock {
    server
        .mock("GET", "/v7/finance/quote")
        .match_query(Matcher::UrlEncoded("symbols".into(), symbols.into()))
        .with_body(json!({"quoteResponse": {"result": rows, "error": null}}).to_string())
        .expect(1)
        .create_async()
        .await
}

fn spark(symbol: &str, close: f64) -> serde_json::Value {
    json!({"symbol": symbol, "response": [{
        "meta": {"symbol": symbol},
        "timestamp": [1705276800],
        "indicators": {"quote": [{"close": [close]}]}
    }]})
}

#[tokio::test]
async fn a_preferred_share_quote_asks_yahoo_for_its_dash_p_spelling() {
    let mut server = Server::new_async().await;
    let preferred = server
        .mock("GET", "/v10/finance/quoteSummary/T-PC")
        .match_query(Matcher::Any)
        .with_body(summary("T-PC", 15.29))
        .expect(1)
        .create_async()
        .await;
    server
        .mock("GET", "/v10/finance/quoteSummary/TPC")
        .match_query(Matcher::Any)
        .with_body(summary("TPC", 104.51))
        .create_async()
        .await;
    let providers = yahoo(&mut server).await;

    let quote = providers
        .ticker("TpC")
        .build()
        .await
        .unwrap()
        .quote::<Raw>()
        .await
        .unwrap();

    assert_eq!(quote.symbol, "TpC");
    assert_eq!(quote.regular_market_price, Some(15.29));
    preferred.assert_async().await;
}

#[tokio::test]
async fn batch_quotes_answer_a_preferred_share_and_its_common_apart() {
    let mut server = Server::new_async().await;
    let providers = yahoo(&mut server).await;
    let quotes = batch(
        &mut server,
        "T-PC,TPC",
        json!([
            {"symbol": "T-PC", "regularMarketPrice": 15.29},
            {"symbol": "TPC", "regularMarketPrice": 104.51}
        ]),
    )
    .await;

    let response = providers
        .tickers(["TpC", "TPC"])
        .build()
        .await
        .unwrap()
        .quotes()
        .await
        .unwrap();

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(response.quotes.keys().collect::<Vec<_>>(), ["TpC", "TPC"]);
    assert_eq!(response.quotes["TpC"].symbol, "TpC");
    assert_eq!(
        response.quotes["TpC"]
            .regular_market_price
            .as_ref()
            .and_then(|p| p.raw),
        Some(15.29)
    );
    assert_eq!(
        response.quotes["TPC"]
            .regular_market_price
            .as_ref()
            .and_then(|p| p.raw),
        Some(104.51)
    );
    quotes.assert_async().await;
}

#[tokio::test]
async fn batch_sparks_answer_a_preferred_share_and_its_common_apart() {
    let mut server = Server::new_async().await;
    let providers = yahoo(&mut server).await;
    let sparks = server
        .mock("GET", "/v7/finance/spark")
        .match_query(Matcher::UrlEncoded("symbols".into(), "T-PC,TPC".into()))
        .with_body(
            json!({"spark": {"result": [spark("T-PC", 15.29), spark("TPC", 104.51)], "error": null}})
                .to_string(),
        )
        .expect(1)
        .create_async()
        .await;

    let response = providers
        .tickers(["TpC", "TPC"])
        .build()
        .await
        .unwrap()
        .sparks(Interval::OneDay, TimeRange::FiveDays)
        .await
        .unwrap();

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(response.sparks["TpC"].symbol, "TpC");
    assert_eq!(response.sparks["TpC"].closes, [15.29]);
    assert_eq!(response.sparks["TPC"].closes, [104.51]);
    sparks.assert_async().await;
}

#[tokio::test]
async fn a_preferred_shaped_symbol_yahoo_lacks_is_not_found() {
    let mut server = Server::new_async().await;
    let providers = yahoo(&mut server).await;
    batch(
        &mut server,
        "AApL",
        json!([{"symbol": "AAPL", "regularMarketPrice": 356.27}]),
    )
    .await;
    let preferred = batch(&mut server, "AA-PL", json!([])).await;

    let response = providers
        .tickers(["AApL"])
        .build()
        .await
        .unwrap()
        .quotes()
        .await
        .unwrap();

    assert!(
        response.quotes.is_empty(),
        "{:?}",
        response.quotes.keys().collect::<Vec<_>>()
    );
    assert_eq!(response.errors.keys().collect::<Vec<_>>(), ["AApL"]);
    preferred.assert_async().await;
}

async fn preferred_only(server: &mut ServerGuard, path: &str, body: serde_json::Value) -> Mock {
    server
        .mock("GET", path)
        .match_query(Matcher::Any)
        .with_body(body.to_string())
        .expect(1)
        .create_async()
        .await
}

#[tokio::test]
async fn a_preferred_share_chart_keeps_the_callers_label() {
    let mut server = Server::new_async().await;
    let providers = yahoo(&mut server).await;
    let chart = preferred_only(
        &mut server,
        "/v8/finance/chart/T-PC",
        json!({"chart": {"result": [{
            "meta": {"symbol": "T-PC", "currency": "USD"},
            "timestamp": [1705276800],
            "indicators": {"quote": [{
                "open": [15.2], "high": [15.3], "low": [15.1], "close": [15.29], "volume": [10]
            }]}
        }], "error": null}}),
    )
    .await;

    let response = providers
        .ticker("TpC")
        .build()
        .await
        .unwrap()
        .chart(Interval::OneDay, TimeRange::OneMonth)
        .await
        .unwrap();

    assert_eq!(response.symbol, "TpC");
    assert_eq!(response.meta.symbol, "TpC");
    chart.assert_async().await;
}

#[tokio::test]
async fn a_preferred_share_options_chain_keeps_the_callers_label() {
    let mut server = Server::new_async().await;
    let providers = yahoo(&mut server).await;
    let options = preferred_only(
        &mut server,
        "/v7/finance/options/T-PC",
        json!({"optionChain": {"result": [{
            "underlyingSymbol": "T-PC",
            "expirationDates": [],
            "options": []
        }], "error": null}}),
    )
    .await;

    let response = providers
        .ticker("TpC")
        .build()
        .await
        .unwrap()
        .options(None)
        .await
        .unwrap();

    assert_eq!(response.underlying_symbol.as_deref(), Some("TpC"));
    options.assert_async().await;
}

#[tokio::test]
async fn a_preferred_share_statement_keeps_the_callers_label() {
    let mut server = Server::new_async().await;
    let providers = yahoo(&mut server).await;
    let timeseries = preferred_only(
        &mut server,
        "/ws/fundamentals-timeseries/v1/finance/timeseries/T-PC",
        json!({"timeseries": {"result": [{
            "meta": {"symbol": ["T-PC"], "type": ["annualTotalRevenue"]},
            "timestamp": [1751241600],
            "annualTotalRevenue": [{
                "asOfDate": "2025-06-30",
                "periodType": "12M",
                "currencyCode": "USD",
                "reportedValue": {"raw": 1.0, "fmt": "1"}
            }]
        }], "error": null}}),
    )
    .await;

    let response = providers
        .ticker("TpC")
        .build()
        .await
        .unwrap()
        .financials(StatementType::Income, Frequency::Annual)
        .await
        .unwrap();

    assert_eq!(response.symbol, "TpC");
    timeseries.assert_async().await;
}
