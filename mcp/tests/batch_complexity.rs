use std::sync::Arc;

use finance_query::{Provider, Providers, StatementType};
use finance_query_mcp::tools::{calendar, chart, dividends, financials, indicators, quotes};
use finance_query_server::{
    AppState, FeedHub, StreamHub, cache::Cache, graphql, limits::MAX_BATCH,
};
use rmcp::{ErrorData as McpError, model::CallToolResult};

/// Fails on a complexity or depth rejection, and on a query that doesn't
/// match the schema. Errors from resolvers are expected: no provider answers.
fn assert_within_limits(tool: &str, result: Result<CallToolResult, McpError>) {
    if let Err(err) = result {
        for invalid in ["Unknown field", "Unknown argument", "must have a selection"] {
            assert!(!err.message.contains(invalid), "{tool}: {}", err.message);
        }
        assert!(
            !err.message.contains("too complex"),
            "{tool}: {}",
            err.message
        );
        assert!(
            !err.message.contains("nested too deep"),
            "{tool}: {}",
            err.message
        );
    }
}

#[tokio::test]
async fn every_batch_tool_fits_the_complexity_limit_at_the_batch_cap() {
    // Unrouted capabilities fall back to Yahoo, so it points at a port nothing
    // listens on, and the calls run inside this set's scope.
    let providers = Arc::new(
        Providers::builder()
            .providers([Provider::Yahoo])
            .endpoint(Provider::Yahoo, "http://127.0.0.1:9")
            .build()
            .await
            .unwrap(),
    );
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: providers.clone(),
    });
    providers
        .scope(async {
            let symbols: Vec<String> = (0..MAX_BATCH).map(|i| format!("S{i}")).collect();
            let symbols = symbols.join(",");
            let s = || symbols.clone();

            assert_within_limits(
                "get_quote",
                quotes::get_quote(&schema, s(), None, None, None, None).await,
            );
            assert_within_limits(
                "get_chart",
                chart::get_chart(&schema, s(), None, None, None, None, None, None, None).await,
            );
            assert_within_limits(
                "get_spark",
                chart::get_spark(&schema, s(), None, None, None).await,
            );
            assert_within_limits(
                "get_indicators",
                indicators::get_indicators(&schema, s(), None, None, None, None, None).await,
            );
            assert_within_limits(
                "get_dividends",
                dividends::get_dividends(&schema, s(), None, None, None, None).await,
            );
            assert_within_limits(
                "get_financials",
                financials::get_financials(&schema, s(), StatementType::Income, None, None, None)
                    .await,
            );
            assert_within_limits(
                "get_calendar",
                calendar::get_calendar(&schema, s(), None, None).await,
            );
        })
        .await;
}
