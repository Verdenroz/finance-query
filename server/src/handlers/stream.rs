//! WebSocket /v2/stream: real-time price streaming.
//!
//! # Protocol
//!
//! Subscribe to symbols:
//! ```json
//! {"subscribe": ["AAPL", "NVDA", "TSLA"]}
//! ```
//!
//! Unsubscribe from symbols:
//! ```json
//! {"unsubscribe": ["AAPL"]}
//! ```
//!
//! Subscribe to threshold alerts instead of every tick:
//! ```json
//! {"alerts": [{"symbol": "AAPL", "condition": "crossesAbove", "value": 200.0}]}
//! ```
//! Conditions: `crossesAbove`, `crossesBelow`, `priceAbove`, `priceBelow`,
//! `percentChangeAbove`, `percentChangeBelow`, `volumeAbove`. Add
//! `"repeat": true` to re-fire whenever the condition becomes true again.
//! While a rule set is active the socket emits `AlertEvent` objects rather
//! than raw ticks; send `{"alerts": []}` to go back to raw ticks. A symbol
//! watched only by a rule is released once no rule names it.
//!
//! Errors (malformed commands, a command with none of `subscribe`,
//! `unsubscribe` or `alerts`, a symbol list holding only blanks) arrive as
//! `{"error": "..."}`; the connection stays open. When only one key of a
//! command holds blanks, the others still apply. A failure of the upstream
//! feed is sent the same way, and the server then closes the connection.
//!
//! Receive price updates:
//! ```json
//! {
//!   "id": "AAPL",
//!   "price": 178.52,
//!   "change": 2.34,
//!   "changePercent": 1.33,
//!   "time": 1703123456000,
//!   "exchange": "NMS",
//!   "marketHours": 2
//! }
//! ```

use axum::{
    extract::{
        Extension, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    response::{IntoResponse, Response},
};
use finance_query::streaming::{AlertEvaluator, AlertEvent, AlertRule};
use finance_query_server::limits::{self, MAX_BATCH, NO_SYMBOLS};
use finance_query_server::params::{StreamCommand, WsAlertRule};
use finance_query_server::rate_limit::{ClientQuota, charge_command};
use finance_query_server::{AppState, SharedTick, StreamHub, TickStream, metrics, stream_symbol};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use prometheus::Gauge;
use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

/// Outbound control-message channel depth.
const OUTBOUND_CAPACITY: usize = 32;

/// Turn wire rules into library rules, reporting the first bad condition.
fn parse_rules(rules: &[WsAlertRule]) -> Result<Vec<AlertRule>, String> {
    if rules.len() > MAX_BATCH {
        return Err(limits::batch_too_large());
    }
    rules.iter().map(WsAlertRule::parse).collect()
}

/// Parse a client command and charge it to the client's rate limit.
///
/// A `subscribe` or `alerts` naming only blanks is dropped, and the flag says
/// the client is owed [`NO_SYMBOLS`] for it.
fn parse_command(text: &str, quota: Option<&ClientQuota>) -> Result<(StreamCommand, bool), String> {
    let mut cmd: StreamCommand =
        serde_json::from_str(text).map_err(|e| format!("Invalid command: {e}"))?;
    let subscribe = cmd.subscribe.as_deref().unwrap_or_default();
    if subscribe.is_empty() && cmd.unsubscribe.is_none() && cmd.alerts.is_none() {
        return Err(
            "Command must include a non-empty 'subscribe', 'unsubscribe' or 'alerts'".to_string(),
        );
    }
    let blank_subscribe = cmd
        .subscribe
        .take_if(|s| !s.is_empty() && normalized(s.iter()).next().is_none())
        .is_some();
    let blank_alerts = cmd
        .alerts
        .take_if(|r| !r.is_empty() && normalized(r.iter().map(|r| &r.symbol)).next().is_none())
        .is_some();
    let refused = blank_subscribe || blank_alerts;
    if refused && cmd.subscribe.is_none() && cmd.unsubscribe.is_none() && cmd.alerts.is_none() {
        return Err(NO_SYMBOLS.to_string());
    }
    charge_command(quota)?;
    Ok((cmd, refused))
}

/// One `{"error": ...}` frame.
fn error_msg(e: impl Display) -> Message {
    Message::Text(
        serde_json::json!({ "error": e.to_string() })
            .to_string()
            .into(),
    )
}

/// `symbols` in the form the hub counts them under, blanks dropped.
fn normalized<'a>(symbols: impl Iterator<Item = &'a String>) -> impl Iterator<Item = String> {
    symbols.filter_map(|s| stream_symbol(s))
}

