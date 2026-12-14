//! GraphQL schema, handlers, and supporting infrastructure.
//!
//! Exposes:
//! - `POST /graphql`: query / mutation endpoint
//! - `GET  /graphql`: Apollo Sandbox / Playground UI
//! - `GET  /graphql/ws`: WebSocket subscription endpoint (graphql-ws protocol)

pub mod error;
pub mod fields;
pub mod literals;
pub mod pagination;
pub mod query;
pub mod subscription;
pub mod types;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_graphql::http::ALL_WEBSOCKET_PROTOCOLS;
use async_graphql::{EmptyMutation, Schema};
use async_graphql_axum::{GraphQLProtocol, GraphQLRequest, GraphQLResponse, GraphQLWebSocket};
use axum::{
    Extension, Router,
    extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use futures_util::future::{self, BoxFuture};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tower_http::limit::RequestBodyLimitLayer;

use crate::AppState;
use crate::limits;
use crate::rate_limit::ClientQuota;
use query::QueryRoot;
use subscription::SubscriptionRoot;

/// Alias for the fully-typed schema.
pub type FinanceSchema = Schema<QueryRoot, EmptyMutation, SubscriptionRoot>;

/// Build the GraphQL schema and attach `AppState` as shared data.
pub fn build_schema(state: AppState) -> FinanceSchema {
    Schema::build(QueryRoot::default(), EmptyMutation, SubscriptionRoot)
        .data(state)
        .limit_depth(20)
        .limit_complexity(2000)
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
    Box::pin(schema.execute(request))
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

/// graphql-ws close code for a client that has spent its rate limit.
const RATE_LIMITED_CLOSE: u16 = 4429;

/// WebSocket handler: run subscriptions over the graphql-ws protocols.
async fn graphql_ws(
    schema: FinanceSchema,
    quota: Option<Extension<ClientQuota>>,
    protocol: GraphQLProtocol,
    upgrade: WebSocketUpgrade,
) -> Response {
    limits::limit_messages(upgrade)
        .protocols(ALL_WEBSOCKET_PROTOCOLS)
        .on_upgrade(move |socket| {
            serve_operations(socket, schema, protocol, quota.map(|Extension(q)| q))
        })
}

/// Serve one socket, charging every operation it starts to the client's rate
/// limit and closing it with [`RATE_LIMITED_CLOSE`] once the limit is spent.
async fn serve_operations(
    socket: WebSocket,
    schema: FinanceSchema,
    protocol: GraphQLProtocol,
    quota: Option<ClientQuota>,
) {
    let (mut sink, stream) = socket.split();
    let limited = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&limited);
    let stream = stream.take_while(move |msg| {
        let admitted = match (&quota, msg) {
            (Some(quota), Ok(msg)) if starts_operation(msg) => quota.charge().is_ok(),
            _ => true,
        };
        flag.store(!admitted, Ordering::Relaxed);
        future::ready(admitted)
    });
    GraphQLWebSocket::new_with_pair(&mut sink, stream, schema, protocol)
        .serve()
        .await;
    if limited.load(Ordering::Relaxed) {
        let close = CloseFrame {
            code: RATE_LIMITED_CLOSE,
            reason: "Rate limit exceeded".into(),
        };
        let _ = sink.send(Message::Close(Some(close))).await;
    }
}

/// Whether `msg` starts an operation: `subscribe` in graphql-transport-ws,
/// `start` in the older subscriptions-transport-ws.
fn starts_operation(msg: &Message) -> bool {
    #[derive(Deserialize)]
    struct Envelope {
        #[serde(rename = "type")]
        kind: String,
    }
    let bytes = match msg {
        Message::Text(text) => text.as_bytes(),
        Message::Binary(bytes) => bytes,
        _ => return false,
    };
    serde_json::from_slice::<Envelope>(bytes)
        .is_ok_and(|envelope| matches!(envelope.kind.as_str(), "subscribe" | "start"))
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
            get(move |quota, protocol, upgrade| graphql_ws(schema, quota, protocol, upgrade)),
        )
}
