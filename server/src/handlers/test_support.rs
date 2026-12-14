//! Shared state and a live client socket for exercising the handlers.

use std::sync::Arc;
use std::time::Duration;

use axum::{Extension, Router};
use finance_query::Providers;
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

pub(crate) type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// App state over an empty provider set, so nothing reaches the network.
pub(crate) async fn empty_state() -> AppState {
    AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    }
}

/// Serve `router` with [`empty_state`] and open a socket on `path`.
pub(crate) async fn connect(router: Router, path: &str) -> Socket {
    let state = empty_state().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router.layer(Extension(state));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (socket, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{path}"))
        .await
        .unwrap();
    socket
}

/// Send `text` and return the next text reply, or `None` once the socket ends.
pub(crate) async fn round_trip(socket: &mut Socket, text: String) -> Option<String> {
    socket.send(Message::text(text)).await.unwrap();
    let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("server answers")?;
    match message {
        Ok(Message::Text(text)) => Some(text.to_string()),
        _ => None,
    }
}

/// A JSON message just over the WebSocket message limit.
pub(crate) fn oversized_command() -> String {
    let pad = "x".repeat(finance_query_server::limits::MAX_WS_MESSAGE);
    format!(r#"{{"unsubscribe":["{pad}"]}}"#)
}
