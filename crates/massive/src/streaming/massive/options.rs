//! Massive-backed options-chain source.
//!
//! The real-time options cluster carries quotes and trades only, so greeks,
//! implied volatility and open interest are folded in from a periodic chain
//! snapshot on the REST side.

use finance_query_base::error::Result;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use tokio::sync::{RwLock, broadcast, mpsc};
use tracing::warn;

use crate::adapters::massive::chart::exchange_today;
use crate::adapters::massive::options::snapshots::{OptionsSnapshotDTO, full_chain_snapshots};
use crate::adapters::massive::websocket::MassiveMessage;
use finance_query_base::init;
use finance_query_base::support::streaming::options::{Greeks, OptionContractUpdate};
use finance_query_base::support::streaming::source::{Ready, StreamCommand, StreamSource};
use finance_query_base::support::streaming::update::OptionType;

use super::{
    AssetClass, AssetClassExt, BuilderKey, Patterns, SessionHandler, prune_symbols, quote_side,
    run_massive_session, subscribed_to, wire_price,
};

/// Concurrent chain snapshots per refresh tick. Massive's own rate limiter
/// still paces the requests.
const SNAPSHOT_CONCURRENCY: usize = 8;

/// Contract metadata decoded from an OCC symbol.
#[derive(Clone, Debug, PartialEq)]
struct ContractParts {
    underlying: String,
    expiration: chrono::NaiveDate,
    option_type: OptionType,
    strike: f64,
}

/// Decode an OCC-style contract symbol (`O:AAPL250117C00150000`).
///
/// Returns `None` for anything that does not match the layout, so a malformed
/// upstream ticker is skipped rather than mislabeled.
fn parse_contract_symbol(symbol: &str) -> Option<ContractParts> {
    let body = symbol.strip_prefix("O:").unwrap_or(symbol);
    // Trailing fixed-width fields: 6 date + 1 type + 8 strike.
    if body.len() < 16 || !body.is_ascii() {
        return None;
    }
    let split = body.len() - 15;
    let (underlying, rest) = body.split_at(split);
    if underlying.is_empty() || !underlying.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }

    let (date, rest) = rest.split_at(6);
    let (kind, strike) = rest.split_at(1);
    if !date.chars().all(|c| c.is_ascii_digit()) || !strike.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let option_type = match kind {
        "C" => OptionType::Call,
        "P" => OptionType::Put,
        _ => return None,
    };

    let year = 2000 + date[0..2].parse::<i32>().ok()?;
    let month = date[2..4].parse::<u32>().ok()?;
    let day = date[4..6].parse::<u32>().ok()?;
    let expiration = chrono::NaiveDate::from_ymd_opt(year, month, day)?;

    Some(ContractParts {
        underlying: underlying.to_string(),
        expiration,
        option_type,
        strike: strike.parse::<f64>().ok()? / 1000.0,
    })
}

/// Drop contracts that expired before `today`; keys that are not contract
/// symbols stay.
pub(crate) fn drop_expired<V>(state: &mut HashMap<String, V>, today: chrono::NaiveDate) {
    state.retain(|symbol, _| {
        parse_contract_symbol(symbol).is_none_or(|parts| parts.expiration >= today)
    });
}

/// Hands out the exchange date once per date, so state built from a wildcard
/// chain drops its expired contracts as the date rolls over.
pub(crate) struct ExpiryCheck {
    pub(crate) today: fn() -> chrono::NaiveDate,
    checked: Option<chrono::NaiveDate>,
}

impl Default for ExpiryCheck {
    fn default() -> Self {
        Self {
            today: exchange_today,
            checked: None,
        }
    }
}

impl ExpiryCheck {
    /// Today's exchange date, the first time it is asked on that date.
    pub(crate) fn due(&mut self) -> Option<chrono::NaiveDate> {
        let today = (self.today)();
        (self.checked != Some(today)).then(|| {
            self.checked = Some(today);
            today
        })
    }
}

/// Live options-chain source backed by Massive's options cluster.
pub(crate) struct MassiveOptionsSource {
    greeks_refresh: Option<Duration>,
    key: BuilderKey,
}

impl MassiveOptionsSource {
    pub(crate) fn new(greeks_refresh: Option<Duration>) -> Self {
        Self {
            greeks_refresh,
            key: BuilderKey::capture(),
        }
    }
}

