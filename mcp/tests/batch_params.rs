use std::sync::Arc;

use finance_query::{Provider, Providers};
use finance_query_mcp::tools::{chart, dividends};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use rmcp::model::ErrorCode;

#[tokio::test]
async fn batch_charts_reject_start_and_end() {
    // Nothing listens on the discard port, so an accepted call stays offline.
    let providers = Providers::builder()
        .providers([Provider::Yahoo])
        .endpoint(Provider::Yahoo, "http://127.0.0.1:9")
        .build()
        .await
        .unwrap();
    let providers = Arc::new(providers);
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: providers.clone(),
    });

    for (start, end) in [(Some(100), None), (None, Some(200))] {
        let symbols = "AAPL,MSFT".to_string();
        let result = providers
            .scope(chart::get_chart(
                &schema, symbols, None, None, start, end, None, None, None,
            ))
            .await;
        let err = result.expect_err("batch chart accepted a date range");
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS, "{}", err.message);
    }
}

#[tokio::test]
async fn batch_dividends_reject_a_zero_limit() {
    // Nothing listens on the discard port, so an accepted call stays offline.
    let providers = Providers::builder()
        .providers([Provider::Yahoo])
        .endpoint(Provider::Yahoo, "http://127.0.0.1:9")
        .build()
        .await
        .unwrap();
    let providers = Arc::new(providers);
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: providers.clone(),
    });

    let symbols = "AAPL,KO".to_string();
    let result = providers
        .scope(dividends::get_dividends(
            &schema,
            symbols,
            None,
            None,
            Some(0),
            None,
        ))
        .await;
    let err = result.expect_err("batch dividends accepted a zero limit");
    assert_eq!(err.code, ErrorCode::INVALID_PARAMS, "{}", err.message);
}

#[tokio::test]
async fn a_blank_symbol_is_invalid_params() {
    use finance_query_mcp::tools::{commodity_futures, discovery_extra};

    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    });
    let blank = || " ".to_string();
    let results = [
        commodity_futures::get_commodity(&schema, blank(), None).await,
        commodity_futures::get_futures(&schema, blank(), None).await,
        commodity_futures::get_index_constituents(&schema, blank(), None).await,
        discovery_extra::get_symbol_details(&schema, blank(), None).await,
    ];
    for result in results {
        let err = result.expect_err("a blank symbol was accepted");
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS, "{}", err.message);
    }
}
