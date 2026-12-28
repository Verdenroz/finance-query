//! Futures contract quote handle.
//!
//! Created via `Providers::futures`.

use chrono::NaiveDate;

use crate::constants::{Interval, TimeRange};
use crate::error::Result;
use crate::models::chart::Chart;

domain_handle! {
    /// A futures contract backed by configured data providers.
    pub struct FuturesContract { symbol, symbol }
    cache: crate::models::futures::FuturesQuote, chart,
    extra: {
        cot_cache: crate::models::futures::cot::CommitmentsOfTraders,
    }
}

impl FuturesContract {
    /// Fetch the current quote for this futures contract.
    pub async fn quote(&self) -> Result<crate::models::futures::FuturesQuote> {
        crate::kit::common::validate_symbol(&self.symbol)?;
        fetch_via!(
            self,
            symbol,
            FUTURES,
            as_futures,
            FuturesQuote,
            fetch_futures_quote,
            crate::models::futures::FuturesQuote
        )
    }

    /// Fetch historical OHLCV candles for this futures contract.
    ///
    /// The symbol is passed to the `CHART` route as-is (e.g. Yahoo futures
    /// symbols like `NQ=F`).
    pub async fn chart(&self, interval: Interval, range: TimeRange) -> Result<Chart> {
        crate::kit::common::validate_symbol(&self.symbol)?;
        fetch_chart_via!(self, self.symbol.to_string(), interval, range)
    }

    /// Fetch historical candles over `range` at a sensible default interval
    /// ([`TimeRange::default_interval`]).
    pub async fn history(&self, range: TimeRange) -> Result<Chart> {
        self.chart(range.default_interval(), range).await
    }

    /// Fetch weekly CFTC Commitments of Traders positioning for this futures
    /// contract, long/short/spread broken down by trader category
    /// (commercial hedgers, swap dealers, managed money, other reportables,
    /// small traders).
    ///
    /// Routed through `Capability::FUTURES`; only `Provider::Cftc`
    /// serves it, so route `FUTURES` to include it. CFTC covers physical
    /// commodities only (agriculture, energy, metals) via the disaggregated
    /// futures-only report. The symbol is either a recognised Yahoo-style
    /// continuous futures root (`"GC=F"`, `"CL=F"`, …) or a raw CFTC
    /// `cftc_contract_market_code` passed straight through.
    ///
    /// `range` selects the reports dated from its start through its end,
    /// inclusive; `None` returns the latest 104 weekly reports (about two
    /// years). A start after the end is a `FinanceError::InvalidParameter`.
    /// Cached per range.
    pub async fn commitments_of_traders(
        &self,
        range: Option<(NaiveDate, NaiveDate)>,
    ) -> Result<crate::models::futures::cot::CommitmentsOfTraders> {
        crate::kit::common::validate_symbol(&self.symbol)?;
        let symbol = self.symbol.clone();
        let providers = std::sync::Arc::clone(&self.providers);
        let key = range.map_or_else(String::new, |(start, end)| format!("{start}\u{1f}{end}"));
        self.cot_cache
            .get_or_try(key, move || async move {
                providers
                    .fetch(crate::providers::Capability::FUTURES, move |p| {
                        let symbol = symbol.clone();
                        let p = p.clone();
                        async move {
                            p.as_futures()
                                .ok_or_else(|| {
                                    p.not_supported(
                                        crate::providers::Operation::CommitmentsOfTraders,
                                    )
                                })?
                                .fetch_commitments_of_traders(&symbol, range)
                                .await
                        }
                    })
                    .await
            })
            .await
    }
}

impl_chartable_analytics!(FuturesContract, crate::risk::TradingCalendar::Futures);
