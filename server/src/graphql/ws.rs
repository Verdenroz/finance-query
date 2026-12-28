//! `/graphql/ws`: subscriptions over graphql-transport-ws and the older
//! subscriptions-transport-ws, with every started operation charged to the
//! client's rate limit.

use async_graphql::Executor;
use async_graphql::http::ALL_WEBSOCKET_PROTOCOLS;
use async_graphql_axum::{GraphQLProtocol, GraphQLWebSocket};
use axum::{
    Extension,
    extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    response::{IntoResponse, Response},
};
use futures_channel::mpsc;
use futures_util::{SinkExt, StreamExt, future};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use super::{FinanceSchema, budget::with_budget};
use crate::rate_limit::{ClientQuota, RATE_LIMITED};
use crate::{limits, metrics};

/// Outbound frames buffered between the protocol task and the socket.
const OUTBOUND_CAPACITY: usize = 32;

/// graphql-transport-ws close code for an operation id already in use.
const DUPLICATE_ID_CLOSE: u16 = 4409;

/// WebSocket handler: run subscriptions over the graphql-ws protocols.
pub(super) async fn graphql_ws(
    schema: FinanceSchema,
    quota: Option<Extension<ClientQuota>>,
    protocol: GraphQLProtocol,
    upgrade: WebSocketUpgrade,
) -> Response {
    let quota = quota.map(|Extension(q)| q);
    let permit = match limits::admit_socket(quota.as_ref()) {
        Ok(permit) => permit,
        Err(refused) => return refused.into_response(),
    };
    let connections = metrics::WEBSOCKET_CONNECTIONS.clone();
    let upgrade = upgrade.protocols(ALL_WEBSOCKET_PROTOCOLS);
    limits::upgrade_counted(upgrade, connections, move |socket| async move {
        let _permit = permit;
        serve_schema(socket, schema, protocol, quota).await;
    })
}

/// Serve one socket's operations against the schema, each with its own budget.
async fn serve_schema(
    socket: WebSocket,
    schema: FinanceSchema,
    protocol: GraphQLProtocol,
    quota: Option<ClientQuota>,
) {
    serve_operations(socket, BudgetedSchema(schema), protocol, quota).await;
}

/// The schema with a fresh per-request budget on every operation a socket runs.
#[derive(Clone)]
struct BudgetedSchema(FinanceSchema);

impl Executor for BudgetedSchema {
    fn execute(
        &self,
        request: async_graphql::Request,
    ) -> impl Future<Output = async_graphql::Response> + Send {
        Executor::execute(&self.0, with_budget(request))
    }

    fn execute_stream(
        &self,
        request: async_graphql::Request,
        session_data: Option<Arc<async_graphql::Data>>,
    ) -> futures_util::stream::BoxStream<'static, async_graphql::Response> {
        Executor::execute_stream(&self.0, with_budget(request), session_data)
    }
}

/// Serve one socket. An operation refused by the client's rate limit or the
/// per-socket operation cap gets an `error` for its id; the socket and its
/// other operations carry on. An id already running closes the socket with 4409.
async fn serve_operations(
    socket: WebSocket,
    schema: impl Executor,
    protocol: GraphQLProtocol,
    quota: Option<ClientQuota>,
) {
    let (mut sink, stream) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(OUTBOUND_CAPACITY);
    let operations = Arc::new(Mutex::new(Operations::default()));
    let gate = Gate {
        quota,
        operations: Arc::clone(&operations),
    };
    let refusals = out_tx.clone();
    let input = tokio_stream::StreamExt::timeout(stream, limits::WS_IDLE_TIMEOUT)
        .take_while(|received| future::ready(received.is_ok()))
        .filter_map(|received| future::ready(received.ok()))
        .filter(move |msg| {
            let refusal = msg.as_ref().ok().and_then(|msg| gate.admit(msg));
            let mut refusals = refusals.clone();
            async move {
                match refusal {
                    Some(refusal) => {
                        let _ = refusals.send(refusal).await;
                        false
                    }
                    None => true,
                }
            }
        });

    let protocol_task = GraphQLWebSocket::new_with_pair(out_tx, input, schema, protocol).serve();
    let forward = async move {
        let mut ping = limits::ping_interval();
        loop {
            let message = tokio::select! {
                message = out_rx.next() => match message {
                    Some(message) => message,
                    None => break,
                },
                _ = ping.tick() => Message::Ping(Default::default()),
            };
            if let Some(id) = finished_id(&message) {
                operations
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .finish(&id);
            }
            if sink.send(message).await.is_err() {
                break;
            }
        }
    };
    future::join(protocol_task, forward).await;
}

