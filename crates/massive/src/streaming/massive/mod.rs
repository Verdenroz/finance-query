//! Massive-backed streaming sources.
//!
//! Massive runs one WebSocket cluster per asset class, so each class gets a
//! purpose-built source instead of riding a single generic feed. Everything
//! here reuses the existing [`MassiveStream`] adapter, the only Massive
//! WebSocket client in the crate.

mod book;
mod book_stream;
mod options;
mod options_stream;
mod price;
mod trade_stream;
mod trades;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use futures::StreamExt;
use tokio::sync::{RwLock, broadcast, mpsc};
use tracing::{debug, info, warn};

use crate::adapters::massive::websocket::{ClusterDTO, MassiveMessage, MassiveStream};
use crate::providers::massive::massive_ticker;

use finance_query_base::Provider;
use finance_query_base::error::{FinanceError, Result, StreamErrorKind};

use finance_query_base::support::keys::{KeyMap, ScopedKey, scope, scoped_key};
use finance_query_base::support::streaming::source::{Ready, StreamCommand, apply_command};

pub use book_stream::{DepthStream, DepthStreamBuilder};
pub use options_stream::{OptionsChainStream, OptionsChainStreamBuilder};
pub use trade_stream::{TradeStream, TradeStreamBuilder};

pub(crate) use book::MassiveBookSource;
pub use finance_query_base::AssetClass;
pub(crate) use options::MassiveOptionsSource;
pub use price::MassivePriceSource;
pub(crate) use trades::MassiveTradeSource;

/// The `Providers` key a stream was built under. Sessions run on a spawned
/// task outside that scope, so a source carries the key into each one.
#[derive(Clone, Default)]
pub(crate) struct BuilderKey(Option<ScopedKey>);

impl BuilderKey {
    pub(crate) fn capture() -> Self {
        Self(scoped_key("massive"))
    }

    pub(crate) async fn scope<F: std::future::Future>(&self, f: F) -> F::Output {
        let keys: KeyMap = self.0.iter().map(|k| ("massive", k.clone())).collect();
        scope(Arc::new(keys), f).await
    }
}

/// Massive's per-class wire vocabulary for the shared [`AssetClass`].
pub(crate) trait AssetClassExt: Copy {
    fn cluster(self) -> Result<ClusterDTO>;
    /// Channels carrying price-forming events for this class.
    fn price_channels(self) -> &'static [&'static str];
    /// Channel carrying individual trade prints, where the class has one.
    fn trade_channel(self) -> Option<&'static str>;
    fn label(self) -> &'static str;
    /// Put a user-supplied symbol into the cluster's wire format.
    ///
    /// A bare options underlying (no digits) becomes an `O:AAPL*` wildcard so
    /// the whole chain is followed; a full OCC symbol stays exact. Forex and
    /// crypto pairs are subscribed with a dash (`EUR-USD`), and `*` on options and indices
    /// stays `*`.
    fn wire_symbol(self, symbol: &str) -> String;
}

impl AssetClassExt for AssetClass {
    fn cluster(self) -> Result<ClusterDTO> {
        match self {
            Self::Stocks => Ok(ClusterDTO::Stocks),
            Self::Options => Ok(ClusterDTO::Options),
            Self::Forex => Ok(ClusterDTO::Forex),
            Self::Crypto => Ok(ClusterDTO::Crypto),
            Self::Futures => Ok(ClusterDTO::Futures),
            Self::Indices => Ok(ClusterDTO::Indices),
            _ => Err(FinanceError::invalid_parameter(
                "asset_class",
                format!("{self:?} has no Massive cluster"),
            )),
        }
    }