/// Per-connection state shared by this client's send and receive tasks.
///
/// The locks are `std`, not `tokio`: no guard is ever held across an `await`,
/// so an async lock would add waker bookkeeping to the per-tick delivery path
/// for nothing.
struct ClientState {
    /// Every symbol the connection receives: `true` when the client subscribed
    /// to it, `false` when only an alert rule names it.
    subscriptions: RwLock<HashMap<String, bool>>,
    evaluator: Mutex<Option<AlertEvaluator>>,
    /// Mirrors `evaluator.is_some()` so delivery skips the lock entirely for
    /// the common case of a client with no rules.
    has_rules: AtomicBool,
    /// Server-wide total of subscribed symbols, shared by every connection.
    symbols_gauge: Gauge,
}

impl ClientState {
    fn new(symbols: &[String], rules: Option<Vec<AlertRule>>, symbols_gauge: Gauge) -> Self {
        let alerted = rules.iter().flatten().map(|r| &r.symbol);
        let subscriptions: HashMap<String, bool> = normalized(alerted)
            .map(|s| (s, false))
            .chain(normalized(symbols.iter()).map(|s| (s, true)))
            .collect();
        symbols_gauge.add(subscriptions.len() as f64);
        Self {
            subscriptions: RwLock::new(subscriptions),
            has_rules: AtomicBool::new(rules.is_some()),
            evaluator: Mutex::new(rules.map(AlertEvaluator::new)),
            symbols_gauge,
        }
    }

    fn wants(&self, symbol: &str) -> bool {
        self.subscriptions
            .read()
            .expect("subscription lock poisoned")
            .contains_key(symbol)
    }

    fn len(&self) -> usize {
        self.subscriptions
            .read()
            .expect("subscription lock poisoned")
            .len()
    }

    fn snapshot(&self) -> Vec<String> {
        self.subscriptions
            .read()
            .expect("subscription lock poisoned")
            .keys()
            .cloned()
            .collect()
    }

    /// Subscribe `symbols`, returning only those not already held, or an
    /// error when the connection would hold more than [`MAX_BATCH`].
    fn add(&self, symbols: Vec<String>) -> Result<Vec<String>, String> {
        let mut subs = self
            .subscriptions
            .write()
            .expect("subscription lock poisoned");
        let mut named: Vec<String> = normalized(symbols.iter()).collect();
        named.sort();
        named.dedup();
        let (held, fresh): (Vec<String>, Vec<String>) =
            named.into_iter().partition(|s| subs.contains_key(s));
        if subs.len() + fresh.len() > MAX_BATCH {
            return Err(limits::batch_too_large());
        }
        subs.extend(held.into_iter().map(|s| (s, true)));
        subs.extend(fresh.iter().map(|s| (s.clone(), true)));
        self.symbols_gauge.add(fresh.len() as f64);
        Ok(fresh)
    }

    /// Hold the symbols of a rule set about to replace the current one,
    /// returning those not already held. The limit counts what will remain
    /// once [`set_rules`](Self::set_rules) releases the replaced ones.
    fn watch(&self, symbols: Vec<String>) -> Result<Vec<String>, String> {
        let mut subs = self
            .subscriptions
            .write()
            .expect("subscription lock poisoned");
        let watched: HashSet<String> = normalized(symbols.iter()).collect();
        let remaining = subs
            .iter()
            .filter(|(s, explicit)| **explicit || watched.contains(*s))
            .count();
        let fresh: Vec<String> = watched
            .into_iter()
            .filter(|s| !subs.contains_key(s))
            .collect();
        if remaining + fresh.len() > MAX_BATCH {
            return Err(limits::batch_too_large());
        }
        subs.extend(fresh.iter().map(|s| (s.clone(), false)));
        self.symbols_gauge.add(fresh.len() as f64);
        Ok(fresh)
    }

    /// Drop the client's subscription to `symbols`, returning those released.
    /// A symbol a rule names stays watched until the rule goes.
    fn remove(&self, symbols: Vec<String>) -> Vec<String> {
        let alerted: HashSet<String> = self
            .evaluator
            .lock()
            .expect("evaluator lock poisoned")
            .as_ref()
            .map(AlertEvaluator::symbols)
            .unwrap_or_default()
            .into_iter()
            .collect();
        let mut subs = self
            .subscriptions
            .write()
            .expect("subscription lock poisoned");
        let removed: Vec<String> = normalized(symbols.iter())
            .filter(|s| {
                if !alerted.contains(s) {
                    return subs.remove(s).is_some();
                }
                if let Some(explicit) = subs.get_mut(s) {
                    *explicit = false;
                }
                false
            })
            .collect();
        self.symbols_gauge.sub(removed.len() as f64);
        removed
    }

