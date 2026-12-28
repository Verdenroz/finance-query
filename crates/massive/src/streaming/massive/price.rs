//! Massive-backed [`PriceUpdate`] sources, one per asset class.
//!
//! Trades, quotes and aggregates arrive as separate events; the merger keeps
//! the last snapshot per symbol so subscribers always see a complete tick
//! rather than a partial one.

use finance_query_base::error::Result;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tokio::sync::{RwLock, broadcast, mpsc};

use crate::adapters::massive::websocket::MassiveMessage;
use finance_query_base::init;
use finance_query_base::support::streaming::source::{Ready, StreamCommand, StreamSource};
use finance_query_base::support::streaming::update::{PriceUpdate, QuoteType};

use super::{
    AssetClass, AssetClassExt, BuilderKey, Patterns, SessionHandler, prune_symbols, quote_side,
    run_massive_session, subscribed_to, wire_price, with_dashes,
};

/// Real-time price source backed by one Massive cluster.
pub struct MassivePriceSource {
    class: AssetClass,
    key: BuilderKey,
}

impl MassivePriceSource {
    pub fn new(class: AssetClass) -> Self {
        Self {
            class,
            key: BuilderKey::capture(),
        }
    }
}

#[async_trait::async_trait]
impl StreamSource<PriceUpdate> for MassivePriceSource {
    fn id(&self) -> &'static str {
        self.class.label()
    }

    fn subscription_key(&self, symbol: &str) -> String {
        super::subscription_key(self.class, symbol)
    }

    async fn run_session(
        &self,
        subscriptions: &Arc<RwLock<HashSet<String>>>,
        broadcast_tx: &broadcast::Sender<PriceUpdate>,
        command_rx: &mut mpsc::Receiver<StreamCommand>,
        ready: &mut Ready,
    ) -> Result<()> {
        self.key
            .scope(run_massive_session(
                self.class,
                self.class.price_channels(),
                subscriptions,
                broadcast_tx,
                command_rx,
                ready,
                PriceMerger::new(self.class),
            ))
            .await
    }
}

/// Folds per-event Massive messages into one snapshot per symbol.
pub(crate) struct PriceMerger {
    class: AssetClass,
    quote_type: QuoteType,
    snapshots: HashMap<String, PriceUpdate>,
    /// Symbols that have printed a trade; until then quotes set the price.
    traded: HashSet<String>,
    /// Wire symbols the session subscribes; events for any other symbol are
    /// late arrivals from an unsubscribe and must not recreate state.
    subscribed: Patterns,
    /// Exact wire symbol to the subscription keys that asked for it, so an
    /// update carries the caller's spelling (`SPX` for `I:SPX`).
    spellings: HashMap<String, Vec<String>>,
}

impl SessionHandler<PriceUpdate> for PriceMerger {
    fn on_event(&mut self, msg: MassiveMessage) -> Vec<PriceUpdate> {
        if !subscribed_to(&self.subscribed, &msg) {
            return Vec::new();
        }
        let Some(update) = self.apply(msg) else {
            return Vec::new();
        };
        match with_dashes(&update.symbol, |wire| self.spellings.get(wire)) {
            Some(keys) if !(keys.len() == 1 && keys[0] == update.symbol) => keys
                .iter()
                .map(|key| {
                    let mut spelled = update.clone();
                    spelled.symbol.clone_from(key);
                    spelled
                })
                .collect(),
            _ => vec![update],
        }
    }

    fn on_subscriptions(&mut self, subscribed: &[String]) {
        self.subscribed = Patterns::new(subscribed);
    }

    fn on_subscription_keys(&mut self, keys: &[String]) {
        let mut spellings: HashMap<String, Vec<String>> = HashMap::new();
        for key in keys {
            let wire = self.class.wire_symbol(key);
            if !wire.ends_with('*') {
                spellings.entry(wire).or_default().push(key.clone());
            }
        }
        self.spellings = spellings;
    }

    fn on_unsubscribe(&mut self, removed: &[String], remaining: &HashSet<String>) {
        prune_symbols(&mut self.snapshots, self.class, removed, remaining);
        let snapshots = &self.snapshots;
        self.traded.retain(|symbol| snapshots.contains_key(symbol));
    }
}

