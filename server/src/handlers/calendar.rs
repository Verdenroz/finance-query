use async_graphql::Variables;
use axum::{
    extract::{Extension, Query},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use finance_query_server::graphql::{
    self,
    fields::{
        CALENDAR_EVENT_UNION_SELECTION, GQL_CALENDAR_VALID_FIELDS, gql_string_list_literal,
        split_symbol_list, unwrap_field,
    },
};
use finance_query_server::params::CalendarQuery;
use tracing::info;

use super::gql_bridge::{build_rest_union_selection, execute_gql_rest, gql_literal};

/// Build the `calendar { ... }` selection set, expanding `event` with its
/// full union inline-fragment selection (see `CALENDAR_EVENT_UNION_SELECTION`).
fn build_rest_calendar_selection(fields: Option<&str>) -> String {
    build_rest_union_selection(
        fields,
        GQL_CALENDAR_VALID_FIELDS,
        "event",
        &["timestamp", "date", "symbol"],
        CALENDAR_EVENT_UNION_SELECTION,
    )
}

/// GET /v2/calendar?symbols=<csv>&range=<str>
pub(crate) async fn get_calendar(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<CalendarQuery>,
) -> impl IntoResponse {
    let symbols: Vec<&str> = split_symbol_list(&params.symbols);
    let syms_literal = gql_string_list_literal(&symbols);
    let gql_range = gql_literal!(time_range, params.range);
    let selection = build_rest_calendar_selection(params.fields.as_deref());

    let query = format!(
        "query {{ calendar(symbols: [{}], range: {}) {{ events {} errors {{ symbol message }} economicError {{ message }} }} }}",
        syms_literal, gql_range, selection
    );

    info!(
        "Fetching calendar for {} symbols (range={})",
        symbols.len(),
        params.range
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "calendar"))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::test_support;
    use axum::{Router, body::Body, http::Request, routing::get};
    use finance_query_server::limits::MAX_BATCH;
    use mockito::Matcher;
    use serde_json::json;
    use tower::ServiceExt;

    #[tokio::test]
    async fn more_symbols_than_the_batch_limit_is_a_400() {
        let schema = graphql::build_schema(test_support::empty_state().await);
        let app = Router::new()
            .route("/v2/calendar", get(get_calendar))
            .layer(Extension(schema));
        let symbols = vec!["A"; MAX_BATCH + 1].join(",");
        let request = Request::get(format!("/v2/calendar?symbols={symbols}"))
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8_lossy(&body);
        assert!(body.contains(&MAX_BATCH.to_string()), "{body}");
    }

    #[tokio::test]
    async fn a_failed_symbol_is_listed_beside_the_events() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_body("mock-crumb")
            .create_async()
            .await;
        let earnings = chrono::Utc::now().timestamp() + 5 * 86_400;
        let summary = json!({"quoteSummary": {"result": [{
            "price": {"symbol": "AAPL"},
            "calendarEvents": {"earnings": {"earningsDate": [{"raw": earnings}]}},
        }]}});
        server
            .mock("GET", "/v10/finance/quoteSummary/AAPL")
            .match_query(Matcher::Any)
            .with_body(summary.to_string())
            .create_async()
            .await;
        server
            .mock("GET", "/v7/finance/options/AAPL")
            .match_query(Matcher::Any)
            .with_body(json!({"optionChain": {"result": [], "error": null}}).to_string())
            .create_async()
            .await;
        server
            .mock("GET", "/v10/finance/quoteSummary/BADSYM")
            .match_query(Matcher::Any)
            .with_status(404)
            .create_async()
            .await;
        let state = test_support::yahoo_state(&server).await;
        let providers = state.providers.clone();
        let schema = graphql::build_schema(state);
        let app = Router::new()
            .route("/v2/calendar", get(get_calendar))
            .layer(Extension(schema));
        let request = Request::get("/v2/calendar?symbols=AAPL,BADSYM&fields=symbol")
            .body(Body::empty())
            .unwrap();

        let response = providers.scope(app.oneshot(request)).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["events"], json!([{"symbol": "AAPL"}]), "{body}");
        assert_eq!(body["errors"].as_array().unwrap().len(), 1, "{body}");
        assert_eq!(body["errors"][0]["symbol"], "BADSYM");
        assert!(!body["errors"][0]["message"].as_str().unwrap().is_empty());
    }
    #[tokio::test]
    async fn an_unreachable_economic_provider_names_no_host() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_body("mock-crumb")
            .create_async()
            .await;
        let summary = json!({"quoteSummary": {"result": [{"price": {"symbol": "AAPL"}}]}});
        server
            .mock("GET", "/v10/finance/quoteSummary/AAPL")
            .match_query(Matcher::Any)
            .with_body(summary.to_string())
            .create_async()
            .await;
        server
            .mock("GET", "/v7/finance/options/AAPL")
            .match_query(Matcher::Any)
            .with_body(json!({"optionChain": {"result": [], "error": null}}).to_string())
            .create_async()
            .await;
        let providers = finance_query::Providers::builder()
            .providers([
                finance_query::Provider::Yahoo,
                finance_query::Provider::Fred,
            ])
            .endpoint(finance_query::Provider::Yahoo, server.url())
            .api_key(finance_query::Provider::Fred, "fixture")
            .endpoint(finance_query::Provider::Fred, "http://127.0.0.1:9")
            .route(
                finance_query::Capability::ECONOMIC,
                [finance_query::Provider::Fred],
            )
            .build()
            .await
            .unwrap();
        let state = finance_query_server::AppState {
            providers: std::sync::Arc::new(providers),
            ..test_support::empty_state().await
        };
        let providers = state.providers.clone();
        let app = Router::new()
            .route("/v2/calendar", get(get_calendar))
            .layer(Extension(graphql::build_schema(state)));
        let request = Request::get("/v2/calendar?symbols=AAPL")
            .body(Body::empty())
            .unwrap();

        let response = providers.scope(app.oneshot(request)).await.unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(
            body["economicError"]["message"], "Request to upstream failed",
            "{body}"
        );
        assert!(!body.to_string().contains("127.0.0.1"), "{body}");
    }
}
