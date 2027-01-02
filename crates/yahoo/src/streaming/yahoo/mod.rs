//! Yahoo Finance WebSocket streaming source.
//!
//! Connects to Yahoo's real-time WebSocket, manages subscriptions with a
//! periodic heartbeat refresh, and decodes the base64 protobuf payloads into
//! [`PriceUpdate`]s. Implements [`StreamSource`] so it plugs into the generic
//! reconnect/stream machinery.

use std::borrow::Cow;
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
    Ready, StreamCommand, StreamSource, apply_command, keyed,
};
use finance_query_base::support::streaming::update::PriceUpdate;
use pricing::{PricingData, PricingDecodeError};

use crate::adapters::yahoo::common::yahoo_symbol;
use finance_query_types::ticker_key;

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

    /// Keyed by [`ticker_key`], so `aapl` and `AAPL` share one entry while a
    /// preferred share such as `TpC` stays apart from `TPC`.
    fn subscription_key(&self, symbol: &str) -> String {
        ticker_key(symbol.trim()).into_owned()
    }

    async fn run_session(
        &self,
        subscriptions: &Arc<RwLock<HashSet<String>>>,
        broadcast_tx: &broadcast::Sender<PriceUpdate>,
        command_rx: &mut mpsc::Receiver<StreamCommand>,
        ready: &mut Ready,
    ) -> Result<()> {
        connect_and_stream(YAHOO_WS_URL, subscriptions, broadcast_tx, command_rx, ready).await
    }
}

