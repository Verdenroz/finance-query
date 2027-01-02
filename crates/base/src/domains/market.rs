//! Market-wide calendar and performance handles.
//!
//! Created via `Providers::calendar` and
//! `Providers::market`.

use std::sync::Arc;

use chrono::NaiveDate;

use crate::error::{FinanceError, Result};
use crate::models::calendar::market::{CalendarKind, MarketCalendarEntry};
use crate::models::chart::GroupedBars;
use crate::models::market::performance::{
    IndustryPe, MoverDirection, MoverQuote, SectorPe, SectorPerformance,
};
use crate::providers::Capability;
use crate::providers::Operation;
use crate::providers::ProviderSet;

domain_handle! {
    /// Market-wide event calendars backed by configured data providers.
    ///
    /// Routes through [`Capability::CALENDAR`]. Unlike
    /// `Ticker::calendar`, which builds a per-symbol
    /// timeline, these span the whole market over a date range.
    pub struct MarketCalendar
    caches: { cache: Vec<MarketCalendarEntry> }
}

impl MarketCalendar {
    /// Fetch a calendar of `kind` over the inclusive range `[from, to]`.
    ///
    /// Cached per `(kind, from, to)`. A `to` before `from` is an invalid
    /// parameter.
    pub async fn fetch(
        &self,
        kind: CalendarKind,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<MarketCalendarEntry>> {
        if to < from {
            return Err(FinanceError::invalid_parameter(
                "to",
                "must not be before `from`",
            ));
        }
        self.fetch_range(kind, Some((from, to))).await
    }

    async fn fetch_range(
        &self,
        kind: CalendarKind,
        range: Option<(NaiveDate, NaiveDate)>,
    ) -> Result<Vec<MarketCalendarEntry>> {
        let (from, to) = range
            .map(|(from, to)| (from.to_string(), to.to_string()))
            .unwrap_or_default();
        let key = format!("{kind:?}\u{1f}{from}\u{1f}{to}");
        let providers = Arc::clone(&self.providers);
        self.cache
            .get_or_try(key, move || async move {
                providers
                    .fetch(Capability::CALENDAR, move |p| {
                        let p = p.clone();
                        async move {
                            p.as_calendar()
                                .ok_or_else(|| p.not_supported(Operation::from_calendar(kind)))?
                                .fetch_market_calendar(kind, range)
                                .await
                        }
                    })
                    .await
            })
            .await
    }

    /// Earnings releases scheduled or reported over `[from, to]`.
    pub async fn earnings(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<MarketCalendarEntry>> {
        self.fetch(CalendarKind::Earnings, from, to).await
    }

    /// Initial public offerings over `[from, to]`.
    pub async fn ipos(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<MarketCalendarEntry>> {
        self.fetch(CalendarKind::Ipo, from, to).await
    }

    /// Dividend payments over `[from, to]`.
    pub async fn dividends(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<MarketCalendarEntry>> {
        self.fetch(CalendarKind::Dividend, from, to).await
    }

    /// Stock splits over `[from, to]`.
    pub async fn splits(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<MarketCalendarEntry>> {
        self.fetch(CalendarKind::Split, from, to).await
    }

    /// Macro-economic releases over `[from, to]`.
    pub async fn economic(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<MarketCalendarEntry>> {
        self.fetch(CalendarKind::Economic, from, to).await
    }

    /// Upcoming market holidays and early closes. Providers return their
    /// upcoming set, so no date range is taken.
    pub async fn holidays(&self) -> Result<Vec<MarketCalendarEntry>> {
        self.fetch_range(CalendarKind::MarketHoliday, None).await
    }

    /// Live open/closed status per exchange. A snapshot rather than a dated
    /// event, so no date range is taken. Yahoo and Alpha Vantage serve it.
    pub async fn market_status(&self) -> Result<Vec<MarketCalendarEntry>> {
        self.fetch_range(CalendarKind::MarketStatus, None).await
    }
}

/// Market-wide performance statistics backed by configured data providers.
///
/// Routes through [`crate::Capability::MARKET`]. Unlike `finance::sector` and
/// `finance::market_summary` (Yahoo-only convenience shortcuts), these
/// honour the configured provider priority.
pub struct Market {
    providers: Arc<ProviderSet>,
}

impl Market {
    /// Download one minute or daily stock-bar page with an explicit adjustment policy.
    /// Pages bypass the response cache so applications can bound and checkpoint downloads.
    pub async fn stock_bars_page(
        &self,
        request: &crate::StockBarsRequest,
        cursor: Option<&crate::PageCursor>,
    ) -> Result<crate::ProviderPage<crate::StockBar>> {
        self.providers
            .fetch_paged(
                crate::Capability::CHART,
                crate::Operation::StockBarsPage,
                &request.cursor_identity(),
                cursor,
                |p| {
                    let p = Arc::clone(p);
                    async move {
                        p.as_chart()
                            .ok_or_else(|| p.not_supported(crate::Operation::StockBarsPage))?
                            .fetch_stock_bars_page(request, cursor)
                            .await
                    }
                },
            )
            .await
    }

    #[doc(hidden)]
    pub fn with_providers(providers: Arc<ProviderSet>) -> Self {
        Self { providers }
    }

    /// Aggregate performance for every sector.
    ///
    /// A retriable failure on any sector (rate limit, timeout, server or
    /// network error) fails the call, so a partial list is never returned as
    /// complete. A sector that fails for another reason is left out, and the
    /// call fails only when no sector could be fetched.
    pub async fn sector_performance(&self) -> Result<Vec<SectorPerformance>> {
        dispatch_via!(
            self,
            MARKET,
            as_market,
            SectorPerformance,
            fetch_sector_performance,
            []
        )
    }

    /// Historical aggregate sector performance, most recent first.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] when `limit` is zero.
    pub async fn sector_performance_history(
        &self,
        limit: u32,
    ) -> Result<Vec<crate::models::market::performance::SectorPerformanceHistory>> {
        if limit == 0 {
            return Err(FinanceError::invalid_parameter(
                "limit",
                "must be at least 1",
            ));
        }
        dispatch_via!(
            self,
            MARKET,
            as_market,
            SectorPerformanceHistory,
            fetch_sector_performance_history,
            [],
            limit
        )
    }

    /// Price/earnings ratios by sector.
    ///
    /// Failed sectors follow the rule of
    /// [`sector_performance`](Self::sector_performance).
    pub async fn sector_pe(&self) -> Result<Vec<SectorPe>> {
        dispatch_via!(self, MARKET, as_market, SectorPe, fetch_sector_pe, [])
    }

    /// Price/earnings ratios by industry.
    pub async fn industry_pe(&self) -> Result<Vec<IndustryPe>> {
        dispatch_via!(self, MARKET, as_market, IndustryPe, fetch_industry_pe, [])
    }

    /// Market movers for `direction`.
    pub async fn movers(&self, direction: MoverDirection) -> Result<Vec<MoverQuote>> {
        dispatch_via!(
            self,
            MARKET,
            as_market,
            MarketMovers,
            fetch_market_movers,
            [],
            direction
        )
    }

    /// Largest percentage gainers.
    pub async fn gainers(&self) -> Result<Vec<MoverQuote>> {
        self.movers(MoverDirection::Gainers).await
    }

    /// Largest percentage losers.
    pub async fn losers(&self) -> Result<Vec<MoverQuote>> {
        self.movers(MoverDirection::Losers).await
    }

    /// Highest traded volume.
    pub async fn most_active(&self) -> Result<Vec<MoverQuote>> {
        self.movers(MoverDirection::MostActive).await
    }

    /// Fetch grouped daily OHLCV bars for every stock ticker on `date`
    /// in one call: "give me every ticker's OHLC for this
    /// date" rather than one symbol at a time.
    ///
    /// Routes through [`Capability::CHART`](crate::providers::Capability::CHART)
    /// (the same capability backing per-symbol chart methods) rather than
    /// `MARKET`, since it's OHLCV data rather than a performance statistic.
    /// Currently Massive only. Not cached. One date is one request either way.
    pub async fn grouped_daily(&self, date: NaiveDate) -> Result<GroupedBars> {
        dispatch_via!(
            self,
            CHART,
            as_chart,
            GroupedDaily,
            fetch_grouped_daily,
            [date],
            date
        )
        .map(GroupedBars)
    }

    /// Fetch grouped daily OHLCV bars for every crypto ticker on `date`
    /// in one call. See [`grouped_daily`](Self::grouped_daily).
    pub async fn crypto_grouped_daily(&self, date: NaiveDate) -> Result<GroupedBars> {
        dispatch_via!(
            self,
            CHART,
            as_chart,
            CryptoGroupedDaily,
            fetch_crypto_grouped_daily,
            [date],
            date
        )
        .map(GroupedBars)
    }

    /// Fetch grouped daily OHLCV bars for every forex ticker on `date`
    /// in one call. See [`grouped_daily`](Self::grouped_daily).
    pub async fn forex_grouped_daily(&self, date: NaiveDate) -> Result<GroupedBars> {
        dispatch_via!(
            self,
            CHART,
            as_chart,
            ForexGroupedDaily,
            fetch_forex_grouped_daily,
            [date],
            date
        )
        .map(GroupedBars)
    }

    /// Fetch coins/nfts/categories trending in the last 24h.
    ///
    /// Routes through [`Capability::CRYPTO`](crate::providers::Capability::CRYPTO).
    /// Currently CoinGecko only.
    pub async fn crypto_trending(&self) -> Result<Vec<crate::models::crypto::TrendingCoin>> {
        dispatch_via!(
            self,
            CRYPTO,
            as_crypto,
            CryptoTrending,
            fetch_crypto_trending,
            []
        )
    }

    /// Fetch aggregate global cryptocurrency market statistics.
    ///
    /// Routes through [`Capability::CRYPTO`](crate::providers::Capability::CRYPTO).
    /// Currently CoinGecko only.
    pub async fn crypto_global(&self) -> Result<crate::models::crypto::GlobalCryptoStats> {
        dispatch_via!(
            self,
            CRYPTO,
            as_crypto,
            CryptoGlobal,
            fetch_crypto_global,
            []
        )
    }

    /// Fetch market-wide crypto news, up to `limit` articles.
    ///
    /// Routes through [`Capability::CRYPTO`](crate::providers::Capability::CRYPTO).
    /// FMP and GDELT serve it. With the `sentiment` feature, each title is scored.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] when `limit` is zero.
    pub async fn crypto_news(
        &self,
        limit: u32,
    ) -> Result<Vec<crate::models::corporate::news::News>> {
        if limit == 0 {
            return Err(FinanceError::invalid_parameter(
                "limit",
                "must be at least 1",
            ));
        }
        dispatch_via!(
            self,
            CRYPTO,
            as_crypto,
            CryptoNews,
            fetch_crypto_news,
            [],
            limit
        )
        .map(crate::models::corporate::news::scored)
    }

    /// Fetch market-wide forex news, up to `limit` articles.
    ///
    /// Routes through [`Capability::FOREX`](crate::providers::Capability::FOREX).
    /// FMP and GDELT serve it. With the `sentiment` feature, each title is scored.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] when `limit` is zero.
    pub async fn forex_news(
        &self,
        limit: u32,
    ) -> Result<Vec<crate::models::corporate::news::News>> {
        if limit == 0 {
            return Err(FinanceError::invalid_parameter(
                "limit",
                "must be at least 1",
            ));
        }
        dispatch_via!(
            self,
            FOREX,
            as_forex,
            ForexNews,
            fetch_forex_news,
            [],
            limit
        )
        .map(crate::models::corporate::news::scored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::mock::HeadlineDesk;
    use crate::providers::{Capability, Fetch, ProviderAdapter, Routes};

    fn market() -> Market {
        let desk: Arc<dyn ProviderAdapter> = Arc::new(HeadlineDesk);
        let id = desk.id();
        Market::with_providers(Arc::new(ProviderSet::new(
            vec![desk],
            Routes::new(Fetch::Sequential)
                .route(Capability::CRYPTO, [id])
                .route(Capability::FOREX, [id]),
        )))
    }

    #[tokio::test]
    async fn zero_crypto_and_forex_news_are_rejected() {
        let market = market();
        for result in [market.crypto_news(0).await, market.forex_news(0).await] {
            assert!(
                matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "limit"),
                "{result:?}"
            );
        }
    }

    #[cfg(feature = "sentiment")]
    #[tokio::test]
    async fn crypto_and_forex_headlines_are_scored() {
        use crate::models::sentiment::SentimentLabel;

        let market = market();
        let crypto = market.crypto_news(1).await.unwrap();
        let forex = market.forex_news(1).await.unwrap();

        let label = |news: &[crate::models::corporate::news::News]| {
            news[0].sentiment.as_ref().map(|s| s.label)
        };
        assert_eq!(label(&crypto), Some(SentimentLabel::Bullish));
        assert_eq!(label(&forex), Some(SentimentLabel::Bearish));
    }
}
