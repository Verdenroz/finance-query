//! WebSocket /v2/feeds/stream: continuous RSS/Atom feed entries.
//!
//! RSS/Atom itself has no push transport (see `finance_query::streaming::NewsStream`),
//! so "streaming" here means: the server polls the configured sources on an
//! interval and pushes newly-seen entries (deduplicated by URL) to every
//! connected client, same as the WebSocket does for real-time prices in
//! `stream.rs`: just with a poll-based upstream instead of a push-based one.
//!
//! # Protocol
//!
//! Subscribe to sources:
//! ```json
//! {"subscribe": ["bloomberg", "marketwatch"], "formType": "10-K"}
//! ```
//!
//! Unsubscribe from sources:
//! ```json
//! {"unsubscribe": ["bloomberg"]}
//! ```
//!
//! A `subscribe` naming no source is an error, and an `unsubscribe` naming no
//! source releases nothing.
//!
//! Receive feed entries:
//! ```json
//! {
//!   "title": "...",
//!   "link": "https://...",
//!   "publishedAt": 1783080000,
//!   "summary": "...",
//!   "source": "Bloomberg"
//! }
//! ```
//!
//! Source slugs are the same ones accepted by `GET /v2/feeds?sources=...`.
//! `formType` applies only to `sec-filings`, and each form type counts as its
//! own source. A socket holds at most 32 sources.
//!
//! Errors (unknown slug, a subscribe naming no source, a subscribe with
//! `formType` but without `sec-filings` or past the source cap, malformed or
//! unrecognized commands) arrive as `{"error": "..."}`; the connection stays
//! open. A failure of the upstream poll loop is sent the same way, and the
//! server then closes the connection.

use axum::{
    extract::{
        Extension, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    response::{IntoResponse, Response},
};
use finance_query::feeds::FeedSource;
use finance_query_server::params::FeedStreamCommand;
use finance_query_server::rate_limit::{ClientQuota, charge_command};
use finance_query_server::services::feeds::names_sec_filings;
use finance_query_server::{AppState, limits, metrics};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashSet;
use std::sync::Arc;
use tracing::{info, warn};

/// RAII guard to decrement WebSocket connection count on drop
struct ConnectionGuard;

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        metrics::WEBSOCKET_CONNECTIONS.dec();
    }
}

/// WebSocket /v2/feeds/stream
pub(crate) async fn ws_feeds_stream_handler(
    Extension(state): Extension<AppState>,
    quota: Option<Extension<ClientQuota>>,
    ws: WebSocketUpgrade,
) -> Response {
    let quota = quota.map(|Extension(q)| q);
    let permit = match limits::admit_socket(quota.as_ref()) {
        Ok(permit) => permit,
        Err(refused) => return refused.into_response(),
    };
    metrics::WEBSOCKET_CONNECTIONS.inc();
    limits::limit_messages(ws).on_upgrade(move |socket| async move {
        let _permit = permit;
        handle_feeds_stream_socket(state, quota, socket).await;
    })
}

/// Parse requested source slugs into `FeedSource`s, refusing a list that
/// names none rather than falling back to the REST defaults.
fn parse_slugs(slugs: &[String], form_type: Option<&str>) -> Result<Vec<FeedSource>, String> {
    if slugs.iter().all(|slug| slug.trim().is_empty()) {
        return Err("at least one source is required".to_string());
    }
    finance_query_server::services::feeds::parse_sources(Some(slugs), form_type)
}

/// The sources an `unsubscribe` names, none when every slug is blank.
fn parse_release(slugs: &[String], form_type: Option<&str>) -> Result<Vec<FeedSource>, String> {
    if slugs.iter().all(|slug| slug.trim().is_empty()) {
        return Ok(Vec::new());
    }
    let form_type = form_type.filter(|_| names_sec_filings(slugs));
    parse_slugs(slugs, form_type)
}

/// The sources in `sources` not already in `names`, each listed once.
fn not_subscribed(sources: Vec<FeedSource>, names: &HashSet<String>) -> Vec<FeedSource> {
    let mut seen = names.clone();
    sources
        .into_iter()
        .filter(|source| seen.insert(source.name()))
        .collect()
}

/// Removes and returns the sources in `sources` that `names` holds, each once.
fn take_held(sources: Vec<FeedSource>, names: &mut HashSet<String>) -> Vec<FeedSource> {
    sources
        .into_iter()
        .filter(|source| names.remove(&source.name()))
        .collect()
}