    fn price_channels(self) -> &'static [&'static str] {
        match self {
            Self::Stocks | Self::Options | Self::Futures => &["T", "Q"],
            Self::Forex => &["C", "CA"],
            Self::Crypto => &["XT", "XQ"],
            Self::Indices => &["V"],
            _ => &[],
        }
    }

    fn trade_channel(self) -> Option<&'static str> {
        match self {
            Self::Stocks | Self::Options | Self::Futures => Some("T"),
            Self::Crypto => Some("XT"),
            // Forex and indices publish no per-trade prints.
            Self::Forex | Self::Indices => None,
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Stocks => "massive-stocks",
            Self::Options => "massive-options",
            Self::Forex => "massive-forex",
            Self::Crypto => "massive-crypto",
            Self::Futures => "massive-futures",
            Self::Indices => "massive-indices",
            _ => "massive",
        }
    }

    fn wire_symbol(self, symbol: &str) -> String {
        let symbol = massive_ticker(symbol.trim());
        match self {
            Self::Indices if symbol != "*" && !symbol.starts_with("I:") => format!("I:{symbol}"),
            Self::Forex | Self::Crypto => symbol.replace('/', "-"),
            Self::Options => {
                let body = symbol.strip_prefix("O:").unwrap_or(&symbol);
                if body == "*" {
                    body.to_string()
                } else if body.chars().any(|c| c.is_ascii_digit()) {
                    format!("O:{body}")
                } else {
                    format!("O:{}*", body.trim_end_matches('*'))
                }
            }
            _ => symbol.into_owned(),
        }
    }
}

/// Expand `symbols` into `prefix.symbol` channel names.
pub(crate) fn channels_for(
    class: AssetClass,
    prefixes: &[&str],
    symbols: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let symbols: Vec<String> = symbols
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| class.wire_symbol(&s))
        .collect();
    prefixes
        .iter()
        .flat_map(|p| symbols.iter().map(move |s| format!("{p}.{s}")))
        // Massive documents no all-contracts quote channel, only `T.*`.
        .filter(|channel| !(class == AssetClass::Options && channel == "Q.*"))
        .collect()
}

/// Decodes wire events into `T`, and drops any per-symbol state on unsubscribe.
///
/// Stateful because sources merge several event types into one snapshot per
/// symbol; that state must not outlive the subscription that created it.
pub(crate) trait SessionHandler<T>: Send {
    /// Decode one wire event.
    fn on_event(&mut self, msg: MassiveMessage) -> Vec<T>;

    /// The subscription set changed; `subscribed` holds the wire symbols it
    /// now covers.
    fn on_subscriptions(&mut self, _subscribed: &[String]) {}

    /// Forget state for symbols that just left the subscription set and that
    /// no `remaining` subscription still covers.
    fn on_unsubscribe(&mut self, _removed: &[String], _remaining: &HashSet<String>) {}
}

/// Adapts a stateless decode function to [`SessionHandler`].
pub(crate) struct Decode<F> {
    decode: F,
    /// Events for any symbol outside these patterns are late arrivals from an
    /// unsubscribe.
    subscribed: Patterns,
}

impl<F> Decode<F> {
    pub(crate) fn new(decode: F) -> Self {
        Self {
            decode,
            subscribed: Patterns::default(),
        }
    }
}

impl<T, F> SessionHandler<T> for Decode<F>
where
    F: FnMut(MassiveMessage) -> Vec<T> + Send,
{
    fn on_event(&mut self, msg: MassiveMessage) -> Vec<T> {
        if !subscribed_to(&self.subscribed, &msg) {
            return Vec::new();
        }
        (self.decode)(msg)
    }

    fn on_subscriptions(&mut self, subscribed: &[String]) {
        self.subscribed = Patterns::new(subscribed);
    }
}