    /// Install a rule set; an empty one reverts the socket to raw ticks.
    /// Returns the symbols released because only the old rules named them.
    fn set_rules(&self, rules: Vec<AlertRule>) -> Vec<String> {
        let watched: HashSet<String> = normalized(rules.iter().map(|r| &r.symbol)).collect();
        let mut released = Vec::new();
        self.subscriptions
            .write()
            .expect("subscription lock poisoned")
            .retain(|symbol, explicit| {
                let keep = *explicit || watched.contains(symbol);
                if !keep {
                    released.push(symbol.clone());
                }
                keep
            });
        self.symbols_gauge.sub(released.len() as f64);
        let mut guard = self.evaluator.lock().expect("evaluator lock poisoned");
        *guard = (!rules.is_empty()).then(|| AlertEvaluator::new(rules));
        // Flagged under the lock, so a reader that sees `true` finds the rules.
        self.has_rules.store(guard.is_some(), Ordering::Release);
        released
    }

    /// Alerts this tick fired, or `None` when the client wants raw ticks.
    fn evaluate(&self, tick: &SharedTick) -> Option<Vec<AlertEvent>> {
        if !self.has_rules.load(Ordering::Acquire) {
            return None;
        }
        self.evaluator
            .lock()
            .expect("evaluator lock poisoned")
            .as_mut()
            .map(|e| e.evaluate(tick.update()))
    }
}

impl Drop for ClientState {
    fn drop(&mut self) {
        self.symbols_gauge.sub(self.len() as f64);
    }
}

/// RAII guard to decrement WebSocket connection count on drop
struct ConnectionGuard;

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        metrics::WEBSOCKET_CONNECTIONS.dec();
    }
}

/// WebSocket /v2/stream
pub(crate) async fn ws_stream_handler(
    Extension(state): Extension<AppState>,
    quota: Option<Extension<ClientQuota>>,
    ws: WebSocketUpgrade,
) -> Response {
    let quota = quota.map(|Extension(q)| q);
    let permit = match limits::admit_socket(quota.as_ref()) {
        Ok(permit) => permit,
        Err(refused) => return refused.into_response(),
    };
    // Track new WebSocket connection
    metrics::WEBSOCKET_CONNECTIONS.inc();
    limits::limit_messages(ws).on_upgrade(move |socket| async move {
        let _permit = permit;
        handle_stream_socket(state, quota, socket).await;
    })
}

/// Handle the WebSocket connection for streaming
async fn handle_stream_socket(state: AppState, quota: Option<ClientQuota>, mut socket: WebSocket) {
    let _guard = ConnectionGuard; // Ensures connection count is decremented on exit
    info!("New streaming WebSocket connection");

    let Some((symbols, initial_rules)) = wait_for_subscription(&mut socket, quota.as_ref()).await
    else {
        warn!("WebSocket closed before subscription");
        return;
    };
    metrics::WEBSOCKET_MESSAGES_RECEIVED.inc();
    let client = Arc::new(ClientState::new(
        &symbols,
        initial_rules,
        metrics::WEBSOCKET_SYMBOLS_SUBSCRIBED.clone(),
    ));
    let symbols = client.snapshot();
    info!("Starting stream for symbols: {:?}", symbols);

    let Some(hub_stream) = open_hub_stream(&state, &symbols, &mut socket).await else {
        return;
    };

    let (out_tx, out_rx) = mpsc::channel::<Message>(OUTBOUND_CAPACITY);
    let (sender, receiver) = socket.split();

    let send_task = tokio::spawn(run_send_task(
        sender,
        hub_stream,
        out_rx,
        Arc::clone(&client),
    ));
    let recv_task = tokio::spawn(run_recv_task(
        receiver,
        Arc::clone(&client),
        state.stream_hub.clone(),
        out_tx,
        quota,
    ));
    run_until_closed(send_task, recv_task).await;

    // Release this client's active subscriptions from the global hub.
    state
        .stream_hub
        .unsubscribe_symbols(&client.snapshot())
        .await;
    info!("WebSocket stream connection closed");
}

/// Wait until either half of a socket ends and stop the other. The receive half
/// stops between commands on its own: aborting it during a subscribe would
/// leave symbols listed that the hub never counted.
async fn run_until_closed(mut send_task: JoinHandle<()>, mut recv_task: JoinHandle<()>) {
    tokio::select! {
        _ = &mut send_task => {
            info!("Send task completed");
            let _ = recv_task.await;
        }
        _ = &mut recv_task => {
            info!("Receive task completed");
            send_task.abort();
        }
    }
}