/// The sources in `sources` not in `names`, refused when adding them would
/// take the socket past [`limits::MAX_FEED_SOURCES`].
fn sources_to_add(
    sources: Vec<FeedSource>,
    names: &HashSet<String>,
) -> Result<Vec<FeedSource>, String> {
    let fresh = not_subscribed(sources, names);
    match names.len() + fresh.len() > limits::MAX_FEED_SOURCES {
        true => Err(format!(
            "a feeds socket may hold at most {} sources",
            limits::MAX_FEED_SOURCES
        )),
        false => Ok(fresh),
    }
}

fn parse_command(text: &str) -> Result<FeedStreamCommand, String> {
    let cmd: FeedStreamCommand =
        serde_json::from_str(text).map_err(|e| format!("Invalid command: {e}"))?;
    if cmd.subscribe.is_none() && cmd.unsubscribe.is_none() {
        return Err("Command must include 'subscribe' or 'unsubscribe'".to_string());
    }
    Ok(cmd)
}

/// Parse a client command and charge it to the client's rate limit.
fn read_command(text: &str, quota: Option<&ClientQuota>) -> Result<FeedStreamCommand, String> {
    let cmd = parse_command(text)?;
    charge_command(quota)?;
    Ok(cmd)
}

fn error_message(msg: &str) -> Message {
    Message::Text(serde_json::json!({"error": msg}).to_string().into())
}

