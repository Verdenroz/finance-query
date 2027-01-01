use async_graphql::{Name, Variables};
use axum::{
    extract::{Extension, Path, Query},
    http::HeaderMap,
    response::{IntoResponse, Json},
};
use finance_query_server::params::{QuoteQuery, QuotesQuery};
use tracing::info;

use axum::http::StatusCode;
use finance_query_server::graphql::{
    self,
    fields::{
        GQL_QUOTE_VALID_FIELDS, gql_string_list_literal, split_symbol_list, unwrap_field,
        unwrap_ticker_field,
    },
    pagination::{build_connection_selection, unwrap_nested_connection},
};
use finance_query_server::lang;

use super::gql_bridge::{build_rest_selection, execute_gql_rest, gql_literal};
use super::support::parse_format;

/// GET /v2/quote/{symbol}
///
/// Query: `logo` (bool, default: false), `format` (raw|pretty|both), `fields` (comma-separated)
pub(crate) async fn get_quote(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(symbol): Path<String>,
    Query(params): Query<QuoteQuery>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let format = parse_format(params.format);
    let lang = lang::resolve_lang(params.lang.as_deref(), &headers);
    let gql_format = gql_literal!(value_format, format);

    let selection = build_rest_selection(params.fields.as_deref(), GQL_QUOTE_VALID_FIELDS);

    let lang_arg = match &lang {
        Some(l) => format!(", lang: \"{}\"", l),
        None => String::new(),
    };

    let query = format!(
        "query GetQuote($symbol: String!, $logo: Boolean) {{ ticker(symbol: $symbol) {{ quote(logo: $logo, format: {}{}) {} }} }}",
        gql_format, lang_arg, selection
    );

    let mut variables = Variables::default();
    variables.insert(Name::new("symbol"), symbol.clone().into());
    variables.insert(Name::new("logo"), params.logo.into());

    info!(
        "Received quote request for symbol: {} (logo={}, format={}, fields={:?})",
        symbol,
        params.logo,
        format.as_str(),
        params.fields
    );

    let data = match execute_gql_rest(&schema, &query, variables).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };

    (StatusCode::OK, Json(unwrap_ticker_field(data, "quote"))).into_response()
}

