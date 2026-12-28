//! GraphQL schema, handlers, and supporting infrastructure.
//!
//! Exposes:
//! - `POST /graphql`: query / mutation endpoint
//! - `GET  /graphql`: Apollo Sandbox / Playground UI
//! - `GET  /graphql/ws`: WebSocket subscription endpoint (graphql-ws protocol)

mod budget;
pub mod error;
pub mod fields;
pub mod literals;
pub mod pagination;
pub mod query;
pub mod subscription;
pub mod types;
mod ws;

use async_graphql::{EmptyMutation, Schema};
use async_graphql_axum::{GraphQLRequest, GraphQLResponse};
use axum::{
    Extension, Router,
    response::{Html, IntoResponse},
    routing::{get, post},
};
use futures_util::future::BoxFuture;
use tower_http::limit::RequestBodyLimitLayer;

use crate::AppState;
use query::QueryRoot;
use subscription::SubscriptionRoot;

/// Alias for the fully-typed schema.
pub type FinanceSchema = Schema<QueryRoot, EmptyMutation, SubscriptionRoot>;

/// Build the GraphQL schema, attach `AppState` as shared data, and render
/// batch symbol errors with [`error::client_message`].
pub fn build_schema(state: AppState) -> FinanceSchema {
    finance_query::render_symbol_errors_with(error::client_message);
    Schema::build(QueryRoot::default(), EmptyMutation, SubscriptionRoot)
        .data(state)
        .limit_depth(20)
        .limit_complexity(crate::limits::MAX_COMPLEXITY)
        .finish()
}

/// Execute a request against the schema.
///
/// Callers outside this crate go through this function so that the schema's
/// resolvers are compiled once, here, instead of once per calling crate.
pub fn execute(
    schema: &FinanceSchema,
    request: async_graphql::Request,
) -> BoxFuture<'_, async_graphql::Response> {
    Box::pin(schema.execute(budget::with_budget(request)))
}

/// HTTP handler: execute a GraphQL query or mutation.
async fn graphql_handler(schema: Extension<FinanceSchema>, req: GraphQLRequest) -> GraphQLResponse {
    let timer = crate::metrics::GraphqlTimer::new("http");
    let response = execute(&schema, req.into_inner()).await;
    timer.observe(response.is_ok());

    for err in &response.errors {
        let limit_type = match err.message.as_str() {
            "Query is too complex." => Some("complexity"),
            "Query is nested too deep." => Some("depth"),
            _ => None,
        };
        if let Some(limit_type) = limit_type {
            crate::metrics::GRAPHQL_LIMIT_REJECTIONS
                .with_label_values(&[limit_type])
                .inc();
        }
    }

    response.into()
}

/// HTTP handler: serve the GraphiQL IDE.
async fn graphql_playground() -> impl IntoResponse {
    Html(
        async_graphql::http::GraphiQLSource::build()
            .endpoint("/graphql")
            .subscription_endpoint("/graphql/ws")
            .finish(),
    )
}

/// Largest request body `/graphql` reads, matching axum's default for the REST routes.
const MAX_REQUEST_BODY: usize = 2 * 1024 * 1024;

/// Build the `/graphql` sub-router. The `FinanceSchema` extension must already
/// be present on the parent router (added in `create_app`).
pub fn graphql_routes(schema: FinanceSchema) -> Router {
    Router::new()
        .route(
            "/graphql",
            post(graphql_handler)
                .layer(RequestBodyLimitLayer::new(MAX_REQUEST_BODY))
                .get(graphql_playground),
        )
        .route(
            "/graphql/ws",
            get(move |quota, protocol, upgrade| ws::graphql_ws(schema, quota, protocol, upgrade)),
        )
}
