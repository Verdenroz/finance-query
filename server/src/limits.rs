//! Caps on client input shared by every surface the server exposes.

use async_graphql::{CustomValidator, InputType, InputValueError};
use axum::extract::WebSocketUpgrade;

/// Largest WebSocket message, and frame, a server socket accepts.
pub const MAX_WS_MESSAGE: usize = 64 * 1024;

/// Cap a socket's incoming messages and frames at [`MAX_WS_MESSAGE`].
pub fn limit_messages(ws: WebSocketUpgrade) -> WebSocketUpgrade {
    ws.max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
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
