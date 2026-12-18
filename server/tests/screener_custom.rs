use finance_query::{EquityField, EquityScreenerQuery, FundField, FundScreenerQuery, Providers};
use finance_query_server::services::screener::{cache_key, screener_fields};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use serde_json::{Value, json};
use std::sync::Arc;

async fn execute(query: &str) -> async_graphql::Response {
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    });
    schema.execute(query).await
}

fn names(listing: &Value) -> Vec<&str> {
    listing["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect()
}

#[test]
fn the_field_listing_covers_every_equity_and_fund_field() {
    let equity = screener_fields(Some("equity")).unwrap();
    let listed = names(&equity);
    for field in EquityField::all() {
        assert!(listed.contains(&field.name()), "{}", field.name());
    }
    for category in ["region", "sector", "industry", "exchange", "peerGroup"] {
        assert!(listed.contains(&category), "{category}");
    }
    let fund = screener_fields(Some("mutualfund")).unwrap();
    let listed = names(&fund);
    for field in FundField::all() {
        assert!(listed.contains(&field.name()), "{}", field.name());
    }
    for category in ["category", "exchange"] {
        assert!(listed.contains(&category), "{category}");
    }
    assert_eq!(equity["maxSize"], 250);
}

#[test]
fn the_field_listing_rejects_an_unknown_quote_type() {
    assert!(screener_fields(Some("etf")).is_err());
}

#[test]
fn equal_queries_share_a_cache_key_and_different_filters_do_not() {
    let parse = |body: Value| -> EquityScreenerQuery { serde_json::from_value(body).unwrap() };
    let a = parse(json!({
        "quoteType": "EQUITY", "size": 10,
        "filter": {"field": "peRatio", "op": "gt", "value": 5}
    }));
    let b = parse(json!({
        "filter": {"value": 5, "op": "gt", "field": "peRatio"},
        "size": 10, "quoteType": "equity"
    }));
    let c = parse(json!({
        "size": 10,
        "filter": {"field": "peRatio", "op": "gt", "value": 6}
    }));
    assert_eq!(cache_key(&a), cache_key(&b));
    assert_ne!(cache_key(&a), cache_key(&c));
    assert_ne!(
        cache_key(&EquityScreenerQuery::new()),
        cache_key(&FundScreenerQuery::new())
    );
}

#[tokio::test]
async fn a_yahoo_key_string_is_a_400_naming_the_field_and_the_discovery_endpoint() {
    let response = execute(
        r#"{ customScreener(input: { filter: {field: "intradaymarketcap", op: "gt", value: 1} }) { total } }"#,
    )
    .await;
    let error = &response.errors[0];
    assert!(
        error.message.contains("intradaymarketcap"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("/v2/screeners/fields"),
        "{}",
        error.message
    );
    let status = serde_json::to_value(error.extensions.as_ref().unwrap().get("status")).unwrap();
    assert_eq!(status, 400);
}

#[tokio::test]
async fn an_operator_the_field_does_not_take_is_a_400() {
    let response = execute(
        r#"{ customScreener(input: { filter: {field: "region", op: "gt", value: 1} }) { total } }"#,
    )
    .await;
    assert!(response.errors[0].message.contains("/v2/screeners/fields"));
}

#[test]
fn rest_spellings_map_to_the_graphql_enums() {
    use finance_query_server::services::screener::{gql_quote_type, gql_sort};
    assert_eq!(
        gql_quote_type(Some("MutualFund".into())).as_deref(),
        Some("mutualfund")
    );
    assert_eq!(
        gql_quote_type(Some("bonds".into())).as_deref(),
        Some("bonds")
    );
    assert_eq!(
        gql_sort(Some(
            serde_json::json!({"field": "peRatio", "order": "ASC"})
        )),
        Some(serde_json::json!({"field": "peRatio", "order": "asc"}))
    );
}

#[tokio::test]
async fn the_screener_fields_query_lists_fields() {
    let response = execute(
        r#"{ screenerFields(quoteType: mutualfund) { quoteType maxSize fields { name kind } } }"#,
    )
    .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["screenerFields"]["quoteType"], "mutualfund");
}

#[tokio::test]
async fn the_sdl_pins_the_custom_screener_input() {
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    });
    let sdl = schema.sdl();
    let input = sdl
        .split("input GqlCustomScreenerInput {")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next())
        .unwrap();
    for line in [
        "quoteType: GqlScreenerQuoteType",
        "sort: GqlScreenerSort",
        "columns: [String!]",
        "filter: JSON",
    ] {
        assert!(input.contains(line), "{line} in {input}");
    }
}

#[tokio::test]
async fn the_rows_quote_selection_names_real_quote_fields() {
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    });
    let sdl = schema.sdl();
    let quote_type = sdl
        .split("type GqlScreenerQuote {")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next())
        .unwrap();
    let (_, rows) = graphql::fields::CUSTOM_SCREENER_COMPOSITE_FIELDS
        .iter()
        .find(|(name, _)| *name == "rows")
        .unwrap();
    let selection = rows
        .split("quote {")
        .nth(1)
        .and_then(|s| s.split('}').next())
        .unwrap();
    for name in selection.split_whitespace() {
        assert!(quote_type.contains(&format!("\n\t{name}:")), "{name}");
    }
    for name in [
        "regularMarketVolume",
        "averageDailyVolume3m",
        "trailingPE",
        "fiftyTwoWeekChangePercent",
    ] {
        assert!(selection.split_whitespace().any(|n| n == name), "{name}");
    }
}

#[tokio::test]
async fn a_malformed_sort_is_rejected_not_ignored() {
    for sort in [
        r#"{field: "intradaymarketcap"}"#,
        r#"{field: "peRatio", order: "sideways"}"#,
        r#"{field: "peRatio", direction: "asc"}"#,
        r#""peRatio""#,
    ] {
        let response = execute(&format!(
            "{{ customScreener(input: {{ sort: {sort} }}) {{ total }} }}"
        ))
        .await;
        assert!(!response.errors.is_empty(), "{sort}");
    }
}

#[tokio::test]
async fn a_predefined_screener_count_above_the_maximum_is_a_bad_request() {
    let response = execute("{ screener(screener: DAY_GAINERS, count: 251) { total } }").await;
    let extensions = response.errors[0].extensions.as_ref().unwrap();
    assert_eq!(extensions.get("code"), Some(&"BAD_REQUEST".into()));
    assert_eq!(extensions.get("status"), Some(&400.into()));
}