/// `true` when a wire symbol (possibly an `O:AAPL*` wildcard) covers `key`.
///
/// An options wildcard with a root covers only that root: the expiry date
/// follows the root directly, so `O:F*` covers `O:F261218C00012000` but not
/// `O:FDX…`. `O:*` covers every contract.
pub(crate) fn covers(pattern: &str, key: &str) -> bool {
    let Some(prefix) = pattern.strip_suffix('*') else {
        return same_symbol(key, pattern);
    };
    let root_is_named = prefix
        .split_once("O:")
        .is_some_and(|(_, root)| !root.is_empty());
    same_symbol(key, pattern)
        || key
            .get(..prefix.len())
            .filter(|head| same_symbol(head, prefix))
            .map(|_| &key[prefix.len()..])
            .is_some_and(|rest| !root_is_named || rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Massive subscribes forex pairs with a dash and reports them with a slash,
/// so the two separators compare equal.
fn same_symbol(a: &str, b: &str) -> bool {
    let canonical = |c: u8| if c == b'/' { b'-' } else { c };
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .all(|(a, b)| canonical(a) == canonical(b))
}

/// Wire subscription patterns, split so a per-event check hashes exact
/// symbols and scans only the wildcards.
#[derive(Default)]
pub(crate) struct Patterns {
    exact: HashSet<String>,
    wildcards: Vec<String>,
}

impl Patterns {
    pub(crate) fn new(wire_symbols: &[String]) -> Self {
        let (wildcards, exact): (Vec<String>, Vec<String>) =
            wire_symbols.iter().cloned().partition(|s| s.ends_with('*'));
        Self {
            exact: exact.into_iter().collect(),
            wildcards,
        }
    }

    /// `true` when a pattern covers `key`, by the rule of [`covers`].
    pub(crate) fn covers(&self, key: &str) -> bool {
        self.contains_exact(key) || self.wildcards.iter().any(|p| covers(p, key))
    }

    fn contains_exact(&self, key: &str) -> bool {
        if !key.contains('/') {
            return self.exact.contains(key);
        }
        let mut buf = [0u8; 32];
        let Some(slot) = buf.get_mut(..key.len()) else {
            return self.exact.contains(&key.replace('/', "-"));
        };
        for (out, c) in slot.iter_mut().zip(key.bytes()) {
            *out = if c == b'/' { b'-' } else { c };
        }
        std::str::from_utf8(slot).is_ok_and(|key| self.exact.contains(key))
    }
}

/// `true` when one of the wire `patterns` covers the symbol `msg` is about.
pub(crate) fn subscribed_to(patterns: &Patterns, msg: &MassiveMessage) -> bool {
    let symbol = match msg {
        MassiveMessage::Trade(trade) => trade.symbol(),
        MassiveMessage::Quote(quote) => quote.symbol(),
        MassiveMessage::Aggregate(agg) => agg.symbol(),
        MassiveMessage::ForexQuote(quote) => quote.p.as_deref(),
        MassiveMessage::IndexValue(index) => index.ticker.as_deref(),
        MassiveMessage::Level2(book) => book.pair.as_deref(),
        _ => None,
    };
    symbol.is_some_and(|symbol| patterns.covers(symbol))
}

/// Drop per-symbol state for symbols that just left the subscription set.
///
/// Keys are wire symbols, so user input is normalised the same way the
/// subscription was; an options wildcard prunes the whole chain it created,
/// except keys a `remaining` subscription still covers.
pub(crate) fn prune_symbols<V>(
    state: &mut HashMap<String, V>,
    class: AssetClass,
    removed: &[String],
    remaining: &HashSet<String>,
) {
    let pruned: Vec<String> = removed.iter().map(|s| class.wire_symbol(s)).collect();
    let kept: Vec<String> = remaining.iter().map(|s| class.wire_symbol(s)).collect();
    state.retain(|key, _| {
        !pruned.iter().any(|p| covers(p, key)) || kept.iter().any(|p| covers(p, key))
    });
}

/// A wire price as the asset class reads it. A non-finite price carries no value,
/// and neither does an exact 0 except on futures and indices, where spreads and
/// index values pass through zero. Negative prices are real.
pub(crate) fn wire_price(class: AssetClass, price: Option<f64>) -> Option<f64> {
    let zero_is_price = matches!(class, AssetClass::Futures | AssetClass::Indices);
    price.filter(|p| p.is_finite() && (zero_is_price || *p != 0.0))
}

/// Merge a wire `(price, size)` pair, a quote side or a snapshot's last trade,
/// into the last one: a price that carries no value clears both, and an omitted
/// one keeps them.
pub(crate) fn quote_side(
    class: AssetClass,
    price: Option<f64>,
    size: Option<f64>,
    last: (Option<f64>, Option<f64>),
) -> (Option<f64>, Option<f64>) {
    match price {
        Some(_) if wire_price(class, price).is_none() => (None, None),
        price => (price.or(last.0), size.or(last.1)),
    }
}

/// Keys take the case Massive serves a ticker under, so `aapl` and `AAPL`
/// share one entry in the subscription set while `ABRpD` stays apart from
/// `ABRPD`; the pair spellings `EUR/USD` and `EUR-USD` also share one.
fn subscription_key(class: AssetClass, symbol: &str) -> String {
    let key = massive_ticker(symbol.trim());
    match class {
        AssetClass::Forex | AssetClass::Crypto => key.replace('/', "-"),
        _ => key.into_owned(),
    }
}

fn normalize_command(class: AssetClass, command: StreamCommand) -> StreamCommand {
    let keys = |symbols: Vec<String>| {
        symbols
            .iter()
            .map(|s| subscription_key(class, s))
            .filter(|s| !s.is_empty())
            .collect()
    };
    match command {
        StreamCommand::Subscribe(symbols) => StreamCommand::Subscribe(keys(symbols)),
        StreamCommand::Unsubscribe(symbols) => StreamCommand::Unsubscribe(keys(symbols)),
        other => other,
    }
}

fn status_parts(status: &serde_json::Value) -> Option<(&str, &str)> {
    let kind = status.get("status")?.as_str()?;
    let message = status
        .get("message")
        .and_then(|message| message.as_str())
        .unwrap_or(kind);
    Some((kind, message))
}

/// The connection-level error a status frame reports, if any. Refusals of a
/// single subscription are not fatal: see [`Subscribed::refuse`].
fn fatal_status(status: &serde_json::Value) -> Option<FinanceError> {
    let (kind, message) = status_parts(status)?;
    match kind {
        "auth_failed" => {
            Some(FinanceError::authentication_failed(message).with_provider(Provider::Massive))
        }
        "max_connections" => Some(FinanceError::stream(
            StreamErrorKind::Protocol,
            format!("Massive {kind}: {message}"),
        )),
        _ => None,
    }
}

/// The channels a session has asked for and not yet seen refused.
#[derive(Default)]
struct Subscribed(HashSet<String>);

impl Subscribed {
    fn add(&mut self, channels: &[String]) {
        self.0.extend(channels.iter().cloned());
    }

    fn remove(&mut self, channels: &[String]) {
        for channel in channels {
            self.0.remove(channel);
        }
    }

    /// Drop the channels a `not_authorized` or `error` frame names, and return
    /// `NotEntitled` once that leaves nothing subscribed. A frame naming no
    /// subscribed channel cannot be attributed, so it changes nothing.
    fn refuse(&mut self, status: &serde_json::Value) -> Option<FinanceError> {
        let (kind, message) = status_parts(status)?;
        if !matches!(kind, "not_authorized" | "error") {
            return None;
        }
        let named: Vec<&str> = message
            .split(|c: char| c.is_whitespace() || c == ',')
            .map(|token| token.trim_end_matches(['.', ':']))
            .filter(|token| token.contains('.'))
            .collect();
        let before = self.0.len();
        self.0
            .retain(|channel| !named.iter().any(|token| covers(token, channel)));
        (self.0.len() < before && self.0.is_empty())
            .then(|| FinanceError::not_entitled(message).with_provider(Provider::Massive))
    }
}

fn wire_symbols<'a>(class: AssetClass, keys: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    keys.into_iter().map(|s| class.wire_symbol(s)).collect()
}

/// The removed keys whose wire channel no remaining subscription still uses:
/// `SPX` and `I:SPX` share one channel.
fn released(class: AssetClass, removed: Vec<String>, remaining: &HashSet<String>) -> Vec<String> {
    let in_use: HashSet<String> = remaining.iter().map(|s| class.wire_symbol(s)).collect();
    removed
        .into_iter()
        .filter(|s| !in_use.contains(&class.wire_symbol(s)))
        .collect()
}

/// Run one connected Massive session, decoding wire events via `handler`.
pub(crate) async fn run_massive_session<T, H>(
    class: AssetClass,
    prefixes: &[&str],
    subscriptions: &Arc<RwLock<HashSet<String>>>,
    broadcast_tx: &broadcast::Sender<T>,
    command_rx: &mut mpsc::Receiver<StreamCommand>,
    ready: &mut Ready,
    mut handler: H,
) -> Result<()>
where
    T: Clone + Send + 'static,
    H: SessionHandler<T>,
{
    let cluster = class.cluster()?;
    let initial: Vec<String> = {
        let mut subs = subscriptions.write().await;
        *subs = subs
            .drain()
            .map(|s| subscription_key(class, &s))
            .filter(|s| !s.is_empty())
            .collect();
        subs.iter().cloned().collect()
    };
    handler.on_subscriptions(&wire_symbols(class, &initial));
    let channels = channels_for(class, prefixes, initial);
    let channel_refs: Vec<&str> = channels.iter().map(String::as_str).collect();
    let mut subscribed = Subscribed::default();
    subscribed.add(&channels);

    let mut stream = MassiveStream::from_singleton()
        .map_err(|e| {
            ready.permanent();
            match e {
                FinanceError::ProviderNotConfigured { .. }
                | FinanceError::InvalidParameter { .. } => e,
                e => FinanceError::stream(StreamErrorKind::Connect, e.to_string()),
            }
        })?
        .cluster(cluster)
        .subscribe(&channel_refs)
        .build()
        .await
        .map_err(|e| {
            if matches!(
                e,
                FinanceError::AuthenticationFailed { .. } | FinanceError::Io(_)
            ) {
                ready.permanent();
            }
            match e {
                FinanceError::AuthenticationFailed { .. } => e,
                e => FinanceError::stream(StreamErrorKind::Connect, e.to_string()),
            }
        })?;

    let sender = stream.sender();
    info!(target: log_target!(), "Connected to Massive {} cluster", class.label());
    ready.signal();

    loop {
        tokio::select! {
            msg = stream.next() => {
                let Some(msg) = msg else {
                    return Err(FinanceError::stream(StreamErrorKind::Protocol, format!(
                        "{} connection closed",
                        class.label()
                    )));
                };
                match msg {
                    MassiveMessage::Status(status) => {
                        if let Some(e) = fatal_status(&status).or_else(|| subscribed.refuse(&status)) {
                            ready.permanent();
                            return Err(e);
                        }
                        debug!(target: log_target!(), "massive status: {status}");
                    }
                    MassiveMessage::Unknown(raw) => warn!(target: log_target!(), "unparsed massive frame: {raw}"),
                    msg => {
                        for item in handler.on_event(msg) {
                            let _ = broadcast_tx.send(item);
                        }
                    }
                }
            }

            cmd = command_rx.recv() => {
                let Some(cmd) = cmd else { return Ok(()) };
                let cmd = normalize_command(class, cmd);
                let Some(changed) = apply_command(&cmd, subscriptions).await else {
                    return Ok(());
                };
                let subscribing = matches!(cmd, StreamCommand::Subscribe(_));
                let remaining = subscriptions.read().await;
                handler.on_subscriptions(&wire_symbols(class, remaining.iter()));
                let changed = if subscribing {
                    changed
                } else {
                    let released = released(class, changed, &remaining);
                    if !released.is_empty() {
                        handler.on_unsubscribe(&released, &remaining);
                    }
                    released
                };
                drop(remaining);
                if changed.is_empty() {
                    continue;
                }
                let channels = channels_for(class, prefixes, changed);
                let result = if subscribing {
                    subscribed.add(&channels);
                    sender.subscribe_channels(&channels).await
                } else {
                    subscribed.remove(&channels);
                    sender.unsubscribe_channels(&channels).await
                };
                if let Err(e) = result {
                    return Err(FinanceError::stream(StreamErrorKind::Protocol, e.to_string()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_symbol_applies_cluster_prefixes() {
        assert_eq!(AssetClass::Indices.wire_symbol("spx"), "I:SPX");
        assert_eq!(AssetClass::Indices.wire_symbol("I:SPX"), "I:SPX");
        assert_eq!(AssetClass::Stocks.wire_symbol("aapl"), "AAPL");
        assert_eq!(AssetClass::Crypto.wire_symbol("btc-usd"), "BTC-USD");
        assert_eq!(
            AssetClass::Options.wire_symbol("AAPL250117C00150000"),
            "O:AAPL250117C00150000"
        );
        assert_eq!(AssetClass::Options.wire_symbol("aapl"), "O:AAPL*");
        assert_eq!(AssetClass::Options.wire_symbol("O:AAPL*"), "O:AAPL*");
    }

    #[test]
    fn preferred_tickers_keep_their_lowercase_p_on_the_wire() {
        assert_eq!(AssetClass::Stocks.wire_symbol(" ABRpD "), "ABRpD");
        assert_eq!(AssetClass::Stocks.wire_symbol("Aapl"), "AAPL");
        assert_eq!(AssetClass::Options.wire_symbol("ABRpD"), "O:ABRpD*");
        assert_eq!(subscription_key(AssetClass::Stocks, "ABRpD"), "ABRpD");
        assert_eq!(subscription_key(AssetClass::Stocks, "abrpd"), "ABRPD");
        assert_eq!(
            channels_for(AssetClass::Stocks, &["T"], ["ABRpD".to_string()]),
            ["T.ABRpD"]
        );
    }

    #[test]
    fn preferred_events_match_and_prune_by_their_exact_case() {
        let patterns = Patterns::new(&[AssetClass::Stocks.wire_symbol("ABRpD")]);
        assert!(patterns.covers("ABRpD"));
        assert!(!patterns.covers("ABRPD"));

        let mut state: HashMap<String, u8> = HashMap::from([("ABRpD".to_string(), 1)]);
        prune_symbols(
            &mut state,
            AssetClass::Stocks,
            &["ABRpD".to_string()],
            &HashSet::new(),
        );
        assert!(state.is_empty());

        let remaining = HashSet::from(["ABRPD".to_string()]);
        assert_eq!(
            released(AssetClass::Stocks, vec!["ABRpD".to_string()], &remaining),
            ["ABRpD"]
        );
    }

    #[test]
    fn pruning_drops_exact_and_wildcard_matches() {
        let mut state: HashMap<String, u8> = HashMap::from([
            ("O:AAPL250117C00150000".to_string(), 1),
            ("O:AAPL250117P00150000".to_string(), 2),
            ("O:SPY250117C00500000".to_string(), 3),
        ]);

        // A bare underlying was subscribed as the `O:AAPL*` wildcard, so it
        // must take the whole chain with it.
        prune_symbols(
            &mut state,
            AssetClass::Options,
            &["AAPL".to_string()],
            &HashSet::new(),
        );
        assert_eq!(state.len(), 1);
        assert!(state.contains_key("O:SPY250117C00500000"));

        let mut equities: HashMap<String, u8> =
            HashMap::from([("AAPL".to_string(), 1), ("NVDA".to_string(), 2)]);
        prune_symbols(
            &mut equities,
            AssetClass::Stocks,
            &["aapl".to_string()],
            &HashSet::new(),
        );
        assert_eq!(equities.keys().collect::<Vec<_>>(), vec!["NVDA"]);
    }

    #[test]
    fn an_option_wildcard_prunes_only_its_own_root() {
        let mut state: HashMap<String, u8> = HashMap::from([
            ("O:F261218C00012000".to_string(), 1),
            ("O:FDX261218C00250000".to_string(), 2),
        ]);
        prune_symbols(
            &mut state,
            AssetClass::Options,
            &["F".to_string()],
            &HashSet::new(),
        );
        assert_eq!(
            state.keys().collect::<Vec<_>>(),
            vec!["O:FDX261218C00250000"]
        );
    }

    #[tokio::test]
    async fn a_stream_built_under_providers_keeps_their_key() {
        let keys: KeyMap = HashMap::from([(
            "massive",
            ScopedKey::new("builder-key".to_string(), std::time::Duration::from_secs(5)),
        )]);
        let key = scope(Arc::new(keys), async { BuilderKey::capture() }).await;
        let resolved = tokio::spawn(async move {
            key.scope(async { crate::adapters::massive::api_key() })
                .await
        })
        .await
        .unwrap();
        assert_eq!(resolved.unwrap(), "builder-key");
    }

    #[tokio::test]
    async fn symbols_differing_in_case_share_one_subscription() {
        let subscriptions = Arc::new(RwLock::new(HashSet::new()));
        let subscribe = normalize_command(
            AssetClass::Stocks,
            StreamCommand::Subscribe(vec!["AAPL".to_string()]),
        );
        apply_command(&subscribe, &subscriptions).await;
        let again = normalize_command(
            AssetClass::Stocks,
            StreamCommand::Subscribe(vec![" aapl".to_string()]),
        );
        assert_eq!(
            apply_command(&again, &subscriptions).await,
            Some(Vec::new())
        );

        let unsubscribe = normalize_command(
            AssetClass::Stocks,
            StreamCommand::Unsubscribe(vec!["aapl".to_string()]),
        );
        assert_eq!(
            apply_command(&unsubscribe, &subscriptions).await,
            Some(vec!["AAPL".to_string()])
        );
        assert!(subscriptions.read().await.is_empty());
    }

    #[test]
    fn removing_an_alias_keeps_the_channel_another_entry_still_uses() {
        let remaining = HashSet::from(["I:SPX".to_string(), "O:MSFT*".to_string()]);
        assert!(released(AssetClass::Indices, vec!["SPX".to_string()], &remaining).is_empty());
        assert!(released(AssetClass::Options, vec!["MSFT".to_string()], &remaining).is_empty());
        assert_eq!(
            released(AssetClass::Indices, vec!["NDX".to_string()], &remaining),
            ["NDX"]
        );
    }

    fn status(frame: &str) -> serde_json::Value {
        match crate::adapters::massive::websocket::parse_messages(frame).remove(0) {
            MassiveMessage::Status(status) => status,
            other => panic!("not a status frame: {other:?}"),
        }
    }

    fn subscribed_to(channels: &[&str]) -> Subscribed {
        let mut subscribed = Subscribed::default();
        subscribed.add(&channels.iter().map(|c| c.to_string()).collect::<Vec<_>>());
        subscribed
    }

    #[test]
    fn a_refused_quote_channel_keeps_the_trade_stream() {
        let mut subscribed = subscribed_to(&["T.AAPL", "Q.AAPL"]);
        let refused = status(
            r#"[{"ev":"status","status":"not_authorized","message":"not authorized for Q.AAPL"}]"#,
        );
        assert!(fatal_status(&refused).is_none());
        assert!(subscribed.refuse(&refused).is_none());

        let unattributed =
            status(r#"[{"ev":"status","status":"error","message":"subscription failed"}]"#);
        assert!(subscribed.refuse(&unattributed).is_none());
    }

    #[test]
    fn refusing_every_channel_ends_the_stream() {
        let mut subscribed = subscribed_to(&["T.AAPL", "T.MSFT", "Q.AAPL"]);
        assert!(
            subscribed
                .refuse(&status(
                    r#"[{"ev":"status","status":"not_authorized","message":"not authorized for T.*"}]"#
                ))
                .is_none()
        );
        assert!(matches!(
            subscribed.refuse(&status(
                r#"[{"ev":"status","status":"error","message":"not authorized for: Q.AAPL."}]"#
            )),
            Some(FinanceError::NotEntitled {
                provider: Some(Provider::Massive),
                ..
            })
        ));
    }

    #[test]
    fn a_refused_option_wildcard_channel_ends_the_stream() {
        let mut subscribed = subscribed_to(&["T.O:F*"]);
        assert!(matches!(
            subscribed.refuse(&status(
                r#"[{"ev":"status","status":"not_authorized","message":"not authorized for T.O:F*"}]"#
            )),
            Some(FinanceError::NotEntitled { .. })
        ));
    }

    #[test]
    fn the_all_options_wildcard_covers_every_contract() {
        assert_eq!(AssetClass::Options.wire_symbol("O:*"), "*");
        assert_eq!(AssetClass::Options.wire_symbol("*"), "*");
        assert!(covers("*", "O:FDX261218C00250000"));
        assert!(covers("T.*", "T.O:F261218C00012000"));
    }

    #[test]
    fn the_all_options_wildcard_subscribes_trades_only() {
        assert_eq!(
            channels_for(AssetClass::Options, &["T", "Q"], ["*".to_string()]),
            ["T.*"]
        );
    }

    #[test]
    fn a_slashed_crypto_pair_is_sent_with_a_dash() {
        assert_eq!(
            channels_for(AssetClass::Crypto, &["XT"], ["btc/usd".to_string()]),
            ["XT.BTC-USD"]
        );
    }

    #[test]
    fn connection_status_frames_become_errors() {
        let fatal = |frame: &str| fatal_status(&status(frame));
        assert!(
            fatal(r#"[{"ev":"status","status":"success","message":"subscribed to: T.AAPL"}]"#)
                .is_none()
        );
        assert!(
            fatal(r#"[{"ev":"status","status":"connected","message":"Connected Successfully"}]"#)
                .is_none()
        );
        assert!(matches!(
            fatal(r#"[{"ev":"status","status":"auth_failed","message":"authentication failed"}]"#),
            Some(FinanceError::AuthenticationFailed { .. })
        ));
        assert!(matches!(
            fatal(r#"[{"ev":"status","status":"max_connections","message":"Maximum number of websocket connections exceeded."}]"#),
            Some(FinanceError::Stream { kind: StreamErrorKind::Protocol, ref context, .. })
                if context.contains("Maximum number")
        ));
    }

    #[test]
    fn a_blank_symbol_subscribes_no_channel() {
        assert!(channels_for(AssetClass::Options, &["T"], vec![" ".into()]).is_empty());
    }

    #[tokio::test]
    async fn a_blank_symbol_never_enters_the_subscription_set() {
        let subscriptions = Arc::new(RwLock::new(HashSet::new()));
        let subscribe = normalize_command(
            AssetClass::Stocks,
            StreamCommand::Subscribe(vec![" ".to_string()]),
        );
        assert_eq!(
            apply_command(&subscribe, &subscriptions).await,
            Some(Vec::new())
        );
        assert!(subscriptions.read().await.is_empty());
    }

    #[test]
    fn a_forex_pair_is_sent_with_a_dash() {
        assert_eq!(
            channels_for(AssetClass::Forex, &["C"], ["eur/usd".to_string()]),
            ["C.EUR-USD"]
        );
    }

    #[tokio::test]
    async fn dash_and_slash_spellings_of_a_pair_share_one_subscription() {
        let subscriptions = Arc::new(RwLock::new(HashSet::new()));
        let subscribe = |pair: &str| {
            normalize_command(
                AssetClass::Forex,
                StreamCommand::Subscribe(vec![pair.to_string()]),
            )
        };
        apply_command(&subscribe("EUR/USD"), &subscriptions).await;
        assert_eq!(
            apply_command(&subscribe("eur-usd"), &subscriptions).await,
            Some(Vec::new())
        );

        let subscribed: Vec<String> = subscriptions.read().await.iter().cloned().collect();
        assert_eq!(
            channels_for(AssetClass::Forex, &["C"], subscribed),
            ["C.EUR-USD"]
        );
    }

    #[test]
    fn a_long_slashed_key_matches_its_dashed_pattern() {
        let dashed = format!("{}-USD", "X".repeat(36));
        assert_eq!(dashed.len(), 40);
        let patterns = Patterns::new(std::slice::from_ref(&dashed));

        assert!(patterns.covers(&dashed.replace('-', "/")));
    }

    #[test]
    fn the_index_wildcard_subscribes_every_index() {
        assert_eq!(
            channels_for(AssetClass::Indices, &["V"], ["*".to_string()]),
            ["V.*"]
        );
    }

    #[test]
    fn channels_expand_across_prefixes_and_symbols() {
        let channels = channels_for(
            AssetClass::Crypto,
            &["XT", "XQ"],
            ["btc-usd".to_string(), "eth-usd".to_string()],
        );
        assert_eq!(
            channels,
            vec!["XT.BTC-USD", "XT.ETH-USD", "XQ.BTC-USD", "XQ.ETH-USD"]
        );
    }
}
