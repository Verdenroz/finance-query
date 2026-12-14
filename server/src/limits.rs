//! Caps on client input shared by every surface the server exposes.

use axum::extract::WebSocketUpgrade;

/// Largest WebSocket message, and frame, a server socket accepts.
pub const MAX_WS_MESSAGE: usize = 64 * 1024;

/// Cap a socket's incoming messages and frames at [`MAX_WS_MESSAGE`].
pub fn limit_messages(ws: WebSocketUpgrade) -> WebSocketUpgrade {
    ws.max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
}