/// Ref-counted subscribe plus a receiver on the shared hub, reporting failure
/// to the client rather than closing silently.
async fn open_hub_stream(
    state: &AppState,
    symbols: &[String],
    socket: &mut WebSocket,
) -> Option<TickStream> {
    if let Err(e) = state.stream_hub.subscribe_symbols(symbols).await {
        error!("Failed to create shared price stream: {}", e);
        let _ = socket.send(error_msg(e)).await;
        return None;
    }
    match state.stream_hub.resubscribe().await {
        Some(stream) => Some(stream),
        None => {
            state.stream_hub.unsubscribe_symbols(symbols).await;
            let _ = socket.send(error_msg("stream unavailable")).await;
            None
        }
    }
}

/// Forward filtered price updates and outbound control messages to the client.
async fn run_send_task(
    mut sender: SplitSink<WebSocket, Message>,
    mut hub_stream: TickStream,
    mut out_rx: mpsc::Receiver<Message>,
    client: Arc<ClientState>,
) {
    let mut ping = limits::ping_interval();
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if sender.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }

            msg = out_rx.recv() => {
                // Control channel closed.
                let Some(msg) = msg else { break };
                if sender.send(msg).await.is_err() {
                    break;
                }
            }

            maybe_tick = hub_stream.next() => {
                let tick = match maybe_tick {
                    Some(Ok(tick)) => tick,
                    Some(Err(e)) => {
                        error!("Price stream ended: {}", e);
                        let _ = sender.send(error_msg(e)).await;
                        let _ = sender.close().await;
                        break;
                    }
                    None => break,
                };
                if !client.wants(&tick.update().symbol) {
                    continue;
                }
                if !deliver(&mut sender, &client, &tick).await {
                    break;
                }
            }
        }
    }
}

/// Send one tick (or the alerts it fired); `false` once the socket is gone.
///
/// Raw ticks reuse the hub's shared JSON. Alert payloads are per-client by
/// nature, but rare enough that serializing them here costs nothing.
async fn deliver(
    sender: &mut SplitSink<WebSocket, Message>,
    client: &ClientState,
    tick: &SharedTick,
) -> bool {
    let payloads: Vec<Arc<str>> = match client.evaluate(tick) {
        Some(events) => events
            .iter()
            .map(|e| Arc::from(serde_json::to_string(e).unwrap_or_default()))
            .collect(),
        None => vec![tick.json()],
    };

    for payload in payloads {
        if sender
            .send(Message::Text(payload.as_ref().into()))
            .await
            .is_err()
        {
            return false;
        }
        metrics::WEBSOCKET_MESSAGES_SENT.inc();
    }
    true
}

/// Handle incoming subscribe/unsubscribe/alerts commands.
async fn run_recv_task(
    mut receiver: SplitStream<WebSocket>,
    client: Arc<ClientState>,
    hub: StreamHub,
    out_tx: mpsc::Sender<Message>,
    quota: Option<ClientQuota>,
) {
    loop {
        // A closed outbound channel means the send half is gone.
        let next = tokio::select! {
            next = limits::next_message(&mut receiver) => next,
            _ = out_tx.closed() => None,
        };
        let Some(msg) = next else { break };
        if matches!(msg, Message::Close(_)) {
            info!("WebSocket closed by client");
            break;
        }
        let Message::Text(text) = msg else {
            continue;
        };
        let (cmd, refused) = match parse_command(&text, quota.as_ref()) {
            Ok(parsed) => parsed,
            Err(message) => {
                let _ = out_tx.send(error_msg(message)).await;
                continue;
            }
        };
        metrics::WEBSOCKET_MESSAGES_RECEIVED.inc();
        info!("Received stream command: {:?}", cmd);

        if let Some(symbols) = cmd.subscribe {
            apply_subscribe(symbols, &client, &hub, &out_tx).await;
        }
        if let Some(rules) = cmd.alerts {
            apply_alerts(&rules, &client, &hub, &out_tx).await;
        }
        if let Some(symbols) = cmd.unsubscribe {
            apply_unsubscribe(symbols, &client, &hub).await;
        }
        if refused {
            let _ = out_tx.send(error_msg(NO_SYMBOLS)).await;
        }
    }
}

async fn apply_subscribe(
    symbols: Vec<String>,
    client: &ClientState,
    hub: &StreamHub,
    out_tx: &mpsc::Sender<Message>,
) {
    match client.add(symbols) {
        Ok(added) => {
            subscribe_upstream(added, client, hub, out_tx).await;
        }
        Err(message) => {
            let _ = out_tx.send(error_msg(message)).await;
        }
    }
}

