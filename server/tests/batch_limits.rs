use std::sync::Arc;

use finance_query::Providers;
use finance_query_server::{
    AppState, FeedHub, StreamHub, cache::Cache, graphql, limits::MAX_BATCH,
};
use futures_util::StreamExt;

async fn schema() -> graphql::FinanceSchema {
    graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    })
}

fn symbols(n: usize) -> String {
    vec!["\"A\""; n].join(",")
}

fn assert_names_the_limit(errors: &[async_graphql::ServerError]) {
    let message = &errors.first().expect("the request is rejected").message;
    assert!(message.contains(&MAX_BATCH.to_string()), "{message}");
}

#[tokio::test]
async fn a_batch_query_over_the_limit_is_rejected() {
    let query = format!(
        "{{ quotes(symbols: [{}]) {{ errors {{ symbol }} }} }}",
        symbols(MAX_BATCH + 1)
    );
    let response = schema().await.execute(query).await;
    assert_names_the_limit(&response.errors);
}

#[tokio::test]
async fn feeds_over_the_limit_are_rejected() {
    let query = format!(
        "{{ feeds(sources: [{}]) {{ edges {{ cursor }} }} }}",
        symbols(MAX_BATCH + 1)
    );
    let response = schema().await.execute(query).await;
    assert_names_the_limit(&response.errors);
}

#[tokio::test]
async fn a_price_stream_over_the_limit_is_rejected() {
    let query = format!(
        "subscription {{ priceStream(symbols: [{}]) {{ symbol }} }}",
        symbols(MAX_BATCH + 1)
    );
    let response = schema().await.execute_stream(query).next().await.unwrap();
    assert_names_the_limit(&response.errors);
}

#[tokio::test]
async fn price_alerts_over_the_limit_are_rejected() {
    let rule = r#"{symbol: "A", condition: PRICE_ABOVE, value: 1}"#;
    let query = format!(
        "subscription {{ priceAlerts(rules: [{}]) {{ threshold }} }}",
        vec![rule; MAX_BATCH + 1].join(",")
    );
    let response = schema().await.execute_stream(query).next().await.unwrap();
    assert_names_the_limit(&response.errors);
}

#[tokio::test]
async fn one_full_batch_fits_the_complexity_limit_but_aliased_batches_do_not() {
    let batch = |alias: &str| {
        format!(
            "{alias}: quotes(symbols: [{}]) {{ errors {{ symbol message }} }}",
            symbols(MAX_BATCH)
        )
    };
    let once = schema()
        .await
        .execute(format!("{{ {} }}", batch("a")))
        .await;
    assert!(
        once.errors
            .iter()
            .all(|e| e.message != "Query is too complex."),
        "{:?}",
        once.errors
    );

    let aliased = format!("{{ {} {} }}", batch("a"), batch("b"));
    let response = schema().await.execute(aliased).await;
    assert_eq!(response.errors[0].message, "Query is too complex.");
}

#[tokio::test]
async fn aliasing_a_single_fetch_root_field_hits_the_same_limit_as_aliased_batches() {
    let aliased = |n: usize| {
        let fields: Vec<String> = (0..n)
            .map(|i| format!("c{i}: commodity(symbol: \"GC=F\") {{ symbol }}"))
            .collect();
        format!("{{ {} }}", fields.join(" "))
    };
    let response = schema().await.execute(aliased(2 * MAX_BATCH)).await;
    assert_eq!(response.errors[0].message, "Query is too complex.");
}

#[tokio::test]
async fn aliasing_a_ticker_field_hits_the_same_limit_as_aliased_batches() {
    let fields: Vec<String> = (0..2 * MAX_BATCH)
        .map(|i| format!("c{i}: chart(start: {}) {{ symbol }}", 1_600_000_000 + i))
        .collect();
    let query = format!("{{ ticker(symbol: \"AAPL\") {{ {} }} }}", fields.join(" "));
    let response = schema().await.execute(query).await;
    assert_eq!(response.errors[0].message, "Query is too complex.");
}

#[tokio::test]
async fn feeds_is_charged_per_source() {
    let sources = |n: usize| {
        let slugs: Vec<String> = ["bloomberg", "marketwatch", "cnbc"]
            .iter()
            .cycle()
            .take(n)
            .map(|s| format!("\"{s}\""))
            .collect();
        slugs.join(", ")
    };
    // 70 requests of 3 sources each read 210 feeds; one source each would
    // fit.
    let aliased: Vec<String> = (0..70)
        .map(|i| {
            format!(
                "f{i}: feeds(sources: [{}]) {{ pageInfo {{ hasNextPage }} }}",
                sources(3)
            )
        })
        .collect();
    let response = schema()
        .await
        .execute(format!("{{ {} }}", aliased.join(" ")))
        .await;
    assert_eq!(response.errors[0].message, "Query is too complex.");
}

#[tokio::test]
async fn each_coin_tvl_field_is_charged_as_a_fetch() {
    // Uncharged, either selection is under 600 and passes.
    for (field, n) in [("tvl { slug }", 181), ("tvlHistory { nodes { tvl } }", 167)] {
        let fields: Vec<String> = (0..n).map(|i| format!("t{i}: {field}")).collect();
        let query = format!("{{ cryptoCoin(id: \"aave\") {{ {} }} }}", fields.join(" "));
        let response = schema().await.execute(query).await;
        assert_eq!(
            response.errors[0].message, "Query is too complex.",
            "{field}"
        );
    }
}
