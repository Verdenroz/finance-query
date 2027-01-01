//! Massive-backed tick-by-tick trade source.

use std::collections::HashSet;
use std::sync::Arc;

use tokio::sync::{RwLock, broadcast, mpsc};

use crate::adapters::massive::websocket::MassiveMessage;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::support::streaming::source::{Ready, StreamCommand, StreamSource};
use finance_query_base::support::streaming::trades::TradeTick;

use super::{AssetClass, AssetClassExt, BuilderKey, Decode, run_massive_session, wire_price};

/// Trade-print source for one Massive cluster.
pub(crate) struct MassiveTradeSource {
    class: AssetClass,
    channel: &'static str,
    key: BuilderKey,
}

impl MassiveTradeSource {
    /// Fails fast for asset classes that publish no per-trade prints.
    pub(crate) fn new(class: AssetClass) -> Result<Self> {
        class.cluster()?;
        let channel = class.trade_channel().ok_or_else(|| {
            FinanceError::invalid_parameter(
                "asset_class",
                format!("{class:?} publishes no trade prints"),
            )
        })?;
        Ok(Self {
            class,
            channel,
            key: BuilderKey::capture(),
        })
    }
}

#[async_trait::async_trait]
impl StreamSource<TradeTick> for MassiveTradeSource {
    fn id(&self) -> &'static str {
        self.class.label()
    }

    fn subscription_key(&self, symbol: &str) -> String {
        super::subscription_key(self.class, symbol)
    }

    async fn run_session(
        &self,
        subscriptions: &Arc<RwLock<HashSet<String>>>,
        broadcast_tx: &broadcast::Sender<TradeTick>,
        command_rx: &mut mpsc::Receiver<StreamCommand>,
        ready: &mut Ready,
    ) -> Result<()> {
        self.key
            .scope(run_massive_session(
                self.class,
                &[self.channel],
                subscriptions,
                broadcast_tx,
                command_rx,
                ready,
                Decode::new(|msg| to_tick(self.class, msg).into_iter().collect()),
            ))
            .await
    }
}

/// Map a wire trade event onto the public tick shape.
pub(crate) fn to_tick(class: AssetClass, msg: MassiveMessage) -> Option<TradeTick> {
    let MassiveMessage::Trade(trade) = msg else {
        return None;
    };
    let symbol = trade.symbol()?.to_string();
    Some(init!(TradeTick {
        symbol,
        price: wire_price(class, trade.p)?,
        size: trade.s,
        exchange: trade.x,
        conditions: trade.c.unwrap_or_default(),
        trade_id: trade.i,
        timestamp_ms: trade.t,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::massive::websocket::parse_messages;
    use crate::streaming::massive::SessionHandler;

    #[test]
    fn prints_for_unsubscribed_symbols_are_dropped() {
        let mut decode = Decode::new(|msg| to_tick(AssetClass::Stocks, msg).into_iter().collect());
        decode.on_subscriptions(&["AAPL".to_string()]);
        let frame = r#"[{"ev":"T","sym":"MSFT","p":400.0,"s":1,"t":1},
                        {"ev":"T","sym":"AAPL","p":186.19,"s":1,"t":2}]"#;

        let ticks: Vec<TradeTick> = parse_messages(frame)
            .into_iter()
            .flat_map(|msg| decode.on_event(msg))
            .collect();

        assert_eq!(ticks.len(), 1, "{ticks:?}");
        assert_eq!(ticks[0].symbol, "AAPL");
    }

    #[test]
    fn every_print_in_a_frame_becomes_a_tick() {
        let frame = r#"[{"ev":"T","sym":"AAPL","p":186.19,"s":100,"x":4,"c":[12,37],"t":1},
                        {"ev":"T","sym":"AAPL","p":186.20,"s":50,"x":4,"t":2},
                        {"ev":"T","sym":"AAPL","p":186.21,"s":25,"x":11,"t":3}]"#;
        let ticks: Vec<TradeTick> = parse_messages(frame)
            .into_iter()
            .filter_map(|msg| to_tick(AssetClass::Stocks, msg))
            .collect();

        assert_eq!(ticks.len(), 3, "no print may be coalesced away");
        assert_eq!(ticks[0].conditions, vec![12, 37]);
        assert_eq!(ticks[1].size, Some(50.0));
        assert_eq!(ticks[2].exchange, Some(11));
        assert!(
            ticks[0]
                .notional()
                .is_some_and(|n| (n - 18619.0).abs() < 1e-6)
        );
    }

    #[test]
    fn crypto_prints_carry_pair_and_trade_id() {
        let frame = r#"[{"ev":"XT","pair":"BTC-USD","p":65000.5,"s":0.25,"i":"t-1","t":9}]"#;
        let tick = parse_messages(frame)
            .into_iter()
            .find_map(|msg| to_tick(AssetClass::Stocks, msg))
            .expect("crypto print dropped");
        assert_eq!(tick.symbol, "BTC-USD");
        assert_eq!(tick.trade_id.as_deref(), Some("t-1"));
    }

    #[test]
    fn a_print_without_a_size_has_no_size() {
        let frame = r#"[{"ev":"T","sym":"AAPL","p":186.19,"x":4,"t":1}]"#;
        let tick = parse_messages(frame)
            .into_iter()
            .find_map(|msg| to_tick(AssetClass::Stocks, msg))
            .expect("print dropped");
        assert_eq!(tick.size, None);
        assert_eq!(tick.notional(), None);
        assert_eq!(
            serde_json::to_value(&tick).unwrap()["size"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn a_zero_price_print_is_dropped() {
        let frame = r#"[{"ev":"T","sym":"AAPL","p":0,"s":100,"x":4,"t":1}]"#;
        assert!(
            parse_messages(frame)
                .into_iter()
                .find_map(|msg| to_tick(AssetClass::Stocks, msg))
                .is_none()
        );
    }

    #[test]
    fn a_negative_futures_print_is_kept() {
        let frame = r#"[{"ev":"T","sym":"CLK0","p":-37.63,"s":1,"t":1}]"#;
        let tick = parse_messages(frame)
            .into_iter()
            .find_map(|msg| to_tick(AssetClass::Stocks, msg))
            .expect("negative print dropped");
        assert_eq!(tick.price, -37.63);
    }

    #[test]
    fn a_futures_spread_trading_through_zero_yields_every_print() {
        let frame = r#"[{"ev":"T","sym":"CLK0-CLM0","p":-0.25,"s":1,"t":1},
                        {"ev":"T","sym":"CLK0-CLM0","p":0.0,"s":1,"t":2},
                        {"ev":"T","sym":"CLK0-CLM0","p":0.25,"s":1,"t":3}]"#;
        let prices: Vec<f64> = parse_messages(frame)
            .into_iter()
            .filter_map(|msg| to_tick(AssetClass::Futures, msg))
            .map(|tick| tick.price)
            .collect();
        assert_eq!(prices, [-0.25, 0.0, 0.25]);
    }

    #[test]
    fn non_trade_events_are_ignored() {
        let frame = r#"[{"ev":"Q","sym":"AAPL","bp":1.0,"ap":1.1,"t":1}]"#;
        assert!(
            parse_messages(frame)
                .into_iter()
                .find_map(|msg| to_tick(AssetClass::Stocks, msg))
                .is_none()
        );
    }

    #[test]
    fn classes_without_a_trade_feed_fail_construction() {
        assert!(MassiveTradeSource::new(AssetClass::Forex).is_err());
        assert!(MassiveTradeSource::new(AssetClass::Stocks).is_ok());
    }
}