/// Count newly held symbols on the hub; `false`, releasing them, when it fails.
async fn subscribe_upstream(
    added: Vec<String>,
    client: &ClientState,
    hub: &StreamHub,
    out_tx: &mpsc::Sender<Message>,
) -> bool {
    if added.is_empty() {
        return true;
    }
    if let Err(e) = hub.subscribe_symbols(&added).await {
        error!("Failed to subscribe symbols: {}", e);
        client.remove(added);
        let _ = out_tx.send(error_msg(e)).await;
        return false;
    }
    true
}

async fn apply_alerts(
    rules: &[WsAlertRule],
    client: &ClientState,
    hub: &StreamHub,
    out_tx: &mpsc::Sender<Message>,
) {
    let parsed = match parse_rules(rules) {
        Ok(parsed) => parsed,
        Err(message) => {
            let _ = out_tx.send(error_msg(message)).await;
            return;
        }
    };

    // Alert symbols need their own upstream subscription. A client may alert
    // on a symbol it never asked for ticks on.
    let symbols = parsed.iter().map(|r| r.symbol.clone()).collect();
    let fresh = match client.watch(symbols) {
        Ok(fresh) => fresh,
        Err(message) => {
            let _ = out_tx.send(error_msg(message)).await;
            return;
        }
    };
    if !subscribe_upstream(fresh, client, hub, out_tx).await {
        return;
    }
    let released = client.set_rules(parsed);
    hub.unsubscribe_symbols(&released).await;
}

async fn apply_unsubscribe(symbols: Vec<String>, client: &ClientState, hub: &StreamHub) {
    let removed = client.remove(symbols);
    if removed.is_empty() {
        return;
    }
    hub.unsubscribe_symbols(&removed).await;
}