/// GET /v2/quotes
///
/// Query: `symbols` (comma-separated, required), `logo` (bool, default: false),
///        `format` (raw|pretty|both), `fields` (comma-separated)
///
/// Uses batch fetching via Tickers for optimal performance (single API call).
pub(crate) async fn get_quotes(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<QuotesQuery>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let format = parse_format(params.format);
    let lang = lang::resolve_lang(params.lang.as_deref(), &headers);

    let gql_format = gql_literal!(value_format, format);
    let lang_arg = match &lang {
        Some(l) => format!(", lang: \"{}\"", l),
        None => String::new(),
    };
    let logo_arg = if params.logo { ", logo: true" } else { "" };
    let inner_selection = build_rest_selection(params.fields.as_deref(), GQL_QUOTE_VALID_FIELDS);
    let selection = build_connection_selection(&inner_selection);

    let syms: Vec<&str> = split_symbol_list(&params.symbols);
    let syms_literal = gql_string_list_literal(&syms);

    let mut conn_args = Vec::new();
    if let Some(limit) = params.limit {
        conn_args.push(format!("first: {limit}"));
    }
    if let Some(cursor) = params.cursor.as_deref() {
        conn_args.push(format!(
            "after: \"{}\"",
            cursor.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }
    let conn_args_str = if conn_args.is_empty() {
        String::new()
    } else {
        format!("({})", conn_args.join(", "))
    };

    let query = format!(
        "query {{ quotes(symbols: [{}], format: {}{}{}) {{ quotes{} {} errors {{ symbol message }} }} }}",
        syms_literal, gql_format, logo_arg, lang_arg, conn_args_str, selection
    );

    info!(
        "Fetching batch quotes for {} symbols (logo={}, format={}, fields={:?})",
        syms.len(),
        params.logo,
        format.as_str(),
        params.fields
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };

    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result = unwrap_nested_connection(unwrap_field(data, "quotes"), "quotes", paginated);
    (StatusCode::OK, Json(result)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::test_support;
    use axum::{Router, body::Body, http::Request, routing::get};
    use mockito::Matcher;
    use serde_json::json;
    use tower::ServiceExt;

    const REFUSED: &str = "yahoo refused the server's credentials";

    async fn yahoo_refusing_bad() -> (mockito::ServerGuard, crate::AppState) {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_body("mock-crumb")
            .create_async()
            .await;
        server
            .mock("GET", "/v7/finance/quote")
            .match_query(Matcher::Any)
            .with_status(500)
            .create_async()
            .await;
        server
            .mock("GET", "/v10/finance/quoteSummary/AAPL")
            .match_query(Matcher::Any)
            .with_body(include_str!(
                "../../../tests/fixtures/yahoo/quote_summary_price.json"
            ))
            .create_async()
            .await;
        server
            .mock("GET", "/v10/finance/quoteSummary/BAD")
            .match_query(Matcher::Any)
            .with_status(401)
            .create_async()
            .await;
        let state = test_support::yahoo_state(&server).await;
        (server, state)
    }

    #[tokio::test]
    async fn graphql_batch_errors_hide_a_refused_credential() {
        let (_server, state) = yahoo_refusing_bad().await;
        let providers = state.providers.clone();
        let schema = graphql::build_schema(state);
        let query = r#"{ quotes(symbols: ["AAPL", "BAD"]) { errors { symbol message } } }"#;

        let response = providers.scope(schema.execute(query)).await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        let data = response.data.into_json().unwrap();
        assert_eq!(
            data["quotes"]["errors"],
            json!([{"symbol": "BAD", "message": REFUSED}])
        );
    }

    #[tokio::test]
    async fn rest_batch_errors_hide_a_refused_credential() {
        let (_server, state) = yahoo_refusing_bad().await;
        let providers = state.providers.clone();
        let app = Router::new()
            .route("/v2/quotes", get(get_quotes))
            .layer(Extension(graphql::build_schema(state)));
        let request = Request::get("/v2/quotes?symbols=AAPL,BAD&fields=symbol")
            .body(Body::empty())
            .unwrap();

        let response = providers.scope(app.oneshot(request)).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body["errors"],
            json!([{"symbol": "BAD", "message": REFUSED}]),
            "{body}"
        );
    }

    #[tokio::test]
    async fn batch_quotes_and_sparks_answer_both_case_variants() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_body("mock-crumb")
            .create_async()
            .await;
        let quote = server
            .mock("GET", "/v7/finance/quote")
            .match_query(Matcher::UrlEncoded("symbols".into(), "aapl".into()))
            .with_body(
                serde_json::json!({"quoteResponse": {
                    "result": [{"symbol": "AAPL"}],
                    "error": null
                }})
                .to_string(),
            )
            .expect(1)
            .create_async()
            .await;
        let spark = server
            .mock("GET", "/v7/finance/spark")
            .match_query(Matcher::UrlEncoded("symbols".into(), "aapl".into()))
            .with_body(
                serde_json::json!({"spark": {"result": [{"symbol": "AAPL", "response": [{
                    "meta": {"symbol": "AAPL"},
                    "timestamp": [1705276800],
                    "indicators": {"quote": [{"close": [1.5]}]}
                }]}], "error": null}})
                .to_string(),
            )
            .expect(1)
            .create_async()
            .await;

        let state = test_support::yahoo_state(&server).await;
        let providers = state.providers.clone();
        let schema = graphql::build_schema(state);
        let response = providers
            .scope(schema.execute(
                r#"{
                    quotes(symbols: ["aapl", "AAPL"]) {
                        quotes { edges { node { symbol } } }
                        errors { symbol }
                    }
                    spark(symbols: ["aapl", "AAPL"]) {
                        sparks { symbol }
                        errors { symbol }
                    }
                }"#,
            ))
            .await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(
            response.data.into_json().unwrap(),
            serde_json::json!({
                "quotes": {
                    "quotes": {"edges": [
                        {"node": {"symbol": "aapl"}},
                        {"node": {"symbol": "AAPL"}},
                    ]},
                    "errors": [],
                },
                "spark": {
                    "sparks": [{"symbol": "aapl"}, {"symbol": "AAPL"}],
                    "errors": [],
                },
            })
        );
        quote.assert_async().await;
        spark.assert_async().await;
    }

    #[tokio::test]
    async fn a_case_folded_echo_answers_the_spelling_asked() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v1/test/getcrumb")
            .with_body("mock-crumb")
            .create_async()
            .await;
        let symbols = || Matcher::UrlEncoded("symbols".into(), "AApL,TPC,TpC".into());
        server
            .mock("GET", "/v7/finance/quote")
            .match_query(symbols())
            .with_body(
                serde_json::json!({"quoteResponse": {
                    "result": [{"symbol": "AAPL"}, {"symbol": "TPC"}],
                    "error": null
                }})
                .to_string(),
            )
            .create_async()
            .await;
        let spark = |symbol: &str| {
            serde_json::json!({"symbol": symbol, "response": [{
                "meta": {"symbol": symbol},
                "timestamp": [1705276800],
                "indicators": {"quote": [{"close": [1.5]}]}
            }]})
        };
        server
            .mock("GET", "/v7/finance/spark")
            .match_query(symbols())
            .with_body(
                serde_json::json!({"spark": {"result": [spark("AAPL"), spark("TPC")], "error": null}})
                    .to_string(),
            )
            .create_async()
            .await;

        let state = test_support::yahoo_state(&server).await;
        let providers = state.providers.clone();
        let schema = graphql::build_schema(state);
        let response = providers
            .scope(schema.execute(
                r#"{
                    quotes(symbols: ["AApL", "TpC", "TPC"]) {
                        quotes { edges { node { symbol } } }
                        errors { symbol }
                    }
                    spark(symbols: ["AApL", "TpC", "TPC"]) {
                        sparks { symbol }
                        errors { symbol }
                    }
                }"#,
            ))
            .await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(
            response.data.into_json().unwrap(),
            serde_json::json!({
                "quotes": {
                    "quotes": {"edges": [
                        {"node": {"symbol": "AApL"}},
                        {"node": {"symbol": "TPC"}},
                    ]},
                    "errors": [{"symbol": "TpC"}],
                },
                "spark": {
                    "sparks": [{"symbol": "AApL"}, {"symbol": "TPC"}],
                    "errors": [{"symbol": "TpC"}],
                },
            })
        );
    }
}
