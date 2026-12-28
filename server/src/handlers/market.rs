use async_graphql::Variables;
use axum::{
    extract::{Extension, Query},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Json},
};
use finance_query_server::graphql::{
    self,
    fields::{
        GQL_FEAR_AND_GREED_VALID_FIELDS, GQL_MARKET_CALENDAR_VALID_FIELDS,
        GQL_MARKET_SECTOR_PE_VALID_FIELDS, GQL_MARKET_SECTOR_PERFORMANCE_VALID_FIELDS,
        GQL_MARKET_SUMMARY_VALID_FIELDS, GQL_QUOTE_VALID_FIELDS, GQL_TRENDING_VALID_FIELDS,
        MARKET_CALENDAR_DETAIL_UNION_SELECTION, escape_gql_string, unwrap_field,
    },
};
use finance_query_server::lang;
use finance_query_server::params::{
    FearAndGreedQuery, IndicesQuery, MarketCalendarQuery, MarketSummaryQuery, SectorPeQuery,
    SectorPerformanceQuery, TrendingQuery,
};
use tracing::info;

use super::gql_bridge::{
    build_rest_selection, build_rest_union_selection, execute_gql_rest, gql_literal,
};
use super::support::parse_format;

/// GET /v2/indices
///
/// Returns quotes for world market indices, optionally filtered by region.
pub(crate) async fn get_indices(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<IndicesQuery>,
) -> impl IntoResponse {
    let format = parse_format(params.format);
    let selection = build_rest_selection(params.fields.as_deref(), GQL_QUOTE_VALID_FIELDS);
    let args = match params.region {
        Some(r) => format!("region: {}, ", gql_literal!(indices_region, r)),
        None => String::new(),
    };
    let query = format!(
        "query {{ indices({}format: {}) {{ quotes {} errors {{ symbol message }} }} }}",
        args,
        gql_literal!(value_format, format),
        selection
    );

    info!(
        "Fetching indices (region={:?}, format={}, fields={:?})",
        params.region,
        format.as_str(),
        params.fields
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "indices"))).into_response()
}

/// GET /v2/market-summary
///
/// Returns market summary with major indices, currencies, and commodities.
pub(crate) async fn get_market_summary(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<MarketSummaryQuery>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let format = parse_format(params.format);
    let lang = lang::resolve_lang(params.lang.as_deref(), &headers);
    let selection = build_rest_selection(params.fields.as_deref(), GQL_MARKET_SUMMARY_VALID_FIELDS);
    let region_arg = params
        .region
        .map(|r| format!("region: \"{}\", ", escape_gql_string(r.region())));
    let lang_arg = match &lang {
        Some(l) => format!("lang: \"{}\", ", escape_gql_string(l)),
        None => String::new(),
    };
    let query = format!(
        "query {{ marketSummary({}{}format: {}) {} }}",
        region_arg.unwrap_or_default(),
        lang_arg,
        gql_literal!(value_format, format),
        selection
    );

    info!(
        "Fetching market summary (region={:?}, format={}, fields={:?})",
        params.region,
        format.as_str(),
        params.fields
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "marketSummary"))).into_response()
}

/// GET /v2/trending
///
/// Returns trending tickers for a region.
pub(crate) async fn get_trending(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<TrendingQuery>,
) -> impl IntoResponse {
    let selection = build_rest_selection(params.fields.as_deref(), GQL_TRENDING_VALID_FIELDS);
    // Parens must be omitted entirely when there's no argument: `trending()`
    // with empty parens is invalid GraphQL syntax, not "no arguments".
    let region_arg = params
        .region
        .map(|r| format!("(region: \"{}\")", escape_gql_string(r.region())));
    let args_str = region_arg.unwrap_or_default();
    let query = format!("query {{ trending{args_str} {selection} }}");

    info!(
        "Fetching trending tickers (region={:?}, fields={:?})",
        params.region, params.fields
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "trending"))).into_response()
}

/// GET /v2/fear-and-greed
///
/// Returns the crypto Fear & Greed index from alternative.me.
pub(crate) async fn get_fear_and_greed(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<FearAndGreedQuery>,
) -> impl IntoResponse {
    let selection = build_rest_selection(params.fields.as_deref(), GQL_FEAR_AND_GREED_VALID_FIELDS);
    let query = format!("query {{ fearAndGreed {selection} }}");

    info!("Fetching Fear & Greed index (fields={:?})", params.fields);

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "fearAndGreed"))).into_response()
}

/// Build the `marketCalendar { ... }` selection set, expanding `detail` with
/// its full union inline-fragment selection.
fn build_rest_market_calendar_selection(fields: Option<&str>) -> String {
    build_rest_union_selection(
        fields,
        GQL_MARKET_CALENDAR_VALID_FIELDS,
        "detail",
        &["symbol", "date", "time"],
        MARKET_CALENDAR_DETAIL_UNION_SELECTION,
    )
}

