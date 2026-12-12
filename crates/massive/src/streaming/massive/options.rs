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

use crate::adapters::massive::options::snapshots::options_chain_snapshot;
use crate::adapters::massive::websocket::MassiveMessage;
use finance_query_base::init;
use finance_query_base::support::streaming::options::{Greeks, OptionContractUpdate};
use finance_query_base::support::streaming::source::{Ready, StreamCommand, StreamSource};
use finance_query_base::support::streaming::update::OptionType;

use super::{AssetClass, AssetClassExt, SessionHandler, prune_symbols, run_massive_session};

/// Concurrent chain snapshots per refresh tick — Massive's own rate limiter
/// still paces the requests.
const SNAPSHOT_CONCURRENCY: usize = 8;

/// Contract metadata decoded from an OCC symbol.
#[derive(Clone, Debug, PartialEq)]
struct ContractParts {
    underlying: String,
    expiration: i64,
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
    if body.len() < 16 {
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
    let expiration = chrono::NaiveDate::from_ymd_opt(year, month, day)?
        .and_hms_opt(0, 0, 0)?
        .and_utc()
        .timestamp();

    Some(ContractParts {
        underlying: underlying.to_string(),
        expiration,
        option_type,
        strike: strike.parse::<f64>().ok()? / 1000.0,
    })
}

/// Live options-chain source backed by Massive's options cluster.
pub(crate) struct MassiveOptionsSource {
    greeks_refresh: Option<Duration>,
}

impl MassiveOptionsSource {
    pub(crate) fn new(greeks_refresh: Option<Duration>) -> Self {
        Self { greeks_refresh }
    }
}

#[async_trait::async_trait]
impl StreamSource<OptionContractUpdate> for MassiveOptionsSource {
    fn id(&self) -> &'static str {
        "massive-options"
    }

    async fn run_session(
        &self,
        subscriptions: &Arc<RwLock<HashSet<String>>>,
        broadcast_tx: &broadcast::Sender<OptionContractUpdate>,
        command_rx: &mut mpsc::Receiver<StreamCommand>,
        ready: &mut Ready,
    ) -> Result<()> {
        let refresh = self.greeks_refresh.map(|interval| {
            tokio::spawn(refresh_snapshots(
                interval,
                Arc::clone(subscriptions),
                broadcast_tx.clone(),
            ))
        });

        let result = run_massive_session(
            AssetClass::Options,
            AssetClass::Options.price_channels(),
            subscriptions,
            broadcast_tx,
            command_rx,
            ready,
            ContractMerger::default(),
        )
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
    contracts: HashMap<String, OptionContractUpdate>,
}

impl SessionHandler<OptionContractUpdate> for ContractMerger {
    fn on_event(&mut self, msg: MassiveMessage) -> Vec<OptionContractUpdate> {
        self.apply(msg).into_iter().collect()
    }

    /// A wildcard subscription accumulates one entry per contract in the
    /// chain — thousands per underlying if never pruned.
    fn on_unsubscribe(&mut self, removed: &[String]) {
        prune_symbols(&mut self.contracts, AssetClass::Options, removed);
    }
}

impl ContractMerger {
    fn entry(&mut self, symbol: &str) -> Option<&mut OptionContractUpdate> {
        if !self.contracts.contains_key(symbol) {
            let parts = parse_contract_symbol(symbol)?;
            self.contracts
                .insert(symbol.to_string(), new_contract(symbol, &parts));
        }
        self.contracts.get_mut(symbol)
    }

    /// Merge one wire event into the contract's snapshot.
    pub(crate) fn apply(&mut self, msg: MassiveMessage) -> Option<OptionContractUpdate> {
        match msg {
            MassiveMessage::Trade(trade) => {
                let contract = self.entry(trade.symbol()?)?;
                contract.last_price = trade.p.or(contract.last_price);
                contract.last_size = trade.s.or(contract.last_size);
                if let Some(t) = trade.t {
                    contract.timestamp_ms = Some(t);
                }
                Some(contract.clone())
            }
            MassiveMessage::Quote(quote) => {
                let contract = self.entry(quote.symbol()?)?;
                contract.bid = quote.bp.or(contract.bid);
                contract.ask = quote.ap.or(contract.ask);
                contract.bid_size = quote.bs.or(contract.bid_size);
                contract.ask_size = quote.ask_size.or(contract.ask_size);
                if let Some(t) = quote.t {
                    contract.timestamp_ms = Some(t);
                }
                Some(contract.clone())
            }
            _ => None,
        }
    }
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
) {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        // Snapshot the set first — never hold the lock across the HTTP call.
        let subscribed: Vec<String> = subscriptions.read().await.iter().cloned().collect();

        // Independent HTTP calls — serialising them would make one refresh
        // tick take as long as the sum of every underlying's round-trip.
        let sender = &broadcast_tx;
        futures::stream::iter(underlyings(subscribed))
            .map(|underlying| async move {
                let page = options_chain_snapshot(&underlying, &[("limit", "250")]).await;
                (underlying, page)
            })
            .buffer_unordered(SNAPSHOT_CONCURRENCY)
            .for_each(|(underlying, page)| async move {
                match page {
                    Ok(page) => {
                        for update in page
                            .results
                            .unwrap_or_default()
                            .iter()
                            .filter_map(snapshot_to_update)
                        {
                            let _ = sender.send(update);
                        }
                    }
                    Err(e) => warn!(target: log_target!(), "options snapshot refresh failed for {underlying}: {e}"),
                }
            })
            .await;
    }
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
        bid: quote.and_then(|q| q.bid),
        bid_size: quote.and_then(|q| q.bid_size),
        ask: quote.and_then(|q| q.ask),
        ask_size: quote.and_then(|q| q.ask_size),
        last_price: trade.and_then(|t| t.price),
        last_size: trade.and_then(|t| t.size),
        volume: snapshot.day.as_ref().and_then(|d| d.volume),
        open_interest: snapshot.open_interest.map(|oi| oi as f64),
        implied_volatility: snapshot.implied_volatility,
        greeks: greeks.filter(|g| !g.is_empty()),
        timestamp_ms: quote
            .and_then(|q| q.last_updated)
            .or_else(|| trade.and_then(|t| t.sip_timestamp))
            .map(|nanos| nanos / 1_000_000),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::massive::options::snapshots::OptionsSnapshotDTO;
    use crate::adapters::massive::websocket::parse_messages;

    fn event(frame: &str) -> MassiveMessage {
        parse_messages(frame).remove(0)
    }

    #[test]
    fn parses_a_call_contract_symbol() {
        let parts = parse_contract_symbol("O:AAPL250117C00150000").expect("should parse");
        assert_eq!(parts.underlying, "AAPL");
        assert_eq!(parts.option_type, OptionType::Call);
        assert!((parts.strike - 150.0).abs() < 1e-9);
        // 2025-01-17T00:00:00Z
        assert_eq!(parts.expiration, 1737072000);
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
            "day": {"v": 1500.0},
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

        merger.on_unsubscribe(&["AAPL".to_string()]);
        assert_eq!(
            merger.contracts.keys().collect::<Vec<_>>(),
            vec!["O:SPY261218P00512500"]
        );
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
}
