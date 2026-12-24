//! `/graphql/ws`: subscriptions over graphql-transport-ws and the older
//! subscriptions-transport-ws, with every started operation charged to the
//! client's rate limit.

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
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use super::FinanceSchema;
use crate::limits;
use crate::rate_limit::{ClientQuota, RATE_LIMITED};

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
    limits::limit_messages(upgrade)
        .protocols(ALL_WEBSOCKET_PROTOCOLS)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            serve_operations(socket, schema, protocol, quota).await;
        })
}

/// Serve one socket. An operation refused by the client's rate limit or the
/// per-socket operation cap gets an `error` for its id; the socket and its
/// other operations carry on. An id already running closes the socket with 4409.
async fn serve_operations(
    socket: WebSocket,
    schema: FinanceSchema,
    protocol: GraphQLProtocol,
    quota: Option<ClientQuota>,
) {
    let (mut sink, stream) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(OUTBOUND_CAPACITY);
    let active = Arc::new(Mutex::new(HashSet::new()));
    let gate = Gate {
        quota,
        active: Arc::clone(&active),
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
                active.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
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
    active: Arc<Mutex<HashSet<String>>>,
}

impl Gate {
    /// The refusal to send for `msg`, or `None` to pass it to the protocol.
    fn admit(&self, msg: &Message) -> Option<Message> {
        let envelope = Envelope::read(msg)?;
        let mut active = self.active.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(id) = envelope.stopped_id() {
            active.remove(&id);
            return None;
        }
        let operation = envelope.operation()?;
        if active.contains(&operation.id) {
            return Some(operation.already_exists());
        }
        if active.len() >= limits::MAX_WS_OPERATIONS {
            let message = format!(
                "at most {} operations per socket",
                limits::MAX_WS_OPERATIONS
            );
            return Some(operation.error(&message));
        }
        if self.quota.as_ref().is_some_and(|q| q.charge().is_err()) {
            return Some(operation.error(RATE_LIMITED));
        }
        active.insert(operation.id);
        None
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

#[cfg(test)]
mod tests {
    use super::*;

    fn gate() -> Gate {
        Gate {
            quota: None,
            active: Arc::default(),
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
        assert_eq!(gate.active.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_finished_operation_frees_its_slot() {
        assert_eq!(finished_id(&frame("complete", 3)).as_deref(), Some("3"));
        assert_eq!(finished_id(&frame("error", 4)).as_deref(), Some("4"));
        assert_eq!(finished_id(&frame("next", 5)), None);
    }
}
