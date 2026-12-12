//! Every client-input failure on a REST route answers with the JSON
//! `{"error", "status"}` envelope, whichever layer rejected it.

mod common;

use axum::Router;
use axum::http::StatusCode;
use axum::middleware;
use axum::routing::post;
use finance_query::{Industry, Sector};
use finance_query_server::params::{ChartQuery, HolderType};
use finance_query_server::rejections::json_rejections;
use serde_json::Value;

use common::{get_status, path_route, query_route, symbol_kind_route};

async fn assert_envelope(app: Router, uri: &str, status: StatusCode) {
    let (got, body) = get_status(app.layer(middleware::from_fn(json_rejections)), uri).await;
    assert_eq!(got, status, "{uri}");
    let json: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("{uri}: {body}"));
    assert_eq!(json["status"], status.as_u16(), "{uri}");
    assert!(
        json["error"].as_str().is_some_and(|m| !m.is_empty()),
        "{uri}"
    );
}

#[tokio::test]
async fn a_bad_sector_slug_is_a_json_400() {
    assert_envelope(
        path_route::<Sector>("/v2/sectors/{sector}"),
        "/v2/sectors/not-a-sector",
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn a_bad_industry_slug_is_a_json_400() {
    assert_envelope(
        path_route::<Industry>("/v2/industries/{industry}"),
        "/v2/industries/not-an-industry",
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn a_bad_holder_type_is_a_json_400() {
    assert_envelope(
        symbol_kind_route::<HolderType>("/v2/holders/{symbol}/{holder_type}"),
        "/v2/holders/AAPL/not-a-holder",
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn a_malformed_query_parameter_is_a_json_400() {
    assert_envelope(
        query_route::<ChartQuery>("/v2/chart/{symbol}"),
        "/v2/chart/AAPL?start=yesterday",
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn an_unknown_route_is_a_json_404() {
    assert_envelope(Router::new(), "/v2/nope", StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn a_wrong_method_is_a_json_405() {
    assert_envelope(
        Router::new().route("/v2/screeners/custom", post(|| async { "ok" })),
        "/v2/screeners/custom",
        StatusCode::METHOD_NOT_ALLOWED,
    )
    .await;
}