impl PriceMerger {
    pub(crate) fn new(class: AssetClass) -> Self {
        Self {
            class,
            quote_type: match class {
                AssetClass::Stocks => QuoteType::Equity,
                AssetClass::Options => QuoteType::Option,
                AssetClass::Forex => QuoteType::Currency,
                AssetClass::Crypto => QuoteType::Cryptocurrency,
                AssetClass::Futures => QuoteType::Future,
                AssetClass::Indices => QuoteType::Index,
                _ => QuoteType::Unknown,
            },
            snapshots: HashMap::new(),
            traded: HashSet::new(),
            subscribed: Patterns::default(),
            spellings: HashMap::new(),
        }
    }

    /// Snapshot for `symbol`, created on first sight.
    ///
    /// Keyed by `&str` so a cache hit costs no allocation; borrowck needs the
    /// second lookup to hand back the mutable borrow.
    fn entry(&mut self, symbol: &str) -> Option<&mut PriceUpdate> {
        if !self.snapshots.contains_key(symbol) {
            let update = init!(PriceUpdate {
                symbol: symbol.to_string(),
                currency: Some(default_currency(symbol).to_string()),
                quote_type: self.quote_type,
                ..PriceUpdate::default()
            });
            self.snapshots.insert(symbol.to_string(), update);
        }
        self.snapshots.get_mut(symbol)
    }

    /// Merge one event, returning the updated snapshot when it carried a price.
    pub(crate) fn apply(&mut self, msg: MassiveMessage) -> Option<PriceUpdate> {
        let class = self.class;
        match msg {
            MassiveMessage::Trade(trade) => {
                let price = wire_price(class, trade.p)?;
                let symbol = trade.symbol()?;
                if !self.traded.contains(symbol) {
                    self.traded.insert(symbol.to_string());
                }
                let snapshot = self.entry(symbol)?;
                snapshot.price = Some(price);
                snapshot.last_size = trade.s.or(snapshot.last_size);
                if let Some(x) = trade.x {
                    snapshot.exchange = Some(x.to_string());
                }
                if let Some(t) = trade.t {
                    snapshot.timestamp_ms = Some(t);
                }
                recompute_change(snapshot);
                Some(snapshot.clone())
            }
            MassiveMessage::Quote(quote) => {
                // Only the stocks cluster documents an omitted side as no bid or offer.
                let omitted_is_empty = class == AssetClass::Stocks;
                let symbol = quote.symbol()?;
                let traded = self.traded.contains(symbol);
                let snapshot = self.entry(symbol)?;
                let side = |price: Option<f64>, size, last| match price {
                    None if omitted_is_empty => (None, None),
                    price => quote_side(class, price, size, last),
                };
                (snapshot.bid, snapshot.bid_size) =
                    side(quote.bp, quote.bs, (snapshot.bid, snapshot.bid_size));
                (snapshot.ask, snapshot.ask_size) =
                    side(quote.ap, quote.ask_size, (snapshot.ask, snapshot.ask_size));
                if let Some(t) = quote.t {
                    snapshot.timestamp_ms = Some(t);
                }
                if !traded
                    && wire_price(class, quote.bp).is_some()
                    && wire_price(class, quote.ap).is_some()
                {
                    snapshot.price = midpoint(snapshot);
                    recompute_change(snapshot);
                }
                Some(snapshot.clone())
            }
            MassiveMessage::ForexQuote(quote) => {
                let snapshot = self.entry(quote.p.as_deref()?)?;
                snapshot.bid = wire_price(class, quote.b);
                snapshot.ask = wire_price(class, quote.a);
                if let Some(t) = quote.t {
                    snapshot.timestamp_ms = Some(t);
                }
                snapshot.price = midpoint(snapshot).or(snapshot.price);
                recompute_change(snapshot);
                Some(snapshot.clone())
            }
            MassiveMessage::Aggregate(agg) => {
                let snapshot = self.entry(agg.symbol()?)?;
                snapshot.price = wire_price(class, agg.c).or(snapshot.price);
                snapshot.open_price = agg
                    .op
                    .map_or(snapshot.open_price, |op| wire_price(class, Some(op)));
                snapshot.day_high = extreme(snapshot.day_high, wire_price(class, agg.h), f64::max);
                snapshot.day_low = extreme(snapshot.day_low, wire_price(class, agg.l), f64::min);
                snapshot.day_volume = agg.av.or(snapshot.day_volume);
                if let Some(e) = agg.e {
                    snapshot.timestamp_ms = Some(e);
                }
                recompute_change(snapshot);
                Some(snapshot.clone())
            }
            MassiveMessage::IndexValue(index) => {
                let snapshot = self.entry(index.ticker.as_deref()?)?;
                snapshot.price = wire_price(class, index.val).or(snapshot.price);
                if let Some(t) = index.t {
                    snapshot.timestamp_ms = Some(t);
                }
                recompute_change(snapshot);
                Some(snapshot.clone())
            }
            _ => None,
        }
    }
}

