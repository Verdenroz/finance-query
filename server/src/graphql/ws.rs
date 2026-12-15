//! `/graphql/ws`: subscriptions over graphql-transport-ws and the older
//! subscriptions-transport-ws, with every started operation charged to the
//! client's rate limit.

use async_graphql::http::ALL_WEBSOCKET_PROTOCOLS;
use async_graphql_axum::{GraphQLProtocol, GraphQLWebSocket};
use axum::{
    Extension,
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    response::Response,
};
use futures_channel::mpsc;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

use super::FinanceSchema;
use crate::limits;
use crate::rate_limit::{ClientQuota, RATE_LIMITED};

/// Outbound frames buffered between the protocol task and the socket.
const OUTBOUND_CAPACITY: usize = 32;

/// WebSocket handler: run subscriptions over the graphql-ws protocols.
pub(super) async fn graphql_ws(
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

/// Serve one socket. An operation the client's rate limit refuses gets an
/// `error` for its id; the socket and its other operations carry on.
async fn serve_operations(
    socket: WebSocket,
    schema: FinanceSchema,
    protocol: GraphQLProtocol,
    quota: Option<ClientQuota>,
) {
    let (mut sink, stream) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(OUTBOUND_CAPACITY);
    let refusals = out_tx.clone();
    let input = stream.filter(move |msg| {
        let refused = match (&quota, msg) {
            (Some(quota), Ok(msg)) => {
                OperationStart::parse(msg).filter(|_| quota.charge().is_err())
            }
            _ => None,
        };
        let mut refusals = refusals.clone();
        async move {
            match refused {
                Some(operation) => {
                    let _ = refusals.send(operation.error(RATE_LIMITED)).await;
                    false
                }
                None => true,
            }
        }
    });

    let protocol_task = GraphQLWebSocket::new_with_pair(out_tx, input, schema, protocol).serve();
    let forward = async move {
        while let Some(message) = out_rx.next().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
    };
    futures_util::future::join(protocol_task, forward).await;
}

/// A message that starts an operation: `subscribe` in graphql-transport-ws,
/// `start` in subscriptions-transport-ws.
struct OperationStart {
    id: String,
    legacy: bool,
}

impl OperationStart {
    fn parse(msg: &Message) -> Option<Self> {
        #[derive(Deserialize)]
        struct Envelope {
            #[serde(rename = "type")]
            kind: String,
            id: Option<String>,
        }
        let bytes = match msg {
            Message::Text(text) => text.as_bytes(),
            Message::Binary(bytes) => bytes,
            _ => return None,
        };
        let envelope: Envelope = serde_json::from_slice(bytes).ok()?;
        let legacy = match envelope.kind.as_str() {
            "subscribe" => false,
            "start" => true,
            _ => return None,
        };
        Some(Self {
            id: envelope.id?,
            legacy,
        })
    }

    /// The protocol's `error` message for this operation.
    fn error(&self, message: &str) -> Message {
        let error = serde_json::json!({ "message": message });
        let payload = if self.legacy {
            error
        } else {
            serde_json::json!([error])
        };
        let frame = serde_json::json!({ "type": "error", "id": self.id, "payload": payload });
        Message::Text(frame.to_string().into())
    }
}
