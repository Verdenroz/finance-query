//! Yahoo Finance WebSocket streaming source.
//!
//! Connects to Yahoo's real-time WebSocket, manages subscriptions with a
//! periodic heartbeat refresh, and decodes the base64 protobuf payloads into
//! [`PriceUpdate`]s. Implements [`StreamSource`] so it plugs into the generic
//! reconnect/stream machinery.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use futures::SinkExt;
use tokio::sync::{RwLock, broadcast, mpsc};
use tokio::time::interval;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, error, info, warn};

use finance_query_base::support::common::ws_tls;

use finance_query_base::error::{FinanceError, Result, StreamErrorKind};
use finance_query_base::support::streaming::source::{
    Ready, StreamCommand, StreamSource, apply_command,
};
use finance_query_base::support::streaming::update::PriceUpdate;
use pricing::{PricingData, PricingDecodeError};

pub(crate) mod pricing;

/// Yahoo Finance WebSocket URL.
const YAHOO_WS_URL: &str = "wss://streamer.finance.yahoo.com/?version=2";

/// Heartbeat interval for subscription refresh.
const HEARTBEAT_INTERVAL_SECS: u64 = 15;

/// Real-time price source backed by Yahoo Finance's WebSocket.
pub struct YahooStreamSource;

#[async_trait::async_trait]
impl StreamSource<PriceUpdate> for YahooStreamSource {
    fn id(&self) -> &'static str {
        "yahoo"
    }

    async fn run_session(
        &self,
        subscriptions: &Arc<RwLock<HashSet<String>>>,
        broadcast_tx: &broadcast::Sender<PriceUpdate>,
        command_rx: &mut mpsc::Receiver<StreamCommand>,
        ready: &mut Ready,
    ) -> Result<()> {
        connect_and_stream(subscriptions, broadcast_tx, command_rx, ready).await
    }
}

/// Connect to Yahoo WebSocket and stream data until close/disconnect.
async fn connect_and_stream(
    subscriptions: &Arc<RwLock<HashSet<String>>>,
    broadcast_tx: &broadcast::Sender<PriceUpdate>,
    command_rx: &mut mpsc::Receiver<StreamCommand>,
    ready: &mut Ready,
) -> Result<()> {
    use futures::StreamExt;

    info!(target: log_target!(), "Connecting to Yahoo Finance WebSocket...");

    let (ws_stream, _) = ws_tls::connect(YAHOO_WS_URL).await.map_err(|e| {
        if ws_tls::is_permanent(&e) {
            ready.permanent();
        }
        FinanceError::Stream {
            kind: StreamErrorKind::Connect,
            context: e.to_string(),
        }
    })?;

    info!(target: log_target!(), "Connected to Yahoo Finance WebSocket");
    ready.signal();

    let (mut write, mut read) = ws_stream.split();

    // Send initial subscriptions
    {
        let subs = subscriptions.read().await;
        if !subs.is_empty() {
            let symbols: Vec<&str> = subs.iter().map(|s| s.as_str()).collect();
            let msg = serde_json::json!({ "subscribe": symbols });
            write
                .send(Message::Text(msg.to_string().into()))
                .await
                .map_err(|e| FinanceError::Stream {
                    kind: StreamErrorKind::Protocol,
                    context: e.to_string(),
                })?;
            info!(target: log_target!(), "Subscribed to {} symbols", symbols.len());
        }
    }

    // Heartbeat task - sends subscription refresh every 15 seconds
    let heartbeat_subs = Arc::clone(subscriptions);
    let (heartbeat_tx, mut heartbeat_rx) = mpsc::channel::<Message>(32);

    tokio::spawn(async move {
        let mut interval = interval(Duration::from_secs(HEARTBEAT_INTERVAL_SECS));
        loop {
            interval.tick().await;
            let subs = heartbeat_subs.read().await;
            if !subs.is_empty() {
                let symbols: Vec<&str> = subs.iter().map(|s| s.as_str()).collect();
                let msg = serde_json::json!({ "subscribe": symbols });
                if heartbeat_tx
                    .send(Message::Text(msg.to_string().into()))
                    .await
                    .is_err()
                {
                    break;
                }
                debug!(target: log_target!(), "Heartbeat subscription sent for {} symbols", symbols.len());
            }
        }
    });

    loop {
        tokio::select! {
            // Handle incoming WebSocket messages
            msg = read.next() => {
                let Some(msg) = msg else {
                    return Err(FinanceError::Stream { kind: StreamErrorKind::Closed, context: "WebSocket stream ended".to_string() });
                };
                match msg {
                    Ok(Message::Text(text)) => {
                        if let Err(e) = handle_text_message(&text, broadcast_tx) {
                            warn!(target: log_target!(), "Failed to handle message: {}", e);
                        }
                    }
                    Ok(Message::Binary(data)) => {
                        debug!(target: log_target!(), "Received binary message: {} bytes", data.len());
                    }
                    Ok(Message::Close(frame)) => {
                        info!(target: log_target!(), "Received close frame");
                        ready.permanent();
                        let context = frame
                            .map(|f| f.reason.to_string())
                            .filter(|reason| !reason.is_empty())
                            .unwrap_or_else(|| "server closed the stream".to_string());
                        return Err(FinanceError::Stream { kind: StreamErrorKind::Closed, context });
                    }
                    Ok(Message::Ping(data)) => {
                        let _ = write.send(Message::Pong(data)).await;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        error!(target: log_target!(), "WebSocket read error: {}", e);
                        return Err(FinanceError::Stream { kind: StreamErrorKind::Protocol, context: e.to_string() });
                    }
                }
            }

            // Handle heartbeat messages
            Some(msg) = heartbeat_rx.recv() => {
                if let Err(e) = write.send(msg).await {
                    error!(target: log_target!(), "Failed to send heartbeat: {}", e);
                    return Err(FinanceError::Stream { kind: StreamErrorKind::Protocol, context: e.to_string() });
                }
            }

            // Handle commands (subscribe/unsubscribe)
            cmd = command_rx.recv() => {
                let Some(cmd) = cmd else {
                    let _ = write.send(Message::Close(None)).await;
                    return Ok(());
                };
                let Some(changed) = apply_command(&cmd, subscriptions).await else {
                    info!(target: log_target!(), "Received close command");
                    let _ = write.send(Message::Close(None)).await;
                    return Ok(());
                };
                if changed.is_empty() {
                    continue;
                }
                let msg = match cmd {
                    StreamCommand::Subscribe(_) => serde_json::json!({ "subscribe": changed }),
                    _ => serde_json::json!({ "unsubscribe": changed }),
                };
                let _ = write.send(Message::Text(msg.to_string().into())).await;
                info!(target: log_target!(), "Subscription change applied: {:?}", changed);
            }
        }
    }
}