/// GET /v2/market-calendar?kind=<str>&from=<date>&to=<date>
pub(crate) async fn get_market_calendar(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<MarketCalendarQuery>,
) -> impl IntoResponse {
    let selection = build_rest_market_calendar_selection(params.fields.as_deref());
    let gql_kind = params.kind.as_gql_str();
    let query = format!(
        "query {{ marketCalendar(kind: {gql_kind}, from: \"{}\", to: \"{}\") {selection} }}",
        escape_gql_string(&params.from),
        escape_gql_string(&params.to)
    );

    info!(
        "Fetching market calendar (kind={:?}, from={}, to={})",
        params.kind, params.from, params.to
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "marketCalendar"))).into_response()
}

/// GET /v2/sector-performance
///
/// Aggregate performance for every sector, provider-routed via
/// `Providers::market()` (Yahoo screener fan-out, keyless).
pub(crate) async fn get_sector_performance(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<SectorPerformanceQuery>,
) -> impl IntoResponse {
    let selection = build_rest_selection(
        params.fields.as_deref(),
        GQL_MARKET_SECTOR_PERFORMANCE_VALID_FIELDS,
    );
    let query = format!("query {{ sectorPerformance {selection} }}");

    info!("Fetching sector performance (fields={:?})", params.fields);

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (
        StatusCode::OK,
        Json(unwrap_field(data, "sectorPerformance")),
    )
        .into_response()
}

/// GET /v2/sector-pe
///
/// Price/earnings ratios by sector, provider-routed via `Providers::market()`
/// (Yahoo screener fan-out, keyless).
pub(crate) async fn get_sector_pe(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<SectorPeQuery>,
) -> impl IntoResponse {
    let selection =
        build_rest_selection(params.fields.as_deref(), GQL_MARKET_SECTOR_PE_VALID_FIELDS);
    let query = format!("query {{ sectorPe {selection} }}");

    info!("Fetching sector PE (fields={:?})", params.fields);

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "sectorPe"))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::test_support;
    use axum::{Router, body::Body, http::Request, routing::get};
    use mockito::Matcher;
    use serde_json::json;
    use tower::ServiceExt;

    #[tokio::test]
    async fn failed_indices_are_listed_beside_the_quotes() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_body("mock-crumb")
            .create_async()
            .await;
        let batch = json!({"quoteResponse": {"result": [
            {"symbol": "DX-Y.NYB", "quoteType": "INDEX"},
        ]}});
        server
            .mock("GET", "/v7/finance/quote")
            .match_query(Matcher::Any)
            .with_body(batch.to_string())
            .create_async()
            .await;
        let state = test_support::yahoo_state(&server).await;
        let providers = state.providers.clone();
        let schema = graphql::build_schema(state);
        let app = Router::new()
            .route("/v2/indices", get(get_indices))
            .layer(Extension(schema));
        let request = Request::get("/v2/indices?region=currencies&fields=symbol")
            .body(Body::empty())
            .unwrap();

        let response = providers.scope(app.oneshot(request)).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["quotes"], json!([{"symbol": "DX-Y.NYB"}]), "{body}");
        assert_eq!(body["errors"].as_array().unwrap().len(), 4, "{body}");
        assert!(body["errors"][0]["message"].is_string(), "{body}");
    }

    #[tokio::test]
    async fn an_upstream_rate_limit_answers_with_its_retry_delay() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", Matcher::Any)
            .match_query(Matcher::Any)
            .with_body(r#"{"Error Message":"Limit Reach . Please upgrade your plan or visit our documentation for more details at https://site.financialmodelingprep.com/"}"#)
            .create_async()
            .await;
        let providers = finance_query::Providers::builder()
            .providers([finance_query::Provider::Fmp])
            .api_key(finance_query::Provider::Fmp, "rest-fixture")
            .endpoint(finance_query::Provider::Fmp, server.url())
            .requests_per_minute(finance_query::Provider::Fmp, 600_000)
            .route(
                finance_query::Capability::MARKET,
                [finance_query::Provider::Fmp],
            )
            .build()
            .await
            .unwrap();
        let providers = std::sync::Arc::new(providers);
        let schema = graphql::build_schema(finance_query_server::AppState {
            providers: providers.clone(),
            ..test_support::empty_state().await
        });
        let app = Router::new()
            .route("/v2/sector-performance", get(get_sector_performance))
            .layer(Extension(schema));
        let request = Request::get("/v2/sector-performance")
            .body(Body::empty())
            .unwrap();

        let response = providers.scope(app.oneshot(request)).await.unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            response
                .headers()
                .get("retry-after")
                .map(|v| v.to_str().unwrap()),
            Some("86400")
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"], "Rate limit exceeded", "{body}");
        assert_eq!(body["status"], 429, "{body}");
        assert_eq!(body["retryAfterSeconds"], 86400, "{body}");
        assert!(body["message"].is_string(), "{body}");
    }

    #[test]
    fn market_calendar_selection_keeps_time_beside_detail() {
        assert!(build_rest_market_calendar_selection(None).contains("time detail"));

        let selection = build_rest_market_calendar_selection(Some("time,detail"));
        assert!(selection.starts_with("{ time detail"), "{selection}");
    }
}
