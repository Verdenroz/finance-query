//! Caps on client input shared by every surface the server exposes.

use std::time::Duration;

use async_graphql::{CustomValidator, InputType, InputValueError};
use axum::{
    Json,
    extract::{WebSocketUpgrade, ws::Message},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use futures_util::{Stream, StreamExt};
use tokio::time::{Instant, Interval};

use crate::rate_limit::{ClientQuota, SocketPermit};

/// Largest WebSocket message, and frame, a server socket accepts.
pub const MAX_WS_MESSAGE: usize = 64 * 1024;

/// Cap a socket's incoming messages and frames at [`MAX_WS_MESSAGE`].
pub fn limit_messages(ws: WebSocketUpgrade) -> WebSocketUpgrade {
    ws.max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
}

/// How often a server socket pings its client.
pub const WS_PING_INTERVAL: Duration = Duration::from_secs(30);

/// A socket that hears nothing from its client this long, pongs included,
/// is closed.
pub const WS_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// The next message from a socket's client; `None` once it closes, errors or
/// sends nothing for [`WS_IDLE_TIMEOUT`].
pub async fn next_message<S>(socket: &mut S) -> Option<Message>
where
    S: Stream<Item = Result<Message, axum::Error>> + Unpin,
{
    tokio::time::timeout(WS_IDLE_TIMEOUT, socket.next())
        .await
        .ok()??
        .ok()
}

/// Ticks every [`WS_PING_INTERVAL`], starting one interval from now.
pub fn ping_interval() -> Interval {
    tokio::time::interval_at(Instant::now() + WS_PING_INTERVAL, WS_PING_INTERVAL)
}

/// Most WebSockets one client may hold open at once.
pub const MAX_SOCKETS_PER_CLIENT: usize = 10;

/// Most operations one `/graphql/ws` socket may run at once.
pub const MAX_WS_OPERATIONS: usize = 10;

/// A client already holds [`MAX_SOCKETS_PER_CLIENT`]; answers the upgrade
/// with a 429.
pub struct TooManySockets;

impl IntoResponse for TooManySockets {
    fn into_response(self) -> Response {
        let status = StatusCode::TOO_MANY_REQUESTS;
        let error = format!("at most {MAX_SOCKETS_PER_CLIENT} open WebSockets per client");
        let body = serde_json::json!({ "error": error, "status": status.as_u16() });
        (status, Json(body)).into_response()
    }
}

/// Count a new socket against its client.
pub fn admit_socket(quota: Option<&ClientQuota>) -> Result<Option<SocketPermit>, TooManySockets> {
    match quota {
        Some(quota) => quota
            .open_socket(MAX_SOCKETS_PER_CLIENT)
            .map(Some)
            .ok_or(TooManySockets),
        None => Ok(None),
    }
}

/// Most entries a batch list may hold: symbols in a batch request or stream
/// subscription, and alert rules on one connection.
pub const MAX_BATCH: usize = 100;

/// GraphQL complexity each symbol a field fetches adds to its query, so one
/// request holds about one full batch however many aliases it uses.
pub const SYMBOL_COMPLEXITY: usize = 10;

/// The error a list over [`MAX_BATCH`] gets on every surface.
pub fn batch_too_large() -> String {
    format!("a request may name at most {MAX_BATCH} entries")
}

/// GraphQL argument validator enforcing [`MAX_BATCH`].
pub struct MaxBatch;

impl<T: InputType> CustomValidator<Vec<T>> for MaxBatch {
    fn check(&self, value: &Vec<T>) -> Result<(), InputValueError<Vec<T>>> {
        if value.len() > MAX_BATCH {
            return Err(InputValueError::custom(batch_too_large()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_silent_client_is_dropped_after_the_idle_timeout() {
        let mut silent = futures_util::stream::pending::<Result<Message, axum::Error>>();
        let started = Instant::now();
        assert!(next_message(&mut silent).await.is_none());
        assert_eq!(started.elapsed(), WS_IDLE_TIMEOUT);
    }
}