#[async_trait::async_trait]
impl StreamSource<OptionContractUpdate> for MassiveOptionsSource {
    fn id(&self) -> &'static str {
        "massive-options"
    }

    fn subscription_key(&self, symbol: &str) -> String {
        super::subscription_key(AssetClass::Options, symbol)
    }

    async fn run_session(
        &self,
        subscriptions: &Arc<RwLock<HashSet<String>>>,
        broadcast_tx: &broadcast::Sender<OptionContractUpdate>,
        command_rx: &mut mpsc::Receiver<StreamCommand>,
        ready: &mut Ready,
    ) -> Result<()> {
        let merger = SharedMerger::default();
        let refresh = self.greeks_refresh.map(|interval| {
            let key = self.key.clone();
            let refresh = refresh_snapshots(
                interval,
                Arc::clone(subscriptions),
                broadcast_tx.clone(),
                Arc::clone(&merger),
            );
            tokio::spawn(async move { key.scope(refresh).await })
        });

        let result = self
            .key
            .scope(run_massive_session(
                AssetClass::Options,
                AssetClass::Options.price_channels(),
                subscriptions,
                broadcast_tx,
                command_rx,
                ready,
                Arc::clone(&merger),
            ))
            .await;

        if let Some(handle) = refresh {
            handle.abort();
        }
        result
    }
}

/// Keeps the last known state per contract so a quote-only event still
/// publishes the contract's most recent trade (and vice versa).
#[derive(Default)]
pub(crate) struct ContractMerger {
    contracts: HashMap<String, Contract>,
    /// Wire symbols the session subscribes; live events and refreshed
    /// snapshots for any other contract must not recreate state.
    subscribed: Patterns,
    expiry: ExpiryCheck,
}

struct Contract {
    update: OptionContractUpdate,
    quote: Origin,
    trade: Origin,
}

/// Where a contract's quote or trade fields last came from.
#[derive(Clone, Copy, Default)]
enum Origin {
    #[default]
    Snapshot,
    Live(Option<i64>),
}

impl Origin {
    /// A snapshot replaces snapshot values, and live values only when it is
    /// provably newer.
    fn yields_to(self, snapshot_ms: Option<i64>) -> bool {
        match self {
            Origin::Snapshot => true,
            Origin::Live(live) => {
                matches!((live, snapshot_ms), (Some(live), Some(snapshot)) if snapshot > live)
            }
        }
    }
}

impl SessionHandler<OptionContractUpdate> for ContractMerger {
    fn on_event(&mut self, msg: MassiveMessage) -> Vec<OptionContractUpdate> {
        if !subscribed_to(&self.subscribed, &msg) {
            return Vec::new();
        }
        self.drop_expired();
        self.apply(msg).into_iter().collect()
    }

    fn on_subscriptions(&mut self, subscribed: &[String]) {
        self.subscribed = Patterns::new(subscribed);
    }

    /// A wildcard subscription accumulates one entry per contract in the
    /// chain, thousands per underlying if never pruned.
    fn on_unsubscribe(&mut self, removed: &[String], remaining: &HashSet<String>) {
        prune_symbols(&mut self.contracts, AssetClass::Options, removed, remaining);
    }
}

/// The session and the snapshot refresh fold into one merger, so a live event
/// keeps the greeks a refresh supplied.
type SharedMerger = Arc<std::sync::Mutex<ContractMerger>>;

fn lock(merger: &SharedMerger) -> std::sync::MutexGuard<'_, ContractMerger> {
    merger
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl SessionHandler<OptionContractUpdate> for SharedMerger {
    fn on_event(&mut self, msg: MassiveMessage) -> Vec<OptionContractUpdate> {
        lock(self).on_event(msg)
    }

    fn on_subscriptions(&mut self, subscribed: &[String]) {
        lock(self).on_subscriptions(subscribed);
    }

    fn on_unsubscribe(&mut self, removed: &[String], remaining: &HashSet<String>) {
        lock(self).on_unsubscribe(removed, remaining);
    }
}

impl ContractMerger {
    fn entry(&mut self, symbol: &str) -> Option<&mut Contract> {
        if !self.contracts.contains_key(symbol) {
            let parts = parse_contract_symbol(symbol)?;
            let contract = Contract {
                update: new_contract(symbol, &parts),
                quote: Origin::Snapshot,
                trade: Origin::Snapshot,
            };
            self.contracts.insert(symbol.to_string(), contract);
        }
        self.contracts.get_mut(symbol)
    }

    /// Once per exchange date, forget contracts that have expired.
    pub(crate) fn drop_expired(&mut self) {
        if let Some(today) = self.expiry.due() {
            drop_expired(&mut self.contracts, today);
        }
    }