/// Handle incoming text message from Yahoo WebSocket.
pub(crate) fn handle_text_message(
    text: &str,
    broadcast_tx: &broadcast::Sender<PriceUpdate>,
) -> std::result::Result<(), PricingDecodeError> {
    // Yahoo sends JSON with base64-encoded protobuf in "message" field
    let json: serde_json::Value =
        serde_json::from_str(text).map_err(|e| PricingDecodeError::Base64(e.to_string()))?;

    if let Some(encoded) = json.get("message").and_then(|v| v.as_str()) {
        let pricing_data = PricingData::from_base64(encoded)?;
        let price_update: PriceUpdate = pricing_data.into();

        // Broadcast to all receivers
        if broadcast_tx.receiver_count() > 0 {
            let _ = broadcast_tx.send(price_update);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::streaming::update::QuoteType;

    fn frame(message: &str) -> String {
        serde_json::json!({ "type": "pricing", "message": message }).to_string()
    }

    #[tokio::test]
    async fn handle_text_message_broadcasts_decoded_update() {
        let (tx, mut rx) = broadcast::channel(4);
        let data = PricingData {
            id: "NVDA".into(),
            price: 120.5,
            quote_type: 8,
            ..Default::default()
        };
        let encoded = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            prost::Message::encode_to_vec(&data),
        );

        handle_text_message(&frame(&encoded), &tx).unwrap();

        let update = rx.recv().await.unwrap();
        assert_eq!(update.symbol, "NVDA");
        assert_eq!(update.quote_type, QuoteType::Equity);
    }

    #[test]
    fn handle_text_message_rejects_malformed_base64() {
        let (tx, _rx) = broadcast::channel(4);
        let err = handle_text_message(&frame("%%%"), &tx).unwrap_err();
        assert!(matches!(err, PricingDecodeError::Base64(_)));
    }

    #[test]
    fn handle_text_message_rejects_invalid_protobuf() {
        let (tx, _rx) = broadcast::channel(4);
        let err = handle_text_message(&frame("Cv8B"), &tx).unwrap_err();
        assert!(matches!(err, PricingDecodeError::Protobuf(_)));
    }

    #[test]
    fn handle_text_message_rejects_non_json() {
        let (tx, _rx) = broadcast::channel(4);
        assert!(handle_text_message("not json", &tx).is_err());
    }
}
