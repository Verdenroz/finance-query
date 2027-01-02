//! Commodity price quote handle.
//!
//! Created via `Providers::commodity`.

use crate::constants::{Interval, TimeRange};
use crate::error::Result;
use crate::models::chart::Chart;

domain_handle! {
    /// A commodity backed by configured data providers.
    pub struct Commodity { symbol, symbol }
    cache: crate::models::commodities::CommodityQuote, chart
}

impl Commodity {
    /// Fetch the current quote for this commodity.
    pub async fn quote(&self) -> Result<crate::models::commodities::CommodityQuote> {
        let symbol = crate::kit::common::validated_symbol(&self.symbol)?;
        fetch_via!(symbol: symbol, self, COMMODITIES, as_commodities, CommodityQuote, fetch_commodity_quote)
    }

    /// Fetch historical OHLCV candles for this commodity.
    ///
    /// The symbol is passed to the `CHART` route as-is. Note this expects the
    /// route's chart-symbol form (e.g. the Yahoo futures symbol `GC=F` for
    /// gold), which differs from the commodity *names* (`WHEAT`) some providers
    /// use for [`quote`](Self::quote).
    pub async fn chart(&self, interval: Interval, range: TimeRange) -> Result<Chart> {
        let symbol = crate::kit::common::validated_symbol(&self.symbol)?.to_string();
        fetch_chart_via!(self, symbol, interval, range)
    }

    /// Fetch historical candles over `range` at a sensible default interval
    /// ([`TimeRange::default_interval`]).
    pub async fn history(&self, range: TimeRange) -> Result<Chart> {
        self.chart(range.default_interval(), range).await
    }
}

impl_chartable_analytics!(Commodity, crate::risk::TradingCalendar::Futures);