    /// Merge one wire event into the contract's snapshot.
    pub(crate) fn apply(&mut self, msg: MassiveMessage) -> Option<OptionContractUpdate> {
        match msg {
            MassiveMessage::Trade(trade) => {
                let price = wire_price(AssetClass::Options, trade.p)?;
                let Contract {
                    update: contract,
                    trade: origin,
                    ..
                } = self.entry(trade.symbol()?)?;
                *origin = Origin::Live(trade.t);
                contract.last_price = Some(price);
                contract.last_size = trade.s.or(contract.last_size);
                if let Some(t) = trade.t {
                    contract.timestamp_ms = Some(t);
                }
                Some(contract.clone())
            }
            MassiveMessage::Quote(quote) => {
                let Contract {
                    update: contract,
                    quote: origin,
                    ..
                } = self.entry(quote.symbol()?)?;
                *origin = Origin::Live(quote.t);
                (contract.bid, contract.bid_size) = quote_side(
                    AssetClass::Options,
                    quote.bp,
                    quote.bs,
                    (contract.bid, contract.bid_size),
                );
                (contract.ask, contract.ask_size) = quote_side(
                    AssetClass::Options,
                    quote.ap,
                    quote.ask_size,
                    (contract.ask, contract.ask_size),
                );
                if let Some(t) = quote.t {
                    contract.timestamp_ms = Some(t);
                }
                Some(contract.clone())
            }
            _ => None,
        }
    }

    /// Fold a REST chain snapshot into the contract. The snapshot's quote and
    /// trade replace earlier snapshot values but never a newer live event, and
    /// a contract no subscription covers is skipped.
    pub(crate) fn merge_snapshot(
        &mut self,
        snapshot: &OptionsSnapshotDTO,
    ) -> Option<OptionContractUpdate> {
        let ticker = snapshot.details.as_ref()?.ticker.as_deref()?;
        if !self.subscribed.covers(ticker) {
            return None;
        }
        let update = snapshot_to_update(snapshot)?;
        let quote_ms = nanos_to_ms(snapshot.last_quote.as_ref().and_then(|q| q.last_updated));
        let trade_ms = nanos_to_ms(snapshot.last_trade.as_ref().and_then(|t| t.sip_timestamp));
        let Contract {
            update: contract,
            quote,
            trade,
        } = self.entry(&update.symbol)?;
        if quote.yields_to(quote_ms) {
            let last = snapshot.last_quote.as_ref();
            *quote = Origin::Snapshot;
            (contract.bid, contract.bid_size) = quote_side(
                AssetClass::Options,
                last.and_then(|q| q.bid),
                last.and_then(|q| q.bid_size),
                (contract.bid, contract.bid_size),
            );
            (contract.ask, contract.ask_size) = quote_side(
                AssetClass::Options,
                last.and_then(|q| q.ask),
                last.and_then(|q| q.ask_size),
                (contract.ask, contract.ask_size),
            );
        }
        if trade.yields_to(trade_ms) {
            let last = snapshot.last_trade.as_ref();
            *trade = Origin::Snapshot;
            (contract.last_price, contract.last_size) = quote_side(
                AssetClass::Options,
                last.and_then(|t| t.price),
                last.and_then(|t| t.size),
                (contract.last_price, contract.last_size),
            );
        }
        contract.strike = update.strike.or(contract.strike);
        contract.volume = update.volume.or(contract.volume);
        contract.open_interest = update.open_interest.or(contract.open_interest);
        contract.implied_volatility = update.implied_volatility.or(contract.implied_volatility);
        contract.greeks = update.greeks.or(contract.greeks.take());
        contract.timestamp_ms = contract.timestamp_ms.max(update.timestamp_ms);
        Some(contract.clone())
    }
}

/// Merge the snapshots of subscribed contracts; the rest of the chain is dropped.
///
/// Coverage is checked against the merger's own subscription patterns under
/// its lock, so an unsubscribe landing after the fetch read the set cannot
/// bring the chain back.
fn refresh_updates(
    merger: &SharedMerger,
    snapshots: &[OptionsSnapshotDTO],
) -> Vec<OptionContractUpdate> {
    let mut merger = lock(merger);
    snapshots
        .iter()
        .filter_map(|snapshot| merger.merge_snapshot(snapshot))
        .collect()
}

fn new_contract(symbol: &str, parts: &ContractParts) -> OptionContractUpdate {
    init!(OptionContractUpdate {
        symbol: symbol.to_string(),
        underlying_symbol: parts.underlying.clone(),
        expiration: Some(parts.expiration),
        strike: Some(parts.strike),
        option_type: Some(parts.option_type),
        ..Default::default()
    })
}

/// Underlyings to snapshot, derived from the live subscription set.
fn underlyings(symbols: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for symbol in symbols {
        let trimmed = symbol.trim_start_matches("O:").trim_end_matches('*');
        let root = parse_contract_symbol(&symbol)
            .map(|p| p.underlying)
            .unwrap_or_else(|| trimmed.to_uppercase());
        if !root.is_empty() && !seen.contains(&root) {
            seen.push(root);
        }
    }
    seen
}