/// Connect to Yahoo WebSocket and stream data until close/disconnect.
async fn connect_and_stream(
    url: &str,
    subscriptions: &Arc<RwLock<HashSet<String>>>,
    broadcast_tx: &broadcast::Sender<PriceUpdate>,
    command_rx: &mut mpsc::Receiver<StreamCommand>,
    ready: &mut Ready,
) -> Result<()> {
    use futures::StreamExt;

    info!(target: log_target!(), "Connecting to Yahoo Finance WebSocket...");

    let (ws_stream, _) = ws_tls::connect(url).await.map_err(|e| {
        if ws_tls::is_permanent(&e) {
            ready.permanent();
        }
        FinanceError::stream(StreamErrorKind::Connect, e.to_string())
    })?;

    info!(target: log_target!(), "Connected to Yahoo Finance WebSocket");
    ready.signal();

    let (mut write, mut read) = ws_stream.split();

    // Send initial subscriptions
    {
        let subs = subscriptions.read().await;
        if !subs.is_empty() {
            let symbols = wire_symbols(subs.iter());
            let msg = serde_json::json!({ "subscribe": symbols });
            write
                .send(Message::Text(msg.to_string().into()))
                .await
                .map_err(|e| FinanceError::stream(StreamErrorKind::Protocol, e.to_string()))?;
            info!(target: log_target!(), "Subscribed to {} symbols", symbols.len());
        }
    }

    // Heartbeat task - sends subscription refresh every 15 seconds
    let heartbeat_subs = Arc::clone(subscriptions);
    let (heartbeat_tx, mut heartbeat_rx) = mpsc::channel::<Message>(32);

    tokio::spawn(heartbeat(
        heartbeat_subs,
        heartbeat_tx,
        Duration::from_secs(HEARTBEAT_INTERVAL_SECS),
    ));

    loop {
        tokio::select! {
            // Handle incoming WebSocket messages
            msg = read.next() => {
                let Some(msg) = msg else {
                    return Err(FinanceError::stream(StreamErrorKind::Closed, "WebSocket stream ended"));
                };
                match msg {
                    Ok(Message::Text(text)) => {
                        let subs = subscriptions.read().await;
                        if let Err(e) = handle_text_message(&text, broadcast_tx, &subs) {
                            warn!(target: log_target!(), "Failed to handle message: {}", e);
                        }
                    }
                    Ok(Message::Binary(data)) => {
                        debug!(target: log_target!(), "Received binary message: {} bytes", data.len());
                    }
                    Ok(Message::Close(frame)) => {
                        info!(target: log_target!(), "Received close frame");
                        let context = frame
                            .map(|f| f.reason.to_string())
                            .filter(|reason| !reason.is_empty())
                            .unwrap_or_else(|| "server closed the stream".to_string());
                        return Err(FinanceError::stream(StreamErrorKind::Closed, context));
                    }
                    Ok(Message::Ping(data)) => {
                        let _ = write.send(Message::Pong(data)).await;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        error!(target: log_target!(), "WebSocket read error: {}", e);
                        return Err(FinanceError::stream(StreamErrorKind::Protocol, e.to_string()));
                    }
                }
            }

            // Handle heartbeat messages
            Some(msg) = heartbeat_rx.recv() => {
                if let Err(e) = write.send(msg).await {
                    error!(target: log_target!(), "Failed to send heartbeat: {}", e);
                    return Err(FinanceError::stream(StreamErrorKind::Protocol, e.to_string()));
                }
            }

            // Handle commands (subscribe/unsubscribe)
            cmd = command_rx.recv() => {
                let Some(cmd) = cmd else {
                    let _ = write.send(Message::Close(None)).await;
                    return Ok(());
                };
                let cmd = keyed(&YahooStreamSource, cmd);
                let Some(changed) = apply_command(&cmd, subscriptions).await else {
                    info!(target: log_target!(), "Received close command");
                    let _ = write.send(Message::Close(None)).await;
                    return Ok(());
                };
                if changed.is_empty() {
                    continue;
                }
                let changed = wire_symbols(changed.iter());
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

/// Sends the subscription set every `period` until the receiver is dropped,
/// including while the set is empty.
async fn heartbeat(
    subscriptions: Arc<RwLock<HashSet<String>>>,
    tx: mpsc::Sender<Message>,
    period: Duration,
) {
    let mut interval = interval(period);
    loop {
        tokio::select! {
            _ = interval.tick() => {}
            _ = tx.closed() => return,
        }
        let subs = subscriptions.read().await;
        if !subs.is_empty() {
            let symbols = wire_symbols(subs.iter());
            let msg = serde_json::json!({ "subscribe": symbols });
            if tx
                .send(Message::Text(msg.to_string().into()))
                .await
                .is_err()
            {
                return;
            }
            debug!(target: log_target!(), "Heartbeat subscription sent for {} symbols", symbols.len());
        }
    }
}

/// Subscribed symbols as Yahoo spells them ([`yahoo_symbol`]).
fn wire_symbols<'a>(symbols: impl Iterator<Item = &'a String>) -> Vec<Cow<'a, str>> {
    symbols.map(|symbol| yahoo_symbol(symbol)).collect()
}

/// Handle incoming text message from Yahoo WebSocket, labelling each update
/// with the subscribed spelling of its symbol.
pub(crate) fn handle_text_message(
    text: &str,
    broadcast_tx: &broadcast::Sender<PriceUpdate>,
    subscriptions: &HashSet<String>,
) -> std::result::Result<(), PricingDecodeError> {
    // Yahoo sends JSON with base64-encoded protobuf in "message" field
    let json: serde_json::Value =
        serde_json::from_str(text).map_err(|e| PricingDecodeError::Base64(e.to_string()))?;

    if let Some(encoded) = json.get("message").and_then(|v| v.as_str()) {
        let pricing_data = PricingData::from_base64(encoded)?;
        let mut price_update: PriceUpdate = pricing_data.into();
        // Only a preferred share's Yahoo spelling (`T-PC`) carries `-P`.
        if price_update.symbol.contains("-P")
            && !subscriptions.contains(&price_update.symbol)
            && let Some(requested) = subscriptions
                .iter()
                .find(|symbol| yahoo_symbol(symbol) == price_update.symbol)
        {
            price_update.symbol = requested.clone();
        }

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

        handle_text_message(&frame(&encoded), &tx, &HashSet::new()).unwrap();

        let update = rx.recv().await.unwrap();
        assert_eq!(update.symbol, "NVDA");
        assert_eq!(update.quote_type, QuoteType::Equity);
    }

    #[tokio::test(start_paused = true)]
    async fn heartbeat_exits_when_receiver_drops_with_empty_subscriptions() {
        let (tx, rx) = mpsc::channel(1);
        let task = tokio::spawn(heartbeat(
            Arc::new(RwLock::new(HashSet::new())),
            tx,
            Duration::from_secs(15),
        ));
        tokio::task::yield_now().await;
        drop(rx);

        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap();
    }

    #[test]
    fn handle_text_message_rejects_malformed_base64() {
        let (tx, _rx) = broadcast::channel(4);
        let err = handle_text_message(&frame("%%%"), &tx, &HashSet::new()).unwrap_err();
        assert!(matches!(err, PricingDecodeError::Base64(_)));
    }

    #[test]
    fn handle_text_message_rejects_invalid_protobuf() {
        let (tx, _rx) = broadcast::channel(4);
        let err = handle_text_message(&frame("Cv8B"), &tx, &HashSet::new()).unwrap_err();
        assert!(matches!(err, PricingDecodeError::Protobuf(_)));
    }

    #[test]
    fn handle_text_message_rejects_non_json() {
        let (tx, _rx) = broadcast::channel(4);
        assert!(handle_text_message("not json", &tx, &HashSet::new()).is_err());
    }

    mod reconnect {
        use super::*;
        use finance_query_base::support::streaming::handle::SourceStream;
        use finance_query_base::support::streaming::source::ReconnectConfig;
        use futures::StreamExt;
        use tokio::net::{TcpListener, TcpStream};
        use tokio_tungstenite::WebSocketStream;
        use tokio_tungstenite::tungstenite::protocol::CloseFrame;
        use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

        struct LocalSource(String);

        #[async_trait::async_trait]
        impl StreamSource<PriceUpdate> for LocalSource {
            fn id(&self) -> &'static str {
                "local"
            }

            fn subscription_key(&self, symbol: &str) -> String {
                YahooStreamSource.subscription_key(symbol)
            }

            async fn run_session(
                &self,
                subscriptions: &Arc<RwLock<HashSet<String>>>,
                broadcast_tx: &broadcast::Sender<PriceUpdate>,
                command_rx: &mut mpsc::Receiver<StreamCommand>,
                ready: &mut Ready,
            ) -> Result<()> {
                connect_and_stream(&self.0, subscriptions, broadcast_tx, command_rx, ready).await
            }
        }

        async fn listen() -> (TcpListener, String) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", listener.local_addr().unwrap());
            (listener, url)
        }

        async fn accept(listener: &TcpListener) -> WebSocketStream<TcpStream> {
            let (tcp, _) = listener.accept().await.unwrap();
            tokio_tungstenite::accept_async(tcp).await.unwrap()
        }

        /// Read the client's subscribe message, then close the socket from
        /// the server side.
        async fn close_after_subscribe(ws: &mut WebSocketStream<TcpStream>) {
            ws.next().await;
            ws.send(Message::Close(Some(CloseFrame {
                code: CloseCode::Away,
                reason: "idle".into(),
            })))
            .await
            .unwrap();
        }

        fn tick(symbol: &str) -> Message {
            let data = PricingData {
                id: symbol.into(),
                price: 101.5,
                quote_type: 8,
                ..Default::default()
            };
            let encoded = base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                prost::Message::encode_to_vec(&data),
            );
            Message::Text(frame(&encoded).into())
        }

        async fn start(url: String, max_attempts: u32) -> SourceStream<PriceUpdate> {
            SourceStream::start(
                Arc::new(LocalSource(url)),
                vec!["AAPL".to_string()],
                ReconnectConfig::new(Duration::from_millis(10)).max_attempts(Some(max_attempts)),
                16,
            )
            .await
            .unwrap()
        }

        #[tokio::test]
        async fn a_server_close_frame_reconnects_and_resubscribes() {
            let (listener, url) = listen().await;
            let server = tokio::spawn(async move {
                close_after_subscribe(&mut accept(&listener).await).await;
                let mut second = accept(&listener).await;
                let Some(Ok(Message::Text(subscribe))) = second.next().await else {
                    panic!("no subscribe after reconnect");
                };
                second.send(tick("AAPL")).await.unwrap();
                while second.next().await.is_some() {}
                subscribe.to_string()
            });

            let mut stream = start(url, 3).await;
            let update = tokio::time::timeout(Duration::from_secs(5), stream.next())
                .await
                .expect("timed out waiting for a tick")
                .expect("stream ended")
                .expect("stream yielded an error");
            assert_eq!(update.symbol, "AAPL");

            stream.close().await;
            let rest: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
                .await
                .expect("stream did not end");
            assert!(rest.iter().all(Result::is_ok), "{rest:?}");
            assert!(server.await.unwrap().contains("AAPL"));
        }

        async fn next_text(ws: &mut WebSocketStream<TcpStream>) -> serde_json::Value {
            let message = tokio::time::timeout(Duration::from_secs(5), ws.next())
                .await
                .expect("no frame from the client")
                .unwrap()
                .unwrap();
            serde_json::from_str(message.to_text().unwrap()).unwrap()
        }

        #[tokio::test]
        async fn symbols_differing_in_case_share_one_subscription() {
            let (listener, url) = listen().await;
            let server = tokio::spawn(async move {
                let mut ws = accept(&listener).await;
                let initial = next_text(&mut ws).await;
                let removed = next_text(&mut ws).await;
                (initial, removed)
            });

            let stream = SourceStream::start(
                Arc::new(LocalSource(url)),
                vec![" aapl".to_string()],
                ReconnectConfig::new(Duration::from_millis(10)),
                16,
            )
            .await
            .unwrap();
            stream.remove(["AAPL"]).await;
            let (initial, removed) = server.await.unwrap();
            stream.close().await;

            assert_eq!(initial, serde_json::json!({ "subscribe": ["AAPL"] }));
            assert_eq!(removed, serde_json::json!({ "unsubscribe": ["AAPL"] }));
        }

        #[tokio::test]
        async fn a_preferred_share_streams_under_yahoos_spelling_and_the_callers_label() {
            let (listener, url) = listen().await;
            let server = tokio::spawn(async move {
                let mut ws = accept(&listener).await;
                let Some(Ok(Message::Text(subscribe))) = ws.next().await else {
                    panic!("no subscribe");
                };
                ws.send(tick("T-PC")).await.unwrap();
                ws.send(tick("TPC")).await.unwrap();
                while ws.next().await.is_some() {}
                subscribe.to_string()
            });
            let mut stream = SourceStream::start(
                Arc::new(LocalSource(url)),
                vec!["TpC".to_string(), "TPC".to_string()],
                ReconnectConfig::new(Duration::from_millis(10)).max_attempts(Some(1)),
                16,
            )
            .await
            .unwrap();

            let mut symbols = Vec::new();
            for _ in 0..2 {
                let update = tokio::time::timeout(Duration::from_secs(5), stream.next())
                    .await
                    .expect("timed out waiting for a tick")
                    .expect("stream ended")
                    .expect("stream yielded an error");
                symbols.push(update.symbol);
            }
            stream.close().await;

            assert_eq!(symbols, ["TpC", "TPC"]);
            let subscribe: serde_json::Value =
                serde_json::from_str(&server.await.unwrap()).unwrap();
            let mut sent: Vec<&str> = subscribe["subscribe"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect();
            sent.sort_unstable();
            assert_eq!(sent, ["T-PC", "TPC"]);
        }

        #[tokio::test]
        async fn refused_reconnects_end_the_stream_with_a_connect_error() {
            let (listener, url) = listen().await;
            let server = tokio::spawn(async move {
                let mut first = accept(&listener).await;
                drop(listener);
                close_after_subscribe(&mut first).await;
            });

            let stream = start(url, 2).await;
            let items: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
                .await
                .expect("stream did not end");
            server.await.unwrap();

            assert_eq!(items.len(), 1, "{items:?}");
            assert!(matches!(
                &items[0],
                Err(FinanceError::Stream { kind: StreamErrorKind::Connect, context, .. })
                    if context.starts_with("gave up after 2 reconnect attempts")
            ));
        }
    }
}