/// Wait for the first message carrying symbols and/or alert rules.
///
/// Returns the `subscribe` symbols plus the parsed rules, if any. A rule's
/// symbol needs no listing in `subscribe`.
async fn wait_for_subscription(
    socket: &mut WebSocket,
    quota: Option<&ClientQuota>,
) -> Option<(Vec<String>, Option<Vec<AlertRule>>)> {
    while let Some(msg) = limits::next_message(socket).await {
        let Message::Text(text) = msg else {
            continue;
        };
        let (cmd, refused) = match parse_command(&text, quota) {
            Ok(parsed) => parsed,
            Err(message) => {
                let _ = socket.send(error_msg(message)).await;
                continue;
            }
        };

        if refused {
            let _ = socket.send(error_msg(NO_SYMBOLS)).await;
        }

        let rules = match cmd.alerts.as_deref().map(parse_rules) {
            Some(Ok(parsed)) if !parsed.is_empty() => Some(parsed),
            Some(Err(message)) => {
                let _ = socket.send(error_msg(message)).await;
                continue;
            }
            _ => None,
        };

        let subscribe = cmd.subscribe.unwrap_or_default();
        let alerted = rules.iter().flatten().map(|r| &r.symbol);
        let symbols: HashSet<String> = normalized(subscribe.iter().chain(alerted)).collect();

        if symbols.len() > MAX_BATCH {
            let _ = socket.send(error_msg(limits::batch_too_large())).await;
            continue;
        }
        if symbols.is_empty() {
            continue;
        }
        return Some((subscribe, rules));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::test_support;
    use finance_query::streaming::AlertCondition;
    use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;

    fn command(json: &str) -> StreamCommand {
        serde_json::from_str(json).expect("command should deserialize")
    }

    #[test]
    fn alert_commands_parse_into_library_rules() {
        let cmd = command(
            r#"{"alerts":[{"symbol":"AAPL","condition":"crossesAbove","value":200.0},
                          {"symbol":"NVDA","condition":"volumeAbove","value":1000,"repeat":true}]}"#,
        );
        let rules = parse_rules(&cmd.alerts.unwrap()).expect("rules should parse");

        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].condition, AlertCondition::CrossesAbove(200.0));
        assert!(!rules[0].repeat);
        assert_eq!(rules[1].condition, AlertCondition::VolumeAbove(1000.0));
        assert!(rules[1].repeat);
    }

    #[test]
    fn lowercase_and_padded_input_matches_uppercase_ticks() {
        let cmd = command(
            r#"{"subscribe":[" btc-usd "],"alerts":[{"symbol":"eth-usd ","condition":"crossesAbove","value":1.0}]}"#,
        );
        let rules = parse_rules(&cmd.alerts.unwrap()).expect("rules should parse");
        assert_eq!(rules[0].symbol, "ETH-USD");

        let client = ClientState::new(&cmd.subscribe.unwrap(), Some(rules), test_gauge());
        assert!(client.wants("BTC-USD"));
        assert_eq!(client.remove(vec![" btc-usd".into()]), ["BTC-USD"]);
        assert!(!client.wants("BTC-USD"));
    }

    #[test]
    fn an_unknown_condition_is_rejected_at_deserialization() {
        // `condition` is typed as `AlertConditionKind` directly, so an
        // unrecognized value is now a deserialize error, not something that
        // reaches `parse_rules`.
        let result: Result<StreamCommand, _> =
            serde_json::from_str(r#"{"alerts":[{"symbol":"AAPL","condition":"wat","value":1.0}]}"#);
        assert!(result.is_err(), "should reject unknown condition");
    }

    #[test]
    fn plain_subscribe_commands_carry_no_alerts() {
        let cmd = command(r#"{"subscribe":["AAPL"]}"#);
        assert!(cmd.alerts.is_none());
        assert_eq!(cmd.subscribe.unwrap(), vec!["AAPL"]);
    }

    #[test]
    fn alert_rules_drive_an_evaluator_end_to_end() {
        let cmd =
            command(r#"{"alerts":[{"symbol":"AAPL","condition":"crossesAbove","value":150}]}"#);
        let rules = parse_rules(&cmd.alerts.unwrap()).unwrap();
        let mut evaluator = AlertEvaluator::new(rules);

        let below = finance_query::init!(finance_query::streaming::PriceUpdate {
            symbol: "AAPL".into(),
            price: Some(149.0),
            ..Default::default()
        });
        let above = finance_query::init!(finance_query::streaming::PriceUpdate {
            symbol: "AAPL".into(),
            price: Some(151.0),
            ..Default::default()
        });

        assert!(evaluator.evaluate(&below).is_empty());
        assert_eq!(evaluator.evaluate(&above).len(), 1);
    }

    #[test]
    fn padded_and_plain_symbols_are_one_subscription() {
        let client = ClientState::new(&[" X".to_string()], None, test_gauge());
        assert!(
            client
                .add(vec!["X".to_string(), "X ".to_string()])
                .unwrap()
                .is_empty()
        );
        assert_eq!(client.snapshot(), ["X"]);
        assert_eq!(client.remove(vec![" X ".to_string()]), ["X"]);
        assert!(client.snapshot().is_empty());
    }

    #[test]
    fn a_connection_holds_at_most_the_batch_limit_of_symbols() {
        let client = ClientState::new(&[], None, test_gauge());
        let symbols = |range: std::ops::Range<usize>| range.map(|i| format!("S{i}")).collect();
        assert_eq!(client.add(symbols(0..MAX_BATCH)).unwrap().len(), MAX_BATCH);
        assert!(client.add(symbols(0..MAX_BATCH)).unwrap().is_empty());
        let err = client.add(symbols(MAX_BATCH..MAX_BATCH + 1)).unwrap_err();
        assert!(err.contains(&MAX_BATCH.to_string()), "{err}");
        assert_eq!(client.len(), MAX_BATCH);
    }

    #[test]
    fn the_symbols_gauge_totals_every_live_connection() {
        let gauge = test_gauge();
        let symbols = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let first = ClientState::new(&symbols(&["A", "B"]), None, gauge.clone());
        let second = ClientState::new(&symbols(&["A"]), None, gauge.clone());
        second.add(symbols(&["C"])).unwrap();
        assert_eq!(gauge.get(), 4.0);

        first.remove(symbols(&["A"]));
        assert_eq!(gauge.get(), 3.0);
        drop(first);
        assert_eq!(gauge.get(), 2.0);
        drop(second);
        assert_eq!(gauge.get(), 0.0);
    }

    fn test_gauge() -> Gauge {
        Gauge::new("symbols", "test").expect("valid metric")
    }

    /// A socket past its first message, subscribed as `client` without an upstream.
    async fn mid_session_socket(client: Arc<ClientState>) -> test_support::Socket {
        let route = |ws: WebSocketUpgrade| async move {
            ws.on_upgrade(|socket| async move {
                let (mut sender, receiver) = socket.split();
                let (out_tx, mut out_rx) = mpsc::channel(OUTBOUND_CAPACITY);
                tokio::spawn(run_recv_task(
                    receiver,
                    client,
                    StreamHub::new(),
                    out_tx,
                    None,
                ));
                while let Some(msg) = out_rx.recv().await {
                    let _ = sender.send(msg).await;
                }
            })
        };
        let router = axum::Router::new().route("/", axum::routing::get(route));
        test_support::connect(router, "/").await
    }

    fn aapl_client() -> Arc<ClientState> {
        Arc::new(ClientState::new(&["AAPL".to_string()], None, test_gauge()))
    }

    #[tokio::test]
    async fn blank_alerts_mid_session_are_refused() {
        let client = aapl_client();
        let mut socket = mid_session_socket(Arc::clone(&client)).await;
        let command = r#"{"alerts":[{"symbol":" ","condition":"priceAbove","value":1.0}]}"#;
        let reply = test_support::round_trip(&mut socket, command.to_string())
            .await
            .unwrap();
        assert!(reply.contains(NO_SYMBOLS), "{reply}");
        assert!(!client.has_rules.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn a_blank_subscribe_does_not_drop_the_unsubscribe() {
        let client = aapl_client();
        let mut socket = mid_session_socket(Arc::clone(&client)).await;
        let command = r#"{"subscribe":[" "],"unsubscribe":["AAPL"]}"#;
        let reply = test_support::round_trip(&mut socket, command.to_string())
            .await
            .unwrap();
        assert!(reply.contains(NO_SYMBOLS), "{reply}");
        // A second round trip proves the first command ran to its end.
        test_support::round_trip(&mut socket, "not json".to_string()).await;
        assert!(!client.wants("AAPL"));
    }

    fn above(symbol: impl Into<String>) -> AlertRule {
        AlertRule::new(symbol, AlertCondition::PriceAbove(1.0))
    }

    #[test]
    fn clearing_rules_releases_alert_only_symbols() {
        let gauge = test_gauge();
        let client = ClientState::new(
            &["AAPL".to_string()],
            Some(vec![above("TSLA"), above("AAPL")]),
            gauge.clone(),
        );
        assert!(client.wants("TSLA"));
        assert_eq!(client.set_rules(vec![]), ["TSLA"]);
        assert!(!client.wants("TSLA"));
        assert!(client.wants("AAPL"));
        assert_eq!(gauge.get(), 1.0);
    }

    #[test]
    fn subscribing_an_alerted_symbol_keeps_it_past_its_rule() {
        let client = ClientState::new(&[], Some(vec![above("TSLA")]), test_gauge());
        assert!(client.add(vec!["tsla".to_string()]).unwrap().is_empty());
        assert!(client.set_rules(vec![]).is_empty());
        assert!(client.wants("TSLA"));
    }

    #[test]
    fn replaced_rule_sets_do_not_accumulate_toward_the_batch_limit() {
        let client = ClientState::new(&[], None, test_gauge());
        for i in 0..=MAX_BATCH {
            let symbol = format!("S{i}");
            assert_eq!(
                client.watch(vec![symbol.clone()]).unwrap(),
                [symbol.as_str()]
            );
            client.set_rules(vec![above(symbol)]);
        }
        assert_eq!(client.snapshot(), [format!("S{MAX_BATCH}")]);
    }

    #[test]
    fn a_full_rule_set_can_replace_another() {
        let client = ClientState::new(&[], None, test_gauge());
        for prefix in ["A", "B"] {
            let symbols: Vec<String> = (0..MAX_BATCH).map(|i| format!("{prefix}{i}")).collect();
            client.watch(symbols.clone()).unwrap();
            client.set_rules(symbols.into_iter().map(above).collect());
        }
        assert_eq!(client.len(), MAX_BATCH);
    }

    #[test]
    fn unsubscribing_an_alerted_symbol_keeps_it_until_its_rule_goes() {
        let gauge = test_gauge();
        let client = ClientState::new(
            &["AAPL".to_string()],
            Some(vec![above("AAPL")]),
            gauge.clone(),
        );
        assert!(client.remove(vec!["aapl".to_string()]).is_empty());
        assert!(client.wants("AAPL"));
        assert_eq!(client.set_rules(vec![]), ["AAPL"]);
        assert!(!client.wants("AAPL"));
        assert_eq!(gauge.get(), 0.0);
    }

    #[tokio::test]
    async fn the_first_message_limit_counts_distinct_symbols() {
        let mut socket = stream_socket().await;
        let symbols: Vec<String> = (0..MAX_BATCH).map(|i| format!("s{i}")).collect();
        let command = serde_json::json!({
            "subscribe": symbols,
            "alerts": [{"symbol": "S0", "condition": "priceAbove", "value": 1.0}],
        })
        .to_string();
        socket
            .send(TungsteniteMessage::text(command))
            .await
            .unwrap();
        let reply = test_support::round_trip(&mut socket, "not json".to_string())
            .await
            .unwrap();
        assert!(reply.contains("Invalid command"), "{reply}");
    }

    #[test]
    fn a_blank_half_is_dropped_and_the_others_kept() {
        let command = r#"{"subscribe":["AAPL"],"alerts":[{"symbol":" ","condition":"priceAbove","value":1.0}]}"#;
        let (cmd, refused) = parse_command(command, None).unwrap();
        assert!(refused);
        assert!(cmd.alerts.is_none());
        assert_eq!(cmd.subscribe.unwrap(), ["AAPL"]);
    }

    async fn stream_socket() -> test_support::Socket {
        let router = axum::Router::new().route("/v2/stream", axum::routing::get(ws_stream_handler));
        test_support::connect(router, "/v2/stream").await
    }

    #[tokio::test]
    async fn commands_over_the_rate_limit_get_an_error_reply() {
        let router = axum::Router::new().route("/v2/stream", axum::routing::get(ws_stream_handler));
        let mut socket = test_support::connect_limited(router, "/v2/stream", 2).await;
        let unsubscribe = r#"{"unsubscribe":["A"]}"#;
        socket
            .send(TungsteniteMessage::text(unsubscribe))
            .await
            .unwrap();
        for _ in 0..2 {
            let reply = test_support::round_trip(&mut socket, unsubscribe.to_string()).await;
            assert!(reply.unwrap().contains("Rate limit exceeded"));
        }
    }

    #[tokio::test]
    async fn an_unparseable_message_gets_an_error_reply() {
        let mut socket = stream_socket().await;
        let reply = test_support::round_trip(&mut socket, "not json".to_string()).await;
        assert!(reply.unwrap().contains("Invalid command"));
    }

    #[tokio::test]
    async fn a_command_naming_nothing_to_do_gets_an_error_and_keeps_the_socket() {
        let mut socket = stream_socket().await;
        for command in [r#"{"action":"subscribe"}"#, r#"{"subscribe":[]}"#] {
            let reply = test_support::round_trip(&mut socket, command.to_string())
                .await
                .unwrap();
            for name in ["'subscribe'", "'unsubscribe'", "'alerts'"] {
                assert!(reply.contains(name), "{reply}");
            }
        }
    }

    #[tokio::test]
    async fn blank_symbols_get_an_error_reply() {
        let mut socket = stream_socket().await;
        for command in [
            r#"{"subscribe":[" "]}"#,
            r#"{"alerts":[{"symbol":" ","condition":"priceAbove","value":1.0}]}"#,
        ] {
            let reply = test_support::round_trip(&mut socket, command.to_string())
                .await
                .unwrap();
            assert!(reply.contains("at least one symbol is required"), "{reply}");
        }
    }

    #[tokio::test]
    async fn a_subscription_over_the_batch_limit_gets_an_error_reply() {
        let mut socket = stream_socket().await;
        let symbols: Vec<String> = (0..=MAX_BATCH).map(|i| format!("S{i}")).collect();
        let command = serde_json::json!({ "subscribe": symbols }).to_string();
        let reply = test_support::round_trip(&mut socket, command)
            .await
            .unwrap();
        assert!(reply.contains(&MAX_BATCH.to_string()), "{reply}");
    }

    #[tokio::test]
    async fn a_message_over_the_size_limit_ends_the_connection() {
        let mut socket = stream_socket().await;
        let reply = test_support::round_trip(&mut socket, test_support::oversized_command()).await;
        assert_eq!(reply, None);
    }

    #[tokio::test]
    async fn a_finished_send_half_lets_the_receive_half_finish_its_command() {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        let recv = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            flag.store(true, Ordering::SeqCst);
        });

        run_until_closed(tokio::spawn(async {}), recv).await;

        assert!(done.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn the_receive_half_ends_once_the_send_half_is_gone() {
        async fn without_sender(ws: WebSocketUpgrade) -> Response {
            ws.on_upgrade(|socket| async move {
                let (mut sender, receiver) = socket.split();
                let client = Arc::new(ClientState::new(&[], None, test_gauge()));
                let (out_tx, _) = mpsc::channel(1);
                run_recv_task(receiver, client, StreamHub::new(), out_tx, None).await;
                let _ = sender.send(Message::Text("ended".into())).await;
            })
        }
        let router = axum::Router::new().route("/", axum::routing::get(without_sender));
        let mut socket = test_support::connect(router, "/").await;

        let reply = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next()).await;

        assert_eq!(reply.unwrap().unwrap().unwrap().to_text().unwrap(), "ended");
    }
}