/// Periodically fold greeks/IV/open interest from the REST chain snapshot
/// into the same broadcast channel the WebSocket feeds.
async fn refresh_snapshots(
    interval: Duration,
    subscriptions: Arc<RwLock<HashSet<String>>>,
    broadcast_tx: broadcast::Sender<OptionContractUpdate>,
    merger: SharedMerger,
) {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        lock(&merger).drop_expired();
        // Snapshot the set first: never hold the lock across the HTTP call.
        let subscribed: Vec<String> = subscriptions.read().await.iter().cloned().collect();

        // Independent HTTP calls: serialising them would make one refresh
        // tick take as long as the sum of every underlying's round-trip.
        let sender = &broadcast_tx;
        let merger = &merger;
        futures::stream::iter(underlyings(subscribed))
            .map(|underlying| async move {
                let chain = full_chain_snapshots(&underlying).await;
                (underlying, chain)
            })
            .buffer_unordered(SNAPSHOT_CONCURRENCY)
            .for_each(|(underlying, chain)| async move {
                match chain {
                    Ok(snapshots) => {
                        for update in refresh_updates(merger, &snapshots) {
                            let _ = sender.send(update);
                        }
                    }
                    Err(e) => warn!(target: log_target!(), "options snapshot refresh failed for {underlying}: {e}"),
                }
            })
            .await;
    }
}

fn nanos_to_ms(nanos: Option<i64>) -> Option<i64> {
    nanos.map(|nanos| nanos / 1_000_000)
}