/// Admission for the operations a socket starts and stops.
struct Gate {
    quota: Option<ClientQuota>,
    operations: Arc<Mutex<Operations>>,
}

impl Gate {
    /// The refusal to send for `msg`, or `None` to pass it to the protocol.
    fn admit(&self, msg: &Message) -> Option<Message> {
        let envelope = Envelope::read(msg)?;
        let mut operations = self.operations.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(id) = envelope.stopped_id() {
            operations.stop(id);
            return None;
        }
        let operation = envelope.operation()?;
        if operations.running.contains(&operation.id) {
            return Some(operation.already_exists());
        }
        if operations.running.len() >= limits::MAX_WS_OPERATIONS {
            let message = format!(
                "at most {} operations per socket",
                limits::MAX_WS_OPERATIONS
            );
            return Some(operation.error(&message, "BAD_REQUEST", 400));
        }
        if self.quota.as_ref().is_some_and(|q| q.charge().is_err()) {
            return Some(operation.error(RATE_LIMITED, "RATE_LIMITED", 429));
        }
        operations.running.insert(operation.id);
        None
    }
}

/// The operation ids of one socket.
#[derive(Default)]
struct Operations {
    running: HashSet<String>,
    /// `complete` frames still to be sent for stopped operations, counted by id
    /// so they cannot free a later operation reusing it.
    stale_ends: HashMap<String, usize>,
}

impl Operations {
    /// The client ended `id`, which the server still answers with a `complete`.
    fn stop(&mut self, id: String) {
        if self.running.remove(&id) {
            *self.stale_ends.entry(id).or_default() += 1;
        }
    }

    /// A `complete` or `error` frame for `id` is going out.
    fn finish(&mut self, id: &str) {
        match self.stale_ends.get_mut(id) {
            Some(1) => {
                self.stale_ends.remove(id);
            }
            Some(count) => *count -= 1,
            None => {
                self.running.remove(id);
            }
        }
    }
}

/// The `type` and `id` of a protocol message.
#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
}

impl Envelope {
    fn read(msg: &Message) -> Option<Self> {
        let bytes = match msg {
            Message::Text(text) => text.as_bytes(),
            Message::Binary(bytes) => bytes,
            _ => return None,
        };
        serde_json::from_slice(bytes).ok()
    }

    fn operation(self) -> Option<OperationStart> {
        let legacy = match self.kind.as_str() {
            "subscribe" => false,
            "start" => true,
            _ => return None,
        };
        Some(OperationStart {
            id: self.id?,
            legacy,
        })
    }

    /// The id a client `complete`/`stop` ends.
    fn stopped_id(&self) -> Option<String> {
        matches!(self.kind.as_str(), "complete" | "stop")
            .then(|| self.id.clone())
            .flatten()
    }
}

