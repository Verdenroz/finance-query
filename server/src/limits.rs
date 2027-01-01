//! Caps on client input shared by every surface the server exposes.

use std::time::Duration;

use async_graphql::{CustomValidator, InputType, InputValueError};
use axum::{
    Json,
    extract::{
        WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use futures_util::{Stream, StreamExt};
use prometheus::Gauge;
use tokio::time::{Instant, Interval};

use crate::rate_limit::{ClientQuota, SocketPermit};

/// Largest WebSocket message, and frame, a server socket accepts.
pub const MAX_WS_MESSAGE: usize = 64 * 1024;

/// Cap a socket's incoming messages and frames at [`MAX_WS_MESSAGE`].
pub fn limit_messages(ws: WebSocketUpgrade) -> WebSocketUpgrade {
    ws.max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
}

/// Upgrade `ws` under [`limit_messages`] and run `handle` on the socket,
/// counted in `connections` while it is open. A failed upgrade counts nothing.
pub fn upgrade_counted<F, Fut>(ws: WebSocketUpgrade, connections: Gauge, handle: F) -> Response
where
    F: FnOnce(WebSocket) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    limit_messages(ws).on_upgrade(move |socket| async move {
        let _open = OpenSocket::count(connections);
        handle(socket).await;
    })
}

/// One socket in a connection gauge, released on drop.
struct OpenSocket(Gauge);

impl OpenSocket {
    fn count(connections: Gauge) -> Self {
        connections.inc();
        Self(connections)
    }
}

impl Drop for OpenSocket {
    fn drop(&mut self) {
        self.0.dec();
    }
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

/// Most feed sources one `/v2/feeds/stream` socket may hold. Each `formType`
/// of `sec-filings` is its own source, polled against sec.gov.
pub const MAX_FEED_SOURCES: usize = 32;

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

/// GraphQL complexity each upstream fetch a root field makes adds to its query
/// (one per symbol for batch fields), so one request holds about one full batch
/// however many aliases it uses.
pub const SYMBOL_COMPLEXITY: usize = 10;

/// Complexity limit of one GraphQL request.
pub const MAX_COMPLEXITY: usize = 2000;

/// Coins one request may fetch TVL history for: as many upstream fetches as the
/// complexity limit allows a root field.
pub const COIN_HISTORY_BUDGET: usize = MAX_COMPLEXITY / SYMBOL_COMPLEXITY;

/// The error a list over [`MAX_BATCH`] gets on every surface.
pub fn batch_too_large() -> String {
    format!("a request may name at most {MAX_BATCH} entries")
}

/// The error a symbol list holding only blanks gets on every streaming surface.
pub const NO_SYMBOLS: &str = "at least one symbol is required";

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

/// Longest free-text argument (a search query, a coin ID, a date) a request
/// may pass; each distinct value is its own cache entry.
pub const MAX_ARG_LENGTH: usize = 128;

/// Longest EDGAR full-text query, room for a boolean query over several
/// quoted phrases.
pub const MAX_FULL_TEXT_QUERY: usize = 512;

/// GraphQL argument validator enforcing [`MAX_ARG_LENGTH`].
pub struct MaxLength;

impl CustomValidator<String> for MaxLength {
    fn check(&self, value: &String) -> Result<(), InputValueError<String>> {
        MaxChars(MAX_ARG_LENGTH).check(value)
    }
}

/// GraphQL argument validator capping a string at this many characters.
pub struct MaxChars(pub usize);

impl CustomValidator<String> for MaxChars {
    fn check(&self, value: &String) -> Result<(), InputValueError<String>> {
        if value.chars().count() > self.0 {
            return Err(InputValueError::custom(format!(
                "must be at most {} characters",
                self.0
            )));
        }
        Ok(())
    }
}

/// Most results a Yahoo search or lookup may ask for.
pub const MAX_SEARCH_RESULTS: u32 = 100;

/// Most coins, matches or articles one crypto or news request may ask for:
/// CoinGecko's page size, and the GDELT article cap.
pub const MAX_CRYPTO_RESULTS: u32 = 250;

/// Most auctions one Treasury request returns.
pub const MAX_TREASURY_AUCTIONS: u32 = 1_000;

/// Most press releases one request may ask for; each EDGAR release costs two
/// SEC requests (the 8-K index and its exhibit).
pub const MAX_PRESS_RELEASES: u32 = 50;

/// GraphQL argument validator capping a count at the value it holds.
pub struct AtMost(pub u32);

impl CustomValidator<u32> for AtMost {
    fn check(&self, value: &u32) -> Result<(), InputValueError<u32>> {
        if *value > self.0 {
            return Err(InputValueError::custom(format!(
                "must be at most {}",
                self.0
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_upgrade_counts_no_connection() {
        use axum::extract::FromRequest;
        let mut request = axum::http::Request::builder()
            .uri("/")
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(axum::body::Body::empty())
            .unwrap();
        let never_upgrades = hyper::upgrade::on(axum::http::Request::new(()));
        request.extensions_mut().insert(never_upgrades);
        let ws = WebSocketUpgrade::from_request(request, &()).await.unwrap();
        let connections = Gauge::new("connections", "test").unwrap();

        let response = upgrade_counted(ws, connections.clone(), |_| async {});
        tokio::task::yield_now().await;

        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        assert_eq!(connections.get(), 0.0);
    }

    #[test]
    fn free_text_is_capped_in_characters() {
        let at_cap = "\u{e9}".repeat(MAX_ARG_LENGTH);
        assert!(MaxLength.check(&at_cap).is_ok());
        assert!(MaxLength.check(&format!("{at_cap}x")).is_err());
    }

    #[test]
    fn counts_are_capped_at_the_bound() {
        assert!(AtMost(250).check(&250).is_ok());
        assert!(AtMost(250).check(&251).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_client_is_dropped_after_the_idle_timeout() {
        let mut silent = futures_util::stream::pending::<Result<Message, axum::Error>>();
        let started = Instant::now();
        assert!(next_message(&mut silent).await.is_none());
        assert_eq!(started.elapsed(), WS_IDLE_TIMEOUT);
    }
}