/// Map a REST chain snapshot entry onto the live update shape.
pub(crate) fn snapshot_to_update(
    snapshot: &crate::adapters::massive::options::snapshots::OptionsSnapshotDTO,
) -> Option<OptionContractUpdate> {
    let details = snapshot.details.as_ref()?;
    let symbol = details.ticker.clone()?;
    let parts = parse_contract_symbol(&symbol)?;

    let quote = snapshot.last_quote.as_ref();
    let trade = snapshot.last_trade.as_ref();
    let (bid, bid_size) = quote_side(
        AssetClass::Options,
        quote.and_then(|q| q.bid),
        quote.and_then(|q| q.bid_size),
        (None, None),
    );
    let (ask, ask_size) = quote_side(
        AssetClass::Options,
        quote.and_then(|q| q.ask),
        quote.and_then(|q| q.ask_size),
        (None, None),
    );
    let (last_price, last_size) = quote_side(
        AssetClass::Options,
        trade.and_then(|t| t.price),
        trade.and_then(|t| t.size),
        (None, None),
    );
    let greeks = snapshot.greeks.as_ref().map(|g| {
        init!(Greeks {
            delta: g.delta,
            gamma: g.gamma,
            theta: g.theta,
            vega: g.vega,
        })
    });

    Some(init!(OptionContractUpdate {
        symbol: symbol,
        underlying_symbol: parts.underlying,
        expiration: Some(parts.expiration),
        strike: details.strike_price.or(Some(parts.strike)),
        option_type: Some(parts.option_type),
        bid,
        bid_size,
        ask,
        ask_size,
        last_price,
        last_size,
        volume: snapshot.day.as_ref().and_then(|d| d.volume),
        open_interest: snapshot.open_interest.map(|oi| oi as f64),
        implied_volatility: snapshot.implied_volatility,
        greeks: greeks.filter(|g| !g.is_empty()),
        timestamp_ms: nanos_to_ms(
            quote
                .and_then(|q| q.last_updated)
                .or_else(|| trade.and_then(|t| t.sip_timestamp)),
        ),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::massive::options::snapshots::{
        OptionsSnapshotDTO, full_chain_snapshots_at,
    };
    use crate::adapters::massive::websocket::parse_messages;

    fn event(frame: &str) -> MassiveMessage {
        parse_messages(frame).remove(0)
    }

    fn merger_for(patterns: &[&str]) -> SharedMerger {
        let merger = SharedMerger::default();
        let mut contracts = lock(&merger);
        contracts.on_subscriptions(&patterns.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        contracts.expiry.today = || chrono::NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
        drop(contracts);
        merger
    }

    #[test]
    fn parses_a_call_contract_symbol() {
        let parts = parse_contract_symbol("O:AAPL250117C00150000").expect("should parse");
        assert_eq!(parts.underlying, "AAPL");
        assert_eq!(parts.option_type, OptionType::Call);
        assert!((parts.strike - 150.0).abs() < 1e-9);
        assert_eq!(
            parts.expiration,
            chrono::NaiveDate::from_ymd_opt(2025, 1, 17).unwrap()
        );
    }

    #[test]
    fn parses_a_put_and_a_fractional_strike() {
        let parts = parse_contract_symbol("O:SPY261218P00512500").expect("should parse");
        assert_eq!(parts.underlying, "SPY");
        assert_eq!(parts.option_type, OptionType::Put);
        assert!((parts.strike - 512.5).abs() < 1e-9);
    }

    #[test]
    fn parses_without_the_o_prefix() {
        assert_eq!(
            parse_contract_symbol("AAPL250117C00150000")
                .unwrap()
                .underlying,
            "AAPL"
        );
    }

    #[test]
    fn rejects_malformed_symbols() {
        for bad in [
            "O:AAPL",
            "AAPL250117X00150000",
            "O:AAPL2501I7C00150000",
            "",
            "O:250117C00150000",
            "O:AAPLé50117C00150000",
        ] {
            assert!(
                parse_contract_symbol(bad).is_none(),
                "expected {bad} to be rejected"
            );
        }
    }

    #[test]
    fn quote_and_trade_merge_into_one_contract() {
        let mut merger = ContractMerger::default();
        merger.apply(event(
            r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":3.2,"bs":10,"ap":3.4,"as":12,"t":1}]"#,
        ));
        let update = merger
            .apply(event(
                r#"[{"ev":"T","sym":"O:AAPL250117C00150000","p":3.3,"s":5,"t":2}]"#,
            ))
            .expect("trade dropped");

        assert_eq!(update.underlying_symbol, "AAPL");
        assert_eq!(update.option_type, Some(OptionType::Call));
        assert_eq!(update.strike, Some(150.0));
        assert_eq!(update.bid, Some(3.2));
        assert_eq!(update.ask, Some(3.4));
        assert_eq!(update.last_price, Some(3.3));
        assert_eq!(update.timestamp_ms, Some(2));
    }

    #[test]
    fn a_zero_price_trade_is_ignored() {
        let mut merger = ContractMerger::default();
        merger.apply(event(
            r#"[{"ev":"T","sym":"O:AAPL250117C00150000","p":3.3,"s":5,"t":1}]"#,
        ));
        assert!(
            merger
                .apply(event(
                    r#"[{"ev":"T","sym":"O:AAPL250117C00150000","p":0,"s":2,"t":2}]"#,
                ))
                .is_none()
        );
        let contract = &merger.contracts["O:AAPL250117C00150000"];
        assert_eq!(contract.update.last_price, Some(3.3));
        assert_eq!(contract.update.last_size, Some(5.0));
        assert_eq!(contract.update.timestamp_ms, Some(1));
        assert!(matches!(contract.trade, Origin::Live(Some(1))));
    }

    #[test]
    fn a_zero_price_first_trade_creates_no_contract() {
        let mut merger = ContractMerger::default();
        assert!(
            merger
                .apply(event(
                    r#"[{"ev":"T","sym":"O:AAPL250117C00150000","p":0,"s":2,"t":1}]"#,
                ))
                .is_none()
        );
        assert!(merger.contracts.is_empty());
    }

    #[test]
    fn a_zero_quote_price_clears_that_side() {
        let mut merger = ContractMerger::default();
        merger.apply(event(
            r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":3.2,"bs":10,"ap":3.4,"as":12,"t":1}]"#,
        ));
        let update = merger
            .apply(event(
                r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":0,"bs":0,"ap":3.5,"as":4,"t":2}]"#,
            ))
            .expect("quote dropped");
        assert_eq!(update.bid, None);
        assert_eq!(update.bid_size, None);
        assert_eq!(update.ask, Some(3.5));
        assert_eq!(update.ask_size, Some(4.0));
    }

    #[test]
    fn unparsable_contract_symbols_are_skipped() {
        let mut merger = ContractMerger::default();
        assert!(
            merger
                .apply(event(
                    r#"[{"ev":"T","sym":"NOT-A-CONTRACT","p":1.0,"t":1}]"#
                ))
                .is_none()
        );
    }

    #[test]
    fn snapshot_supplies_greeks_and_open_interest() {
        let dto: OptionsSnapshotDTO = serde_json::from_value(serde_json::json!({
            "details": {"ticker": "O:AAPL250117C00150000", "strike_price": 150.0,
                        "contract_type": "call", "expiration_date": "2025-01-17"},
            "greeks": {"delta": 0.55, "gamma": 0.02, "theta": -0.03, "vega": 0.11},
            "implied_volatility": 0.28,
            "open_interest": 4200,
            "day": {"volume": 1500.0, "previous_close": 3.1},
            "last_quote": {"bid": 3.2, "ask": 3.4, "last_updated": 1705363200123456789_i64}
        }))
        .expect("fixture should deserialize");

        let update = snapshot_to_update(&dto).expect("snapshot dropped");
        assert_eq!(update.open_interest, Some(4200.0));
        assert_eq!(update.implied_volatility, Some(0.28));
        assert_eq!(update.greeks.unwrap().delta, Some(0.55));
        assert_eq!(update.volume, Some(1500.0));
        assert_eq!(update.timestamp_ms, Some(1_705_363_200_123));
    }

    #[test]
    fn snapshot_without_greeks_leaves_the_field_unset() {
        let dto: OptionsSnapshotDTO = serde_json::from_value(serde_json::json!({
            "details": {"ticker": "O:AAPL250117C00150000"}
        }))
        .expect("fixture should deserialize");
        assert!(snapshot_to_update(&dto).unwrap().greeks.is_none());
    }

    fn no_bid(nanos: i64) -> Vec<OptionsSnapshotDTO> {
        serde_json::from_value(serde_json::json!([{
            "details": {"ticker": "O:AAPL250117C00150000"},
            "last_quote": {"bid": 0, "bid_size": 0, "ask": 3.4, "ask_size": 12, "last_updated": nanos},
            "last_trade": {"price": 0, "size": 0, "sip_timestamp": nanos}
        }]))
        .unwrap()
    }

    #[test]
    fn a_zero_snapshot_price_has_no_value() {
        let update = snapshot_to_update(&no_bid(1_000_000_000)[0]).expect("snapshot dropped");
        assert_eq!(update.bid, None);
        assert_eq!(update.bid_size, None);
        assert_eq!(update.ask, Some(3.4));
        assert_eq!(update.last_price, None);
        assert_eq!(update.last_size, None);
    }

    #[test]
    fn a_newer_zero_snapshot_price_clears_the_live_side() {
        let merger = merger_for(&["O:AAPL250117C00150000"]);
        let mut handler = Arc::clone(&merger);
        handler.on_event(event(
            r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":3.2,"bs":10,"ap":3.4,"as":12,"t":1000}]"#,
        ));
        handler.on_event(event(
            r#"[{"ev":"T","sym":"O:AAPL250117C00150000","p":3.3,"s":5,"t":1000}]"#,
        ));
        let update = refresh_updates(&merger, &no_bid(2_000_000_000)).remove(0);
        assert_eq!(update.bid, None);
        assert_eq!(update.bid_size, None);
        assert_eq!(update.last_price, None);
        assert_eq!(update.last_size, None);
    }

    #[test]
    fn unsubscribing_an_underlying_evicts_its_whole_chain() {
        let mut merger = ContractMerger::default();
        merger.apply(event(
            r#"[{"ev":"T","sym":"O:AAPL250117C00150000","p":3.3,"t":1}]"#,
        ));
        merger.apply(event(
            r#"[{"ev":"T","sym":"O:SPY261218P00512500","p":1.1,"t":2}]"#,
        ));
        assert_eq!(merger.contracts.len(), 2);

        merger.on_unsubscribe(&["AAPL".to_string()], &HashSet::new());
        assert_eq!(
            merger.contracts.keys().collect::<Vec<_>>(),
            vec!["O:SPY261218P00512500"]
        );
    }

    #[test]
    fn unsubscribing_an_underlying_keeps_a_contract_still_subscribed() {
        let contract = "O:AAPL250117C00150000";
        let mut merger = ContractMerger::default();
        merger.on_subscriptions(&["O:AAPL*".to_string(), contract.to_string()]);
        let snapshot: OptionsSnapshotDTO = serde_json::from_value(serde_json::json!({
            "details": {"ticker": contract},
            "last_trade": {"price": 3.3, "size": 5, "sip_timestamp": 1_000_000_000_i64}
        }))
        .unwrap();
        merger.merge_snapshot(&snapshot);

        merger.on_subscriptions(&[contract.to_string()]);
        merger.on_unsubscribe(
            &["AAPL".to_string()],
            &HashSet::from([contract.to_string()]),
        );
        let update = merger
            .apply(event(
                r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":3.2,"ap":3.4,"t":2000}]"#,
            ))
            .unwrap();

        assert_eq!(update.last_price, Some(3.3));
    }

    #[test]
    fn a_refresh_that_read_the_set_before_an_unsubscribe_merges_nothing() {
        let merger = merger_for(&["O:AAPL*"]);
        lock(&merger).on_subscriptions(&[]);
        lock(&merger).on_unsubscribe(&["AAPL".to_string()], &HashSet::new());

        let updates = refresh_updates(&merger, &chain());

        assert!(updates.is_empty());
        assert!(lock(&merger).contracts.is_empty());
    }

    #[test]
    fn a_late_event_for_an_unsubscribed_chain_is_dropped() {
        let mut merger = ContractMerger::default();
        let quote = r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":3.2,"ap":3.4,"t":1}]"#;
        merger.on_subscriptions(&["O:AAPL*".to_string()]);
        merger.on_event(event(quote));
        assert_eq!(merger.contracts.len(), 1);
        merger.on_subscriptions(&[]);
        merger.on_unsubscribe(&["AAPL".to_string()], &HashSet::new());

        assert!(merger.on_event(event(quote)).is_empty());
        assert!(merger.contracts.is_empty());
    }

    #[test]
    fn expired_contracts_are_dropped_and_live_ones_kept() {
        let mut merger = ContractMerger::default();
        for symbol in [
            "O:SPY261224C00500000",
            "O:SPY261227C00500000",
            "O:SPY270115C00500000",
        ] {
            merger.apply(event(&format!(
                r#"[{{"ev":"T","sym":"{symbol}","p":1.0,"t":1}}]"#
            )));
        }

        merger.expiry.today = || chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        merger.drop_expired();

        let mut kept: Vec<&String> = merger.contracts.keys().collect();
        kept.sort();
        assert_eq!(kept, ["O:SPY261227C00500000", "O:SPY270115C00500000"]);
    }

    #[test]
    fn a_chain_without_a_refresh_drops_contracts_once_they_expire() {
        let mut merger = ContractMerger::default();
        merger.on_subscriptions(&["O:SPY*".to_string()]);
        merger.expiry.today = || chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let trade =
            |symbol: &str| event(&format!(r#"[{{"ev":"T","sym":"{symbol}","p":1.0,"t":1}}]"#));
        merger.on_event(trade("O:SPY261224C00500000"));
        merger.on_event(trade("O:SPY270115C00500000"));
        assert_eq!(merger.contracts.len(), 2);

        merger.expiry.today = || chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        merger.on_event(trade("O:SPY270115C00500000"));

        assert_eq!(
            merger.contracts.keys().collect::<Vec<_>>(),
            ["O:SPY270115C00500000"]
        );
    }

    fn chain() -> Vec<OptionsSnapshotDTO> {
        serde_json::from_value(serde_json::json!([
            {
                "details": {"ticker": "O:AAPL250117C00150000", "strike_price": 150.0},
                "greeks": {"delta": 0.55, "gamma": 0.02, "theta": -0.03, "vega": 0.11},
                "implied_volatility": 0.28,
                "open_interest": 4200,
                "last_quote": {"bid": 3.0, "ask": 3.6, "last_updated": 1705363200000000000_i64}
            },
            {
                "details": {"ticker": "O:AAPL250117P00150000", "strike_price": 150.0},
                "greeks": {"delta": -0.45},
                "open_interest": 3100
            }
        ]))
        .unwrap()
    }

    #[test]
    fn live_events_keep_the_greeks_a_refresh_supplied() {
        let merger = merger_for(&["O:AAPL250117C00150000"]);
        refresh_updates(&merger, &chain());

        let mut handler = Arc::clone(&merger);
        let update = handler
            .on_event(event(
                r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":3.2,"ap":3.4,"t":2}]"#,
            ))
            .remove(0);
        assert_eq!(update.greeks.unwrap().delta, Some(0.55));
        assert_eq!(update.implied_volatility, Some(0.28));
        assert_eq!(update.open_interest, Some(4200.0));
        assert_eq!(update.bid, Some(3.2));
    }

    #[test]
    fn a_refresh_keeps_live_quotes_and_skips_unsubscribed_contracts() {
        let merger = merger_for(&["O:AAPL250117C00150000"]);
        let mut handler = Arc::clone(&merger);
        handler.on_event(event(
            r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":3.2,"ap":3.4,"t":1705363260000}]"#,
        ));

        let updates = refresh_updates(&merger, &chain());
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].symbol, "O:AAPL250117C00150000");
        assert_eq!(updates[0].bid, Some(3.2));
        assert_eq!(updates[0].ask, Some(3.4));
        assert_eq!(updates[0].timestamp_ms, Some(1_705_363_260_000));
        assert_eq!(updates[0].greeks.as_ref().unwrap().delta, Some(0.55));

        lock(&merger).on_subscriptions(&["O:AAPL*".to_string()]);
        let whole_chain = refresh_updates(&merger, &chain());
        assert_eq!(whole_chain.len(), 2);
    }

    fn quoted(bid: f64, nanos: i64) -> Vec<OptionsSnapshotDTO> {
        serde_json::from_value(serde_json::json!([{
            "details": {"ticker": "O:AAPL250117C00150000"},
            "last_quote": {"bid": bid, "last_updated": nanos}
        }]))
        .unwrap()
    }

    #[test]
    fn a_newer_refresh_replaces_snapshot_quotes_but_not_newer_live_ones() {
        let merger = merger_for(&["O:AAPL250117C00150000"]);
        let refresh = |bid: f64, nanos: i64| refresh_updates(&merger, &quoted(bid, nanos))[0].bid;

        assert_eq!(refresh(3.0, 1_000_000_000), Some(3.0));
        assert_eq!(refresh(2.5, 2_000_000_000), Some(2.5));

        let mut handler = Arc::clone(&merger);
        handler.on_event(event(
            r#"[{"ev":"Q","sym":"O:AAPL250117C00150000","bp":2.7,"t":3000}]"#,
        ));
        assert_eq!(refresh(2.6, 2_500_000_000), Some(2.7));
        assert_eq!(refresh(2.8, 4_000_000_000), Some(2.8));
    }

    #[test]
    fn underlyings_dedupe_across_wildcards_and_contracts() {
        let roots = underlyings(vec![
            "O:AAPL*".to_string(),
            "AAPL".to_string(),
            "O:AAPL250117C00150000".to_string(),
            "O:SPY*".to_string(),
        ]);
        assert_eq!(roots, vec!["AAPL", "SPY"]);
    }

    #[test]
    fn subscription_keys_fold_case_like_the_connected_session() {
        let source = MassiveOptionsSource::new(None);
        assert_eq!(source.subscription_key(" o:aapl*"), "O:AAPL*");
    }

    #[tokio::test]
    async fn a_refresh_drops_an_underlying_unsubscribed_during_the_fetch() {
        let subscriptions = Arc::new(RwLock::new(HashSet::from(["O:AAPL*".to_string()])));
        let mut server = mockito::Server::new_async().await;
        let during_fetch = Arc::clone(&subscriptions);
        let merger = merger_for(&["O:AAPL*"]);
        let session = Arc::clone(&merger);
        let (cleared_tx, cleared_rx) = std::sync::mpsc::channel();
        server
            .mock("GET", "/v3/snapshot/options/AAPL")
            .match_query(mockito::Matcher::Any)
            .with_body_from_request(move |_| {
                loop {
                    if let Ok(mut subscribed) = during_fetch.try_write() {
                        subscribed.clear();
                        lock(&session).on_subscriptions(&[]);
                        break;
                    }
                    std::thread::yield_now();
                }
                cleared_tx.send(()).unwrap();
                serde_json::json!({
                    "status": "OK",
                    "results": [{
                        "details": {"ticker": "O:AAPL250117C00150000"},
                        "greeks": {"delta": 0.55}
                    }]
                })
                .to_string()
                .into()
            })
            .create_async()
            .await;
        let mut key = finance_query_base::support::keys::ScopedKey::new(
            "test-key".into(),
            Duration::from_secs(5),
        );
        key.base_url = Some(server.url());
        let keys = Arc::new(finance_query_base::support::keys::KeyMap::from([(
            "massive", key,
        )]));
        let (tx, mut rx) = broadcast::channel(16);

        let refresh = tokio::spawn(finance_query_base::support::keys::scope(
            keys,
            refresh_snapshots(
                Duration::from_secs(3600),
                Arc::clone(&subscriptions),
                tx,
                merger,
            ),
        ));
        tokio::task::spawn_blocking(move || cleared_rx.recv_timeout(Duration::from_secs(30)))
            .await
            .unwrap()
            .unwrap();
        let received = tokio::time::timeout(Duration::from_millis(500), rx.recv()).await;
        refresh.abort();

        assert!(received.is_err(), "{received:?}");
        assert!(subscriptions.read().await.is_empty());
    }

    #[tokio::test]
    async fn a_refresh_reads_contracts_past_the_first_page() {
        let mut server = mockito::Server::new_async().await;
        let path = "/v3/snapshot/options/AAPL";
        let page = |ticker: &str, next_url: Option<String>| {
            serde_json::json!({
                "status": "OK",
                "results": [{
                    "details": {"ticker": ticker},
                    "greeks": {"delta": 0.55},
                    "open_interest": 4200
                }],
                "next_url": next_url
            })
            .to_string()
        };
        server
            .mock("GET", path)
            .match_query(mockito::Matcher::UrlEncoded("cursor".into(), "p2".into()))
            .with_body(page("O:AAPL270115C00150000", None))
            .create_async()
            .await;
        server
            .mock("GET", path)
            .match_query(mockito::Matcher::Any)
            .with_body(page(
                "O:AAPL250117C00150000",
                Some(format!("{}{path}?cursor=p2", server.url())),
            ))
            .create_async()
            .await;

        let snapshots = full_chain_snapshots_at(&server.url(), "AAPL")
            .await
            .unwrap();
        let updates = refresh_updates(&merger_for(&["O:AAPL270115C00150000"]), &snapshots);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].symbol, "O:AAPL270115C00150000");
        assert_eq!(updates[0].open_interest, Some(4200.0));
    }
}