/// The operation a server `complete` or `error` frame ends. The protocol
/// writes `type` first, so data frames are skipped without a full parse.
fn finished_id(msg: &Message) -> Option<String> {
    let Message::Text(text) = msg else {
        return None;
    };
    let text = text.as_str();
    if !(text.starts_with(r#"{"type":"complete""#) || text.starts_with(r#"{"type":"error""#)) {
        return None;
    }
    Envelope::read(msg)?.id
}

/// A message that starts an operation: `subscribe` in graphql-transport-ws,
/// `start` in subscriptions-transport-ws.
struct OperationStart {
    id: String,
    legacy: bool,
}

impl OperationStart {
    /// The close that ends a socket reusing the id of a running operation.
    fn already_exists(&self) -> Message {
        Message::Close(Some(CloseFrame {
            code: DUPLICATE_ID_CLOSE,
            reason: format!("Subscriber for {} already exists", self.id).into(),
        }))
    }

    /// The protocol's `error` message for this operation, with the `code` and
    /// `status` extensions every other GraphQL error carries.
    fn error(&self, message: &str, code: &str, status: u16) -> Message {
        let error = serde_json::json!({
            "message": message,
            "extensions": { "code": code, "status": status },
        });
        let payload = if self.legacy {
            error
        } else {
            serde_json::json!([error])
        };
        let frame = serde_json::json!({ "type": "error", "id": self.id, "payload": payload });
        Message::Text(frame.to_string().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_graphql::{EmptyMutation, Schema};
    use std::time::Duration;
    use tokio_tungstenite::tungstenite::{Message as ClientMessage, client::IntoClientRequest};

    fn gate() -> Gate {
        Gate {
            quota: None,
            operations: Arc::default(),
        }
    }

    fn frame(kind: &str, id: usize) -> Message {
        Message::Text(format!(r#"{{"type":"{kind}","id":"{id}"}}"#).into())
    }

    #[test]
    fn a_socket_runs_at_most_the_operation_cap() {
        let gate = gate();
        for id in 0..limits::MAX_WS_OPERATIONS {
            assert!(gate.admit(&frame("subscribe", id)).is_none());
        }
        let refused = gate.admit(&frame("subscribe", 99)).unwrap();
        assert!(refused.to_text().unwrap().contains(r#""type":"error""#));

        assert!(gate.admit(&frame("complete", 0)).is_none());
        assert!(gate.admit(&frame("subscribe", 99)).is_none());
    }

    fn refusal_extensions(refused: Message) -> serde_json::Value {
        let frame: serde_json::Value = serde_json::from_str(refused.to_text().unwrap()).unwrap();
        frame["payload"][0]["extensions"].clone()
    }

    #[test]
    fn an_operation_over_the_cap_is_refused_as_a_bad_request() {
        let gate = gate();
        for id in 0..limits::MAX_WS_OPERATIONS {
            gate.admit(&frame("subscribe", id));
        }
        let refused = gate.admit(&frame("subscribe", 99)).unwrap();

        assert_eq!(
            refusal_extensions(refused),
            serde_json::json!({"code": "BAD_REQUEST", "status": 400})
        );
    }

    #[test]
    fn a_rate_limited_operation_carries_its_code() {
        let gate = Gate {
            quota: Some(ClientQuota::spent()),
            operations: Arc::default(),
        };
        let refused = gate.admit(&frame("subscribe", 1)).unwrap();

        assert_eq!(
            refusal_extensions(refused),
            serde_json::json!({"code": "RATE_LIMITED", "status": 429})
        );
    }

    #[test]
    fn a_running_id_is_refused_with_a_close_and_not_recharged() {
        let gate = gate();
        assert!(gate.admit(&frame("subscribe", 1)).is_none());

        for kind in ["subscribe", "start"] {
            let Some(Message::Close(Some(close))) = gate.admit(&frame(kind, 1)) else {
                panic!("a repeated {kind} id should close the socket");
            };
            assert_eq!(close.code, 4409);
            assert_eq!(close.reason.as_str(), "Subscriber for 1 already exists");
        }
        assert_eq!(gate.operations.lock().unwrap().running.len(), 1);
    }

    struct Query;

    #[async_graphql::Object]
    impl Query {
        async fn ok(&self) -> bool {
            true
        }
    }

    struct Idle;

    #[async_graphql::Subscription]
    impl Idle {
        async fn never(&self) -> impl futures_util::Stream<Item = bool> {
            futures_util::stream::pending()
        }
    }

    async fn idle_socket(protocol: GraphQLProtocol, upgrade: WebSocketUpgrade) -> Response {
        let schema = Schema::new(Query, EmptyMutation, Idle);
        upgrade
            .protocols(ALL_WEBSOCKET_PROTOCOLS)
            .on_upgrade(move |socket| serve_operations(socket, schema, protocol, None))
    }

    type Socket = tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >;

    async fn next_of_type(socket: &mut Socket, kind: &str) -> String {
        let marker = format!(r#""type":"{kind}""#);
        loop {
            let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
                .await
                .unwrap_or_else(|_| panic!("no {kind} frame"))
                .unwrap()
                .unwrap();
            let text = message.to_text().unwrap();
            if text.contains(&marker) {
                return text.to_string();
            }
        }
    }

    #[tokio::test]
    async fn a_stopped_operations_complete_does_not_free_a_reused_id() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = axum::Router::new().route("/", axum::routing::get(idle_socket));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut request = format!("ws://{addr}/").into_client_request().unwrap();
        request.headers_mut().insert(
            "sec-websocket-protocol",
            "graphql-transport-ws".parse().unwrap(),
        );
        let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();

        let subscribe = |id: usize| {
            format!(
                r#"{{"type":"subscribe","id":"{id}","payload":{{"query":"subscription {{ never }}"}}}}"#
            )
        };
        // One write, so the reuse is admitted before the stop is answered.
        for frame in [
            r#"{"type":"connection_init"}"#.to_string(),
            subscribe(0),
            r#"{"type":"complete","id":"0"}"#.to_string(),
            subscribe(0),
        ] {
            socket.feed(ClientMessage::text(frame)).await.unwrap();
        }
        socket.flush().await.unwrap();
        next_of_type(&mut socket, "complete").await;

        for id in 1..=limits::MAX_WS_OPERATIONS {
            socket
                .send(ClientMessage::text(subscribe(id)))
                .await
                .unwrap();
        }
        let refused = next_of_type(&mut socket, "error").await;
        let over_cap = format!(r#""id":"{}""#, limits::MAX_WS_OPERATIONS);
        assert!(refused.contains(&over_cap), "{refused}");
    }

    async fn coin_socket(
        axum::extract::State(state): axum::extract::State<crate::AppState>,
        protocol: GraphQLProtocol,
        upgrade: WebSocketUpgrade,
    ) -> Response {
        let providers = Arc::clone(&state.providers);
        let schema = super::super::build_schema(state);
        upgrade
            .protocols(ALL_WEBSOCKET_PROTOCOLS)
            .on_upgrade(move |socket| async move {
                providers
                    .scope(serve_schema(socket, schema, protocol, None))
                    .await
            })
    }

    #[tokio::test]
    async fn socket_operations_carry_a_coin_history_budget() {
        let mut upstream = mockito::Server::new_with_opts_async(Default::default()).await;
        upstream
            .mock("GET", "/api/v3/coins/markets")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"[{"id": "aave", "symbol": "aave", "name": "Aave"}]"#)
            .create_async()
            .await;
        upstream
            .mock("GET", "/protocol/aave")
            .with_body(r#"{"tvl": [{"date": 1705276800, "totalLiquidityUSD": 4.0}]}"#)
            .create_async()
            .await;
        let providers = finance_query::Providers::builder()
            .providers([
                finance_query::Provider::CoinGecko,
                finance_query::Provider::DefiLlama,
            ])
            .endpoint(finance_query::Provider::CoinGecko, upstream.url())
            .endpoint(finance_query::Provider::DefiLlama, upstream.url())
            .route(
                finance_query::Capability::CRYPTO,
                [
                    finance_query::Provider::CoinGecko,
                    finance_query::Provider::DefiLlama,
                ],
            )
            .build()
            .await
            .unwrap();
        let state = crate::AppState {
            cache: crate::cache::Cache::new(None).await,
            stream_hub: crate::StreamHub::new(),
            feed_hub: crate::FeedHub::new(),
            providers: Arc::new(providers),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = axum::Router::new()
            .route("/", axum::routing::get(coin_socket))
            .with_state(state);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut request = format!("ws://{addr}/").into_client_request().unwrap();
        request.headers_mut().insert(
            "sec-websocket-protocol",
            "graphql-transport-ws".parse().unwrap(),
        );
        let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();

        for frame in [
            r#"{"type":"connection_init"}"#,
            r#"{"type":"subscribe","id":"1","payload":{"query":"{ cryptoCoins(count: 1) { nodes { tvlHistory { nodes { tvl } } } } }"}}"#,
        ] {
            socket.send(ClientMessage::text(frame)).await.unwrap();
        }
        let next = next_of_type(&mut socket, "next").await;

        assert!(
            next.contains(r#""tvlHistory":{"nodes":[{"tvl":4.0}]}"#),
            "{next}"
        );
        assert!(!next.contains("errors"), "{next}");
    }

    #[test]
    fn a_finished_operation_frees_its_slot() {
        assert_eq!(finished_id(&frame("complete", 3)).as_deref(), Some("3"));
        assert_eq!(finished_id(&frame("error", 4)).as_deref(), Some("4"));
        assert_eq!(finished_id(&frame("next", 5)), None);
    }
}