async fn handle_feeds_stream_socket(
    state: AppState,
    quota: Option<ClientQuota>,
    mut socket: WebSocket,
) {
    let _guard = ConnectionGuard;
    info!("New feeds streaming WebSocket connection");

    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Message>(32);

    // Wait for initial subscription message.
    let (initial_sources, initial_names) =
        match wait_for_subscription(&mut socket, quota.as_ref()).await {
            Some(v) => v,
            None => {
                warn!("Feeds WebSocket closed before subscription");
                return;
            }
        };

    info!("Starting feeds stream for sources: {:?}", initial_names);

    if let Err(e) = state.feed_hub.subscribe_sources(&initial_sources).await {
        let _ = socket.send(error_message(&e.to_string())).await;
        return;
    }

    let mut hub_stream = match state.feed_hub.resubscribe().await {
        Some(s) => s,
        None => {
            state.feed_hub.unsubscribe_sources(&initial_sources).await;
            let _ = socket
                .send(Message::Text(
                    serde_json::json!({"error": "feed stream unavailable"})
                        .to_string()
                        .into(),
                ))
                .await;
            return;
        }
    };

    let subscribed_names = Arc::new(tokio::sync::RwLock::new(initial_names));
    let subscribed_sources = Arc::new(tokio::sync::Mutex::new(initial_sources));

    let (mut sender, mut receiver) = socket.split();

    // Forward filtered feed entries + outbound messages to the client.
    let names_for_send = Arc::clone(&subscribed_names);
    let mut send_task = tokio::spawn(async move {
        let mut ping = limits::ping_interval();
        loop {
            tokio::select! {
                _ = ping.tick() => {
                    if sender.send(Message::Ping(Default::default())).await.is_err() {
                        break;
                    }
                }

                msg = out_rx.recv() => {
                    match msg {
                        Some(msg) => {
                            if sender.send(msg).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }

                maybe_entry = hub_stream.next() => {
                    match maybe_entry {
                        Some(Ok(entry)) => {
                            let should_send = {
                                let names = names_for_send.read().await;
                                names.contains(&entry.source)
                            };

                            if should_send {
                                let json = serde_json::to_string(&entry).unwrap_or_default();
                                if sender.send(Message::Text(json.into())).await.is_err() {
                                    break;
                                }
                                metrics::WEBSOCKET_MESSAGES_SENT.inc();
                            }
                        }
                        Some(Err(e)) if finance_query_server::is_lag(&e) => {
                            warn!("Feed client fell behind: {}", e);
                        }
                        Some(Err(e)) => {
                            warn!("Feed stream ended: {}", e);
                            let _ = sender.send(error_message(&e.to_string())).await;
                            let _ = sender.close().await;
                            break;
                        }
                        None => break,
                    }
                }
            }
        }
    });

    // Handle incoming subscribe/unsubscribe messages.
    let names_for_recv = Arc::clone(&subscribed_names);
    let sources_for_recv = Arc::clone(&subscribed_sources);
    let feed_hub = state.feed_hub.clone();
    let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
    let mut recv_task = tokio::spawn(async move {
        // Stops only between commands: an abort mid-command would leave the
        // hub's counts and this socket's held sources out of step.
        while let Some(msg) = tokio::select! {
            msg = limits::next_message(&mut receiver) => msg,
            _ = &mut stop_rx => None,
        } {
            match msg {
                Message::Text(text) => match read_command(&text, quota.as_ref()) {
                    Err(msg) => {
                        let _ = out_tx.send(error_message(&msg)).await;
                    }
                    Ok(cmd) => {
                        metrics::WEBSOCKET_MESSAGES_RECEIVED.inc();
                        info!("Received feeds stream command: {:?}", cmd);

                        if let Some(slugs) = cmd.subscribe {
                            let parsed = {
                                let names = names_for_recv.read().await;
                                parse_slugs(&slugs, cmd.form_type.as_deref())
                                    .and_then(|sources| sources_to_add(sources, &names))
                            };
                            match parsed {
                                Ok(sources) => match feed_hub.subscribe_sources(&sources).await {
                                    Ok(()) => {
                                        let mut names = names_for_recv.write().await;
                                        let mut all = sources_for_recv.lock().await;
                                        for source in sources {
                                            names.insert(source.name());
                                            all.push(source);
                                        }
                                    }
                                    Err(e) => {
                                        let _ = out_tx.send(error_message(&e.to_string())).await;
                                    }
                                },
                                Err(msg) => {
                                    let _ = out_tx.send(error_message(&msg)).await;
                                }
                            }
                        }

                        if let Some(slugs) = cmd.unsubscribe {
                            match parse_release(&slugs, cmd.form_type.as_deref()) {
                                Ok(sources) => {
                                    let held =
                                        take_held(sources, &mut *names_for_recv.write().await);
                                    {
                                        let mut all = sources_for_recv.lock().await;
                                        all.retain(|s| !held.iter().any(|h| h.name() == s.name()));
                                    }
                                    feed_hub.unsubscribe_sources(&held).await;
                                }
                                Err(msg) => {
                                    let _ = out_tx.send(error_message(&msg)).await;
                                }
                            }
                        }
                    }
                },
                Message::Close(_) => {
                    info!("Feeds WebSocket closed by client");
                    break;
                }
                _ => {}
            }
        }
    });

    let recv_done = tokio::select! {
        _ = &mut send_task => false,
        _ = &mut recv_task => true,
    };

    send_task.abort();
    if !recv_done {
        let _ = stop_tx.send(());
        let _ = recv_task.await;
    }

    // Release this client's active subscriptions from the global hub.
    let sources_to_release = subscribed_sources.lock().await.clone();
    state
        .feed_hub
        .unsubscribe_sources(&sources_to_release)
        .await;

    info!("Feeds WebSocket stream connection closed");
}

/// Wait for the initial subscription message, reporting parse errors directly
/// on the socket and continuing to wait rather than closing on a bad message.
async fn wait_for_subscription(
    socket: &mut WebSocket,
    quota: Option<&ClientQuota>,
) -> Option<(Vec<FeedSource>, HashSet<String>)> {
    while let Some(msg) = limits::next_message(socket).await {
        let Message::Text(text) = msg else { continue };
        let cmd = match read_command(&text, quota) {
            Ok(cmd) => cmd,
            Err(msg) => {
                let _ = socket.send(error_message(&msg)).await;
                continue;
            }
        };
        let Some(slugs) = cmd.subscribe else {
            let _ = socket
                .send(error_message("Send a 'subscribe' command first"))
                .await;
            continue;
        };
        let sources = match parse_slugs(&slugs, cmd.form_type.as_deref())
            .and_then(|sources| sources_to_add(sources, &HashSet::new()))
        {
            Ok(sources) => sources,
            Err(msg) => {
                let _ = socket.send(error_message(&msg)).await;
                continue;
            }
        };
        let names: HashSet<String> = sources.iter().map(FeedSource::name).collect();
        return Some((sources, names));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::test_support;

    #[test]
    fn subscribe_and_unsubscribe_commands_parse() {
        assert!(parse_command(r#"{"subscribe":["sec"]}"#).is_ok());
        assert!(parse_command(r#"{"unsubscribe":["sec"]}"#).is_ok());
    }

    #[test]
    fn commands_with_the_wrong_shape_are_rejected() {
        assert!(parse_command(r#"{"subscribe":"sec"}"#).is_err());
        assert!(parse_command("not json").is_err());
    }

    #[test]
    fn commands_without_subscribe_or_unsubscribe_are_rejected() {
        let err = parse_command(r#"{"action":"subscribe","sources":["sec"]}"#).unwrap_err();
        assert!(err.contains("subscribe"), "{err}");
    }

    #[test]
    fn repeated_sources_are_subscribed_once() {
        let names = HashSet::from([FeedSource::Bloomberg.name()]);
        let sources = vec![
            FeedSource::Bloomberg,
            FeedSource::Cnbc,
            FeedSource::Cnbc,
            FeedSource::Ecb,
        ];
        let fresh: Vec<String> = not_subscribed(sources, &names)
            .iter()
            .map(FeedSource::name)
            .collect();
        assert_eq!(fresh, [FeedSource::Cnbc.name(), FeedSource::Ecb.name()]);
    }

    #[test]
    fn unsubscribe_releases_only_held_sources_once() {
        let mut names = HashSet::from([FeedSource::Bloomberg.name()]);
        let sources = vec![
            FeedSource::Bloomberg,
            FeedSource::Bloomberg,
            FeedSource::Cnbc,
        ];
        let held: Vec<String> = take_held(sources, &mut names)
            .iter()
            .map(FeedSource::name)
            .collect();
        assert_eq!(held, [FeedSource::Bloomberg.name()]);
        assert!(names.is_empty());
        assert!(take_held(vec![FeedSource::Cnbc], &mut names).is_empty());
    }

    #[test]
    fn an_empty_unsubscribe_releases_nothing() {
        let mut names = HashSet::from([FeedSource::Bloomberg.name()]);
        for slugs in [vec![], vec![" ".to_string()]] {
            let sources = parse_release(&slugs, None).unwrap();
            assert!(take_held(sources, &mut names).is_empty(), "{slugs:?}");
        }
    }

    #[test]
    fn a_combined_commands_form_type_leaves_other_unsubscribes_alone() {
        let cmd = parse_command(
            r#"{"subscribe":["sec-filings"],"formType":"8-K","unsubscribe":["bloomberg"]}"#,
        )
        .unwrap();
        let sources = parse_release(&cmd.unsubscribe.unwrap(), cmd.form_type.as_deref()).unwrap();
        assert!(matches!(sources.as_slice(), [FeedSource::Bloomberg]));
    }

    #[test]
    fn unsubscribing_sec_filings_releases_the_named_form_type() {
        let slugs = ["sec-filings".to_string()];
        let sources = parse_release(&slugs, Some("8-K")).unwrap();
        assert!(matches!(sources.as_slice(), [FeedSource::SecFilings(f)] if f == "8-K"));
    }

    #[test]
    fn subscribing_past_the_source_cap_is_refused() {
        let sec = |form: usize| FeedSource::SecFilings(format!("F{form}"));
        let full: Vec<FeedSource> = (0..limits::MAX_FEED_SOURCES).map(sec).collect();
        let held: HashSet<String> = full.iter().map(FeedSource::name).collect();

        assert_eq!(
            sources_to_add(full.clone(), &HashSet::new()).unwrap().len(),
            limits::MAX_FEED_SOURCES
        );
        assert!(sources_to_add(full, &held).unwrap().is_empty());
        assert!(sources_to_add(vec![FeedSource::Bloomberg], &held).is_err());
    }

    #[test]
    fn a_subscribe_naming_no_source_is_refused() {
        for slugs in [vec![], vec![" ".to_string()]] {
            let err = parse_slugs(&slugs, None).unwrap_err();
            assert_eq!(err, "at least one source is required", "{slugs:?}");
        }
    }

    #[tokio::test]
    async fn a_blank_subscribe_gets_an_error_and_keeps_the_socket() {
        let router = axum::Router::new().route(
            "/v2/feeds/stream",
            axum::routing::get(ws_feeds_stream_handler),
        );
        let mut socket = test_support::connect(router, "/v2/feeds/stream").await;
        for command in [r#"{"subscribe":[]}"#, r#"{"subscribe":[" "]}"#] {
            let reply = test_support::round_trip(&mut socket, command.to_string())
                .await
                .unwrap();
            assert!(reply.contains("at least one source is required"), "{reply}");
        }
    }

    #[tokio::test]
    async fn commands_over_the_rate_limit_get_an_error_reply() {
        let router = axum::Router::new().route(
            "/v2/feeds/stream",
            axum::routing::get(ws_feeds_stream_handler),
        );
        let mut socket = test_support::connect_limited(router, "/v2/feeds/stream", 2).await;
        let unsubscribe = r#"{"unsubscribe":["sec"]}"#.to_string();
        let first = test_support::round_trip(&mut socket, unsubscribe.clone()).await;
        assert!(first.unwrap().contains("subscribe"));
        for _ in 0..2 {
            let reply = test_support::round_trip(&mut socket, unsubscribe.clone()).await;
            assert!(reply.unwrap().contains("Rate limit exceeded"));
        }
    }

    #[tokio::test]
    async fn a_message_over_the_size_limit_ends_the_connection() {
        let router = axum::Router::new().route(
            "/v2/feeds/stream",
            axum::routing::get(ws_feeds_stream_handler),
        );
        let mut socket = test_support::connect(router, "/v2/feeds/stream").await;
        let reply = test_support::round_trip(&mut socket, test_support::oversized_command()).await;
        assert_eq!(reply, None);
    }
}