/// Intraday change against the official open. Massive's real-time feed carries
/// no previous close, so that field stays absent.
fn recompute_change(snapshot: &mut PriceUpdate) {
    let change = snapshot
        .price
        .zip(snapshot.open_price)
        .map(|(price, open)| price - open);
    snapshot.change = change;
    snapshot.change_percent = change
        .zip(snapshot.open_price.filter(|open| *open > 0.0))
        .map(|(change, open)| change / open * 100.0);
}

fn midpoint(snapshot: &PriceUpdate) -> Option<f64> {
    Some((snapshot.bid? + snapshot.ask?) / 2.0)
}

fn extreme(current: Option<f64>, next: Option<f64>, pick: fn(f64, f64) -> f64) -> Option<f64> {
    match (current, next) {
        (Some(current), Some(next)) => Some(pick(current, next)),
        (current, next) => current.or(next),
    }
}

/// Quote currency for pair-shaped symbols (`BTC-USD`, `BTC-USDT`, `EUR/USD`);
/// USD for a bare symbol.
fn default_currency(symbol: &str) -> &str {
    symbol
        .rsplit_once(['-', '/'])
        .map_or("USD", |(_, quote)| quote)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::massive::websocket::parse_messages;

    fn events(frame: &str) -> Vec<MassiveMessage> {
        parse_messages(frame)
    }

    #[test]
    fn trade_then_quote_merge_into_one_snapshot() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"T","sym":"AAPL","p":186.19,"s":100,"x":4,"t":1705363200000},
                        {"ev":"Q","sym":"AAPL","bp":186.18,"bs":2,"ap":186.25,"as":3,"t":1705363200001}]"#;

        let mut last = None;
        for msg in events(frame) {
            last = merger.apply(msg);
        }

        let snapshot = last.expect("no snapshot emitted");
        assert_eq!(snapshot.symbol, "AAPL");
        assert_eq!(snapshot.price, Some(186.19), "trade price kept");
        assert_eq!(snapshot.bid, Some(186.18));
        assert_eq!(snapshot.ask, Some(186.25));
        assert_eq!(snapshot.quote_type, QuoteType::Equity);
        assert_eq!(snapshot.timestamp_ms, Some(1705363200001));
    }

    #[test]
    fn crypto_events_key_off_pair() {
        let mut merger = PriceMerger::new(AssetClass::Crypto);
        let frame = r#"[{"ev":"XT","pair":"BTC-USD","p":65000.5,"s":0.25,"t":1705363200000}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("crypto trade dropped");
        assert_eq!(snapshot.symbol, "BTC-USD");
        assert_eq!(snapshot.quote_type, QuoteType::Cryptocurrency);
        assert_eq!(snapshot.currency.as_deref(), Some("USD"));
    }

    #[test]
    fn a_pair_reports_its_quote_currency_whatever_its_length() {
        let mut merger = PriceMerger::new(AssetClass::Crypto);
        let frame = r#"[{"ev":"XT","pair":"BTC-USDT","p":65000.5,"s":0.25,"t":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("crypto trade dropped");
        assert_eq!(snapshot.currency.as_deref(), Some("USDT"));
        assert_eq!(default_currency("EUR/USD"), "USD");
        assert_eq!(default_currency("AAPL"), "USD");
    }

    #[test]
    fn forex_quote_produces_a_midpoint_price() {
        let mut merger = PriceMerger::new(AssetClass::Forex);
        let frame = r#"[{"ev":"C","p":"EUR/USD","a":1.0902,"b":1.0898,"x":48,"t":1705363200000}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("forex quote dropped");
        assert_eq!(snapshot.symbol, "EUR/USD");
        assert!(snapshot.price.is_some_and(|p| (p - 1.09).abs() < 0.001));
        assert_eq!(snapshot.quote_type, QuoteType::Currency);
    }

    #[test]
    fn aggregate_fills_ohlcv_and_intraday_change() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"AM","sym":"AAPL","op":100.0,"o":104.0,"h":110.0,"l":95.0,"c":105.0,"v":1500,"av":90000,"s":1,"e":2}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("aggregate dropped");
        assert_eq!(snapshot.day_volume, Some(90000.0));
        assert_eq!(snapshot.open_price, Some(100.0));
        assert_eq!(snapshot.day_high, Some(110.0));
        assert_eq!(snapshot.day_low, Some(95.0));
        assert_eq!(snapshot.change, Some(5.0));
        assert_eq!(snapshot.change_percent, Some(5.0));
    }

    #[test]
    fn day_fields_come_from_the_documented_day_totals() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"AM","sym":"GTE","v":4110,"av":9470157,"op":0.4372,"vw":0.4488,"o":0.4488,
            "c":0.4486,"h":0.4489,"l":0.4486,"a":0.4352,"z":685,"s":1610144640000,"e":1610144700000}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("aggregate dropped");
        assert_eq!(snapshot.day_volume, Some(9470157.0));
        assert_eq!(snapshot.open_price, Some(0.4372));
    }

    #[test]
    fn forex_bars_carry_no_day_volume_or_open() {
        let mut merger = PriceMerger::new(AssetClass::Forex);
        let frame = r#"[{"ev":"CA","pair":"USD/EUR","o":0.8687,"c":0.86889,"h":0.86889,"l":0.8686,"v":20,"s":1539145740000}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("aggregate dropped");
        assert_eq!(snapshot.price, Some(0.86889));
        assert_eq!(snapshot.day_volume, None);
        assert_eq!(snapshot.open_price, None);
        assert_eq!(snapshot.change, None);
    }

    #[test]
    fn later_aggregates_widen_the_day_range() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"AM","sym":"AAPL","h":110.0,"l":95.0},
                        {"ev":"AM","sym":"AAPL","h":105.0,"l":90.0}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("aggregate dropped");
        assert_eq!(snapshot.day_high, Some(110.0));
        assert_eq!(snapshot.day_low, Some(90.0));
    }

    #[test]
    fn fields_the_feed_never_sends_stay_absent() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"T","sym":"AAPL","p":186.19,"s":100,"t":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("trade dropped");
        assert_eq!(snapshot.market_hours, None);
        assert_eq!(snapshot.previous_close, None);
        assert_eq!(snapshot.bid, None);
        assert_eq!(snapshot.change_percent, None);
        assert_eq!(snapshot.price_hint, None);
        assert_eq!(snapshot.market_cap, None);

        let json = serde_json::to_value(&snapshot).unwrap();
        for key in [
            "marketHours",
            "previousClose",
            "bid",
            "dayHigh",
            "marketCap",
        ] {
            assert!(json.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn one_sided_quote_leaves_price_absent() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"Q","sym":"AAPL","bp":186.18,"bs":2,"t":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("quote dropped");
        assert_eq!(snapshot.price, None);
        let json = serde_json::to_value(&snapshot).unwrap();
        assert!(json.get("price").is_none());
    }

    #[test]
    fn a_zero_quote_price_clears_that_side() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"Q","sym":"MSFT","bx":4,"bp":114.125,"bs":100,"ax":7,"ap":114.128,"as":160,"t":1},
                        {"ev":"Q","sym":"MSFT","bp":0,"bs":0,"ap":114.13,"as":120,"t":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("quote dropped");
        assert_eq!(snapshot.bid, None);
        assert_eq!(snapshot.bid_size, None);
        assert_eq!(snapshot.ask, Some(114.13));
        assert_eq!(snapshot.ask_size, Some(120.0));
    }

    #[test]
    fn zero_first_quote_prices_stay_absent() {
        let mut merger = PriceMerger::new(AssetClass::Crypto);
        let frame = r#"[{"ev":"XQ","pair":"BTC-USD","bp":0,"bs":0,"ap":0,"as":0,"t":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("quote dropped");
        assert_eq!(snapshot.bid, None);
        assert_eq!(snapshot.ask, None);
        assert_eq!(snapshot.price, None);
    }

    #[test]
    fn zero_forex_quote_prices_stay_absent() {
        let mut merger = PriceMerger::new(AssetClass::Forex);
        let frame = r#"[{"ev":"C","p":"EUR/USD","a":0,"b":1.0898,"x":48,"t":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("forex quote dropped");
        assert_eq!(snapshot.ask, None);
        assert_eq!(snapshot.bid, Some(1.0898));
    }

    #[test]
    fn negative_futures_prices_are_kept() {
        let mut merger = PriceMerger::new(AssetClass::Futures);
        let frame = r#"[{"ev":"Q","sym":"CLK0","bp":-38.0,"bs":2,"ap":-37.5,"as":3,"t":1},
                        {"ev":"T","sym":"CLK0","p":-37.63,"s":1,"t":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("futures events dropped");
        assert_eq!(snapshot.bid, Some(-38.0));
        assert_eq!(snapshot.ask, Some(-37.5));
        assert_eq!(snapshot.price, Some(-37.63));
    }

    #[test]
    fn a_one_sided_forex_quote_keeps_the_price_and_clears_the_other_side() {
        let mut merger = PriceMerger::new(AssetClass::Forex);
        let frame = r#"[{"ev":"C","p":"EUR/USD","a":1.0902,"b":1.0898,"x":48,"t":1},
                        {"ev":"C","p":"EUR/USD","a":0,"b":1.0950,"x":48,"t":2},
                        {"ev":"C","p":"EUR/USD","b":1.0960,"x":48,"t":3}]"#;
        let snapshots: Vec<PriceUpdate> = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .collect();
        for snapshot in &snapshots[1..] {
            assert!(snapshot.price.is_some_and(|p| (p - 1.09).abs() < 1e-9));
            assert_eq!(snapshot.ask, None);
        }
        assert_eq!(snapshots[2].bid, Some(1.0960));
    }

    #[test]
    fn a_zero_official_open_clears_the_change() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"AM","sym":"AAPL","op":180.0,"c":186.0,"av":100,"e":1},
                        {"ev":"AM","sym":"AAPL","op":0,"c":187.0,"av":200,"e":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("aggregate dropped");
        assert_eq!(snapshot.price, Some(187.0));
        assert_eq!(snapshot.open_price, None);
        assert_eq!(snapshot.change, None);
        assert_eq!(snapshot.change_percent, None);
    }

    #[test]
    fn an_omitted_stock_quote_side_is_cleared() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"Q","sym":"MSFT","bx":4,"bp":114.125,"bs":100,"ax":7,"ap":114.128,"as":160,"t":1},
                        {"ev":"Q","sym":"MSFT","bx":4,"bp":114.12,"bs":90,"t":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("quote dropped");
        assert_eq!(snapshot.bid, Some(114.12));
        assert_eq!(snapshot.ask, None);
        assert_eq!(snapshot.ask_size, None);
    }

    #[test]
    fn an_omitted_crypto_quote_side_keeps_its_value() {
        let mut merger = PriceMerger::new(AssetClass::Crypto);
        let frame = r#"[{"ev":"XQ","pair":"BTC-USD","bp":65000.0,"bs":1.5,"ap":65001.0,"as":2.0,"t":1},
                        {"ev":"XQ","pair":"BTC-USD","bp":64999.0,"bs":1.0,"t":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("quote dropped");
        assert_eq!(snapshot.bid, Some(64999.0));
        assert_eq!(snapshot.ask, Some(65001.0));
        assert_eq!(snapshot.ask_size, Some(2.0));
    }

    #[test]
    fn quotes_own_the_price_until_the_first_trade() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"Q","sym":"MSFT","bp":100.0,"bs":1,"ap":101.0,"as":1,"t":1},
                        {"ev":"Q","sym":"MSFT","bp":101.0,"bs":1,"ap":102.0,"as":1,"t":2},
                        {"ev":"Q","sym":"MSFT","bp":101.5,"bs":1,"t":3},
                        {"ev":"T","sym":"MSFT","p":101.2,"s":10,"t":4},
                        {"ev":"Q","sym":"MSFT","bp":101.5,"bs":1,"ap":102.5,"as":1,"t":5}]"#;
        let prices: Vec<Option<f64>> = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .map(|snapshot| snapshot.price)
            .collect();
        assert_eq!(
            prices,
            [
                Some(100.5),
                Some(101.5),
                Some(101.5),
                Some(101.2),
                Some(101.2)
            ]
        );
    }

    #[test]
    fn a_one_sided_quote_leaves_the_pre_trade_price() {
        let mut merger = PriceMerger::new(AssetClass::Crypto);
        let frame = r#"[{"ev":"XQ","pair":"BTC-USD","bp":65000.0,"bs":1.0,"ap":65001.0,"as":1.0,"t":1},
                        {"ev":"XQ","pair":"BTC-USD","bp":64000.0,"bs":1.0,"t":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("quote dropped");
        assert_eq!(snapshot.bid, Some(64000.0));
        assert_eq!(snapshot.price, Some(65000.5));
    }

    #[test]
    fn a_futures_spread_trading_through_zero_keeps_every_price() {
        let mut merger = PriceMerger::new(AssetClass::Futures);
        let frame = r#"[{"ev":"T","sym":"CLK0-CLM0","p":-0.25,"s":1,"t":1},
                        {"ev":"T","sym":"CLK0-CLM0","p":0.0,"s":1,"t":2},
                        {"ev":"T","sym":"CLK0-CLM0","p":0.25,"s":1,"t":3}]"#;
        let prices: Vec<Option<f64>> = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .map(|snapshot| snapshot.price)
            .collect();
        assert_eq!(prices, [Some(-0.25), Some(0.0), Some(0.25)]);
    }

    #[test]
    fn a_zero_futures_quote_side_is_a_price() {
        let mut merger = PriceMerger::new(AssetClass::Futures);
        let frame = r#"[{"ev":"Q","sym":"CLK0-CLM0","bp":0.0,"bs":3,"ap":0.05,"as":2,"t":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("quote dropped");
        assert_eq!(snapshot.bid, Some(0.0));
        assert_eq!(snapshot.bid_size, Some(3.0));
        assert_eq!(snapshot.price, Some(0.025));
    }

    #[test]
    fn a_zero_index_value_is_a_price() {
        let mut merger = PriceMerger::new(AssetClass::Indices);
        let frame = r#"[{"ev":"V","val":0.0,"T":"I:VIXSPREAD","t":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("index value dropped");
        assert_eq!(snapshot.price, Some(0.0));
    }

    #[test]
    fn aggregate_without_close_keeps_the_trade_price() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"T","sym":"AAPL","p":186.19,"t":1},
                        {"ev":"AM","sym":"AAPL","op":180.0,"h":190.0,"e":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("aggregate dropped");
        assert_eq!(snapshot.price, Some(186.19));
        assert!(snapshot.change.is_some_and(|c| (c - 6.19).abs() < 1e-9));
    }

    #[test]
    fn a_trade_after_the_aggregate_moves_the_change() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"AM","sym":"AAPL","op":180.0,"c":185.0,"e":1},
                        {"ev":"T","sym":"AAPL","p":189.0,"t":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("trade dropped");
        assert_eq!(snapshot.price, Some(189.0));
        assert_eq!(snapshot.change, Some(9.0));
        assert_eq!(snapshot.change_percent, Some(5.0));
    }

    #[test]
    fn a_zero_aggregate_low_or_high_leaves_the_day_range() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"AM","sym":"AAPL","op":180.0,"h":190.0,"l":175.0,"c":185.0,"e":1},
                        {"ev":"AM","sym":"AAPL","h":0,"l":0,"c":186.0,"e":2}]"#;
        let snapshot = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .last()
            .expect("aggregate dropped");
        assert_eq!(snapshot.day_low, Some(175.0));
        assert_eq!(snapshot.day_high, Some(190.0));
    }

    #[test]
    fn a_zero_price_trade_is_ignored() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"T","sym":"AAPL","p":186.0,"s":50,"x":4,"t":1},
                        {"ev":"T","sym":"AAPL","p":0,"s":100,"x":11,"t":2}]"#;
        let emitted: Vec<PriceUpdate> = events(frame)
            .into_iter()
            .filter_map(|msg| merger.apply(msg))
            .collect();
        assert_eq!(emitted.len(), 1);
        let snapshot = &merger.snapshots["AAPL"];
        assert_eq!(snapshot.price, Some(186.0));
        assert_eq!(snapshot.last_size, Some(50.0));
        assert_eq!(snapshot.exchange.as_deref(), Some("4"));
        assert_eq!(snapshot.timestamp_ms, Some(1));
    }

    #[test]
    fn a_zero_price_first_trade_creates_no_snapshot() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"T","sym":"AAPL","p":0,"s":100,"t":1}]"#;
        assert!(merger.apply(events(frame).remove(0)).is_none());
        assert!(merger.snapshots.is_empty());
    }

    #[test]
    fn zero_aggregate_close_leaves_change_absent() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"AM","sym":"AAPL","op":180.0,"c":0,"e":1}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("aggregate dropped");
        assert_eq!(snapshot.price, None);
        assert_eq!(snapshot.change, None);
    }

    #[test]
    fn index_values_map_to_price() {
        let mut merger = PriceMerger::new(AssetClass::Indices);
        let frame = r#"[{"ev":"V","val":3988.5,"T":"I:SPX","t":1678220098130}]"#;
        let snapshot = merger
            .apply(events(frame).remove(0))
            .expect("index value dropped");
        assert_eq!(snapshot.symbol, "I:SPX");
        assert_eq!(snapshot.price, Some(3988.5));
        assert_eq!(snapshot.quote_type, QuoteType::Index);
    }

    #[test]
    fn unsubscribing_evicts_the_symbol_snapshot() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"T","sym":"AAPL","p":186.19,"t":1},
                        {"ev":"T","sym":"NVDA","p":95.0,"t":2}]"#;
        for msg in events(frame) {
            merger.apply(msg);
        }
        assert_eq!(merger.snapshots.len(), 2);

        merger.on_unsubscribe(&["aapl".to_string()], &HashSet::new());
        assert_eq!(merger.snapshots.keys().collect::<Vec<_>>(), vec!["NVDA"]);
        assert_eq!(merger.traded.iter().collect::<Vec<_>>(), vec!["NVDA"]);
    }

    #[test]
    fn a_late_event_for_an_unsubscribed_symbol_is_dropped() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        merger.on_subscriptions(&["AAPL".to_string(), "NVDA".to_string()]);
        merger.on_event(events(r#"[{"ev":"T","sym":"NVDA","p":95.0,"t":1}]"#).remove(0));
        assert!(merger.snapshots.contains_key("NVDA"));
        merger.on_subscriptions(&["AAPL".to_string()]);
        merger.on_unsubscribe(&["NVDA".to_string()], &HashSet::from(["AAPL".to_string()]));

        let emitted = merger
            .on_event(events(r#"[{"ev":"Q","sym":"NVDA","bp":94.9,"ap":95.1,"t":2}]"#).remove(0));

        assert!(emitted.is_empty());
        assert!(!merger.snapshots.contains_key("NVDA"));
    }

    /// One subscription and event per class, shaped as Massive's WebSocket
    /// docs describe them.
    fn documented() -> [(AssetClass, &'static str, &'static str); 7] {
        [
            (
                AssetClass::Stocks,
                "AAPL",
                r#"[{"ev":"T","sym":"AAPL","p":186.19,"s":100,"t":1}]"#,
            ),
            (
                AssetClass::Options,
                "O:SPY251219C00650000",
                r#"[{"ev":"T","sym":"O:SPY251219C00650000","p":2.5,"s":1,"t":1}]"#,
            ),
            (
                AssetClass::Forex,
                "USD-CNH",
                r#"[{"ev":"C","p":"USD/CNH","a":7.25,"b":7.24,"x":48,"t":1}]"#,
            ),
            (
                AssetClass::Forex,
                "USD-EUR",
                r#"[{"ev":"CA","pair":"USD/EUR","o":0.8687,"c":0.86889,"h":0.86889,"l":0.8686,"v":20,"s":1}]"#,
            ),
            (
                AssetClass::Crypto,
                "BTC-USD",
                r#"[{"ev":"XT","pair":"BTC-USD","p":65000.5,"s":0.25,"t":1}]"#,
            ),
            (
                AssetClass::Futures,
                "ESZ5",
                r#"[{"ev":"T","sym":"ESZ5","p":6000.25,"s":1,"t":1}]"#,
            ),
            (
                AssetClass::Indices,
                "I:SPX",
                r#"[{"ev":"V","val":3988.5,"T":"I:SPX","t":1}]"#,
            ),
        ]
    }

    fn passes(class: AssetClass, subscription: &str, frame: &str) -> bool {
        let mut merger = PriceMerger::new(class);
        merger.on_subscriptions(&[class.wire_symbol(subscription)]);
        !merger.on_event(events(frame).remove(0)).is_empty()
    }

    #[test]
    fn a_documented_subscription_lets_its_documented_event_through() {
        for (class, subscription, frame) in documented() {
            assert!(
                passes(class, subscription, frame),
                "{class:?} {subscription}"
            );
        }
    }

    #[test]
    fn a_slashed_crypto_subscription_lets_dashed_events_through() {
        assert!(passes(
            AssetClass::Crypto,
            "BTC/USD",
            r#"[{"ev":"XT","pair":"BTC-USD","p":65000.5,"s":0.25,"t":1}]"#
        ));
    }

    #[test]
    fn a_forex_quote_with_a_string_exchange_id_is_kept() {
        assert!(passes(
            AssetClass::Forex,
            "USD-CNH",
            r#"[{"ev":"C","p":"USD/CNH","x":"44","a":6.83366,"b":6.83363,"t":1536036818784}]"#
        ));
    }

    #[test]
    fn the_all_symbols_wildcard_covers_every_class() {
        for (class, _, frame) in documented() {
            assert!(passes(class, "*", frame), "{class:?}");
        }
    }

    #[test]
    fn unsubscribing_a_dashed_forex_pair_drops_its_slashed_state() {
        let mut merger = PriceMerger::new(AssetClass::Forex);
        let pair = AssetClass::Forex.wire_symbol("EUR-USD");
        merger.on_subscriptions(&[pair]);
        merger.on_event(events(r#"[{"ev":"C","p":"EUR/USD","a":1.09,"b":1.08,"t":1}]"#).remove(0));
        assert!(merger.snapshots.contains_key("EUR/USD"));
        merger.on_subscriptions(&[]);
        merger.on_unsubscribe(&["EUR-USD".to_string()], &HashSet::new());

        assert!(merger.snapshots.is_empty());
    }

    fn subscribed(class: AssetClass, keys: &[&str]) -> PriceMerger {
        let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        let mut merger = PriceMerger::new(class);
        merger.on_subscriptions(
            &keys
                .iter()
                .map(|k| class.wire_symbol(k))
                .collect::<Vec<_>>(),
        );
        merger.on_subscription_keys(&keys);
        merger
    }

    fn symbols(merger: &mut PriceMerger, frame: &str) -> Vec<String> {
        merger
            .on_event(events(frame).remove(0))
            .into_iter()
            .map(|update| update.symbol)
            .collect()
    }

    #[test]
    fn updates_carry_the_spelling_the_caller_subscribed_with() {
        let index = r#"[{"ev":"V","val":3988.5,"T":"I:SPX","t":1}]"#;
        let pair = r#"[{"ev":"C","p":"EUR/USD","a":1.09,"b":1.08,"t":1}]"#;
        let contract = r#"[{"ev":"T","sym":"O:AAPL250117C00150000","p":2.5,"s":1,"t":1}]"#;

        assert_eq!(
            symbols(&mut subscribed(AssetClass::Indices, &["SPX"]), index),
            ["SPX"]
        );
        assert_eq!(
            symbols(&mut subscribed(AssetClass::Indices, &["I:SPX"]), index),
            ["I:SPX"]
        );
        assert_eq!(
            symbols(&mut subscribed(AssetClass::Forex, &["EUR-USD"]), pair),
            ["EUR-USD"]
        );
        assert_eq!(
            symbols(&mut subscribed(AssetClass::Options, &["AAPL"]), contract),
            ["O:AAPL250117C00150000"]
        );
        assert_eq!(
            symbols(
                &mut subscribed(AssetClass::Options, &["AAPL250117C00150000"]),
                contract
            ),
            ["AAPL250117C00150000"]
        );
        let mut both = symbols(
            &mut subscribed(AssetClass::Indices, &["SPX", "I:SPX"]),
            index,
        );
        both.sort();
        assert_eq!(both, ["I:SPX", "SPX"]);
    }

    #[test]
    fn an_alert_on_the_subscribed_spelling_fires() {
        use finance_query_base::streaming::{AlertCondition, AlertEvaluator, AlertRule};

        let mut merger = subscribed(AssetClass::Indices, &["SPX"]);
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new("SPX", AlertCondition::PriceAbove(3000.0))]);
        let fired: Vec<_> = merger
            .on_event(events(r#"[{"ev":"V","val":3988.5,"T":"I:SPX","t":1}]"#).remove(0))
            .iter()
            .flat_map(|update| evaluator.evaluate(update))
            .collect();

        assert_eq!(fired.len(), 1);
    }

    #[test]
    fn status_frames_produce_no_snapshot() {
        let mut merger = PriceMerger::new(AssetClass::Stocks);
        let frame = r#"[{"ev":"status","status":"auth_success"}]"#;
        assert!(merger.apply(events(frame).remove(0)).is_none());
    }
}
