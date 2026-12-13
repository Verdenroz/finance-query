//! Financial Modeling Prep (FMP) provider implementation.

use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::providers::{
    CalendarProvider, ChartProvider, CommoditiesProvider, CorporateProvider, CryptoProvider,
    DiscoveryProvider, FilingsProvider, ForexProvider, FundamentalsProvider, IndicesProvider,
    MarketProvider, Operation, Provider, ProviderAdapter, ProviderCore, QuoteProvider,
};

#[doc(hidden)]
pub struct FmpProvider;

impl ProviderCore for FmpProvider {
    fn id(&self) -> Provider {
        Provider::Fmp
    }
}

#[async_trait::async_trait]
impl QuoteProvider for FmpProvider {
    async fn fetch_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::quote::QuoteSummaryResponse> {
        crate::adapters::fmp::quote::fetch_canonical_quote(symbol).await
    }

    async fn fetch_quotes_batch(
        &self,
        symbols: &[&str],
    ) -> Result<
        Vec<(
            String,
            finance_query_base::models::quote::QuoteSummaryResponse,
        )>,
    > {
        crate::adapters::fmp::quote::fetch_canonical_quotes_batch(symbols).await
    }
}

#[async_trait::async_trait]
impl ChartProvider for FmpProvider {
    async fn fetch_stock_bars_page(
        &self,
        request: &finance_query_base::StockBarsRequest,
        cursor: Option<&finance_query_base::PageCursor>,
    ) -> Result<finance_query_base::ProviderPage<finance_query_base::StockBar>> {
        crate::adapters::fmp::quote::bars::fetch_stock_bars_page(request, cursor).await
    }

    async fn fetch_chart(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        range: finance_query_base::TimeRange,
    ) -> Result<finance_query_base::models::chart::Chart> {
        let (from, to) = range_dates(range);
        let candles = fetch_candles(symbol, interval, from, to).await?;

        Ok(init!(finance_query_base::models::chart::Chart {
            symbol: symbol.to_string(),
            meta: Default::default(),
            candles,
            interval: Some(interval),
            range: Some(range),
            provider_id: Some(Provider::Fmp),
        }))
    }

    async fn fetch_chart_range(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        start: i64,
        end: i64,
    ) -> Result<finance_query_base::models::chart::Chart> {
        let from = timestamp_to_date_str(start);
        let to = timestamp_to_date_str(end);
        let candles = fetch_candles(symbol, interval, from, to).await?;

        Ok(init!(finance_query_base::models::chart::Chart {
            symbol: symbol.to_string(),
            meta: Default::default(),
            candles,
            interval: Some(interval),
            range: None,
            provider_id: Some(Provider::Fmp),
        }))
    }
}

#[async_trait::async_trait]
impl FundamentalsProvider for FmpProvider {
    async fn fetch_company_profile(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::CompanyProfile> {
        crate::adapters::fmp::quote::profile::fetch_company_profile(symbol).await
    }
    async fn fetch_financials(
        &self,
        symbol: &str,
        stmt_type: finance_query_base::StatementType,
        frequency: finance_query_base::Frequency,
    ) -> Result<finance_query_base::models::fundamentals::FinancialStatement> {
        let period = frequency.try_into()?;
        let limit = Some(50u32);

        let data = crate::adapters::fmp::fundamentals::fetch_financials_data(
            symbol, stmt_type, period, limit,
        )
        .await?;

        Ok(finance_query_base::providers::build_financial_statement(
            symbol.to_string(),
            stmt_type,
            frequency,
            Provider::Fmp,
            data,
        ))
    }

    async fn fetch_price_target_consensus(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::PriceTargetConsensus> {
        crate::adapters::fmp::fundamentals::consensus::fetch_price_target_consensus_response(symbol)
            .await
    }

    async fn fetch_price_target_summary(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::PriceTargetSummary> {
        crate::adapters::fmp::fundamentals::consensus::fetch_price_target_summary_response(symbol)
            .await
    }

    async fn fetch_rating_consensus(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::RatingConsensus> {
        crate::adapters::fmp::fundamentals::consensus::fetch_rating_consensus_response(symbol).await
    }

    async fn fetch_key_metrics_ttm(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::KeyMetricsTtm> {
        crate::adapters::fmp::fundamentals::ttm::fetch_key_metrics_ttm_response(symbol).await
    }

    async fn fetch_ratios_ttm(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::FinancialRatiosTtm> {
        crate::adapters::fmp::fundamentals::ttm::fetch_ratios_ttm_response(symbol).await
    }

    async fn fetch_share_float(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::ShareFloat> {
        crate::adapters::fmp::fundamentals::float::fetch_share_float_response(symbol).await
    }

    async fn fetch_etf_profile(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::EtfProfile> {
        crate::adapters::fmp::fundamentals::fund_holdings::fetch_etf_profile_response(symbol).await
    }

    async fn fetch_earnings_surprises(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::EarningsSurprise>> {
        crate::adapters::fmp::fundamentals::estimates::fetch_earnings_surprises_response(symbol)
            .await
    }

    async fn fetch_grading_actions(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::GradingAction>> {
        crate::adapters::fmp::fundamentals::estimates::fetch_grading_history_response(symbol, 50)
            .await
    }
}

#[async_trait::async_trait]
impl CorporateProvider for FmpProvider {
    async fn fetch_news(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::news::News>> {
        crate::adapters::fmp::corporate::fetch_canonical_news(symbol, 50).await
    }

    async fn fetch_events(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::chart::events::ChartEvents> {
        crate::adapters::fmp::corporate::fetch_canonical_events(symbol).await
    }

    async fn fetch_similar_symbols(
        &self,
        symbol: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::corporate::recommendation::SimilarSymbol>> {
        crate::adapters::fmp::quote::fetch_canonical_similar_symbols(symbol, limit).await
    }

    async fn fetch_press_releases(
        &self,
        symbol: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::corporate::press_release::PressRelease>> {
        crate::adapters::fmp::corporate::fetch_press_releases_response(symbol, limit).await
    }

    async fn fetch_executive_compensation(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::governance::ExecutiveCompensation>> {
        crate::adapters::fmp::corporate::ownership::fetch_executive_compensation_response(symbol)
            .await
    }

    async fn fetch_employee_count(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::governance::EmployeeCount>> {
        crate::adapters::fmp::corporate::ownership::fetch_employee_count_response(symbol).await
    }
}

/// `fetch_filings` is the trait's required primary operation, but FMP
/// publishes no raw SEC filing surface — only insider, congressional, and
/// fails-to-deliver data — so it reports `NotSupported` there and dispatch
/// falls through to EDGAR.
#[async_trait::async_trait]
impl FilingsProvider for FmpProvider {
    async fn fetch_filings(
        &self,
        _symbol: &str,
    ) -> Result<finance_query_base::models::filings::ProviderFilings> {
        Err(self.not_supported(Operation::Filings))
    }

    async fn fetch_insider_trades(
        &self,
        symbol: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::filings::InsiderTrade>> {
        crate::adapters::fmp::corporate::insider_trading::fetch_insider_trades_response(
            symbol, limit,
        )
        .await
    }

    async fn fetch_congressional_trades(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::filings::CongressionalTrade>> {
        crate::adapters::fmp::corporate::insider_trading::fetch_congressional_trades_response(
            symbol,
        )
        .await
    }

    async fn fetch_fails_to_deliver(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::filings::FailToDeliver>> {
        crate::adapters::fmp::corporate::insider_trading::fetch_fails_to_deliver_response(symbol)
            .await
    }
}

#[async_trait::async_trait]
impl DiscoveryProvider for FmpProvider {
    async fn fetch_delisted_stocks_page_at(
        &self,
        page: u32,
        limit: u32,
    ) -> Result<Vec<finance_query_base::SymbolMatch>> {
        crate::adapters::fmp::quote::company::fetch_delisted_stocks_page_at(page, limit).await
    }
    async fn fetch_delisted_stocks_page(
        &self,
        limit: u32,
        cursor: Option<&finance_query_base::PageCursor>,
    ) -> Result<finance_query_base::ProviderPage<finance_query_base::SymbolMatch>> {
        crate::adapters::fmp::quote::company::fetch_delisted_stocks_page(limit, cursor).await
    }
    async fn fetch_stock_list(&self) -> Result<Vec<finance_query_base::SymbolMatch>> {
        crate::adapters::fmp::discovery::stocks::fetch_stock_list(false).await
    }

    async fn fetch_company_profiles_bulk(
        &self,
        part: u32,
    ) -> Result<Vec<finance_query_base::CompanyProfile>> {
        crate::adapters::fmp::quote::profile::fetch_company_profiles_bulk(part).await
    }

    async fn fetch_symbol_search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        crate::adapters::fmp::discovery::screener::fetch_symbol_search_response(query, limit).await
    }

    async fn fetch_screener(
        &self,
        filters: &finance_query_base::models::discovery::reference::ScreenCriteria,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::ScreenMatch>> {
        crate::adapters::fmp::discovery::screener::fetch_screener_response(filters).await
    }

    async fn fetch_listing_status(
        &self,
        active: bool,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        if active {
            crate::adapters::fmp::discovery::stocks::fetch_stock_list(true).await
        } else {
            crate::adapters::fmp::quote::fetch_delisted_listing_status_response().await
        }
    }
}

#[async_trait::async_trait]
impl CalendarProvider for FmpProvider {
    async fn fetch_market_calendar(
        &self,
        kind: finance_query_base::models::calendar::market::CalendarKind,
        range: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
    ) -> Result<Vec<finance_query_base::models::calendar::market::MarketCalendarEntry>> {
        use finance_query_base::models::calendar::market::CalendarKind;

        if !matches!(
            kind,
            CalendarKind::Earnings
                | CalendarKind::Ipo
                | CalendarKind::Dividend
                | CalendarKind::Split
                | CalendarKind::Economic
        ) {
            return Err(self.not_supported(Operation::from_calendar(kind)));
        }
        let (from, to) = range.ok_or_else(|| {
            finance_query_base::error::FinanceError::invalid_parameter(
                "range",
                "this calendar needs a date range",
            )
        })?;
        crate::adapters::fmp::market::calendars::fetch_market_calendar_response(kind, from, to)
            .await
    }
}

#[async_trait::async_trait]
impl MarketProvider for FmpProvider {
    async fn fetch_market_movers(
        &self,
        direction: finance_query_base::models::market::performance::MoverDirection,
    ) -> Result<Vec<finance_query_base::models::market::performance::MoverQuote>> {
        crate::adapters::fmp::market::market_performance::fetch_market_movers_response(direction)
            .await
    }

    async fn fetch_sector_performance_history(
        &self,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::market::performance::SectorPerformanceHistory>>
    {
        crate::adapters::fmp::market::market_performance::fetch_sector_performance_history_response(
            limit,
        )
        .await
    }

    async fn fetch_sector_performance(
        &self,
    ) -> Result<Vec<finance_query_base::models::market::performance::SectorPerformance>> {
        crate::adapters::fmp::market::market_performance::fetch_sector_performance_response().await
    }

    async fn fetch_sector_pe(
        &self,
    ) -> Result<Vec<finance_query_base::models::market::performance::SectorPe>> {
        crate::adapters::fmp::market::market_performance::fetch_sector_pe_response().await
    }

    async fn fetch_industry_pe(
        &self,
    ) -> Result<Vec<finance_query_base::models::market::performance::IndustryPe>> {
        crate::adapters::fmp::market::market_performance::fetch_industry_pe_response().await
    }
}

#[async_trait::async_trait]
impl ForexProvider for FmpProvider {
    async fn fetch_forex_quote(
        &self,
        from: &str,
        to: &str,
    ) -> Result<finance_query_base::models::forex::ForexQuote> {
        crate::adapters::fmp::forex::fetch_canonical_forex_quote(from, to).await
    }

    async fn fetch_forex_news(
        &self,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::corporate::news::News>> {
        crate::adapters::fmp::corporate::news::fetch_forex_news_response(limit).await
    }
}

#[async_trait::async_trait]
impl IndicesProvider for FmpProvider {
    async fn fetch_index_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::indices::IndexQuote> {
        crate::adapters::fmp::indices::fetch_canonical_index_quote(symbol).await
    }

    async fn fetch_index_constituents(
        &self,
        index: finance_query_base::models::indices::MajorIndex,
    ) -> Result<Vec<finance_query_base::models::indices::IndexConstituent>> {
        crate::adapters::fmp::indices::fetch_index_constituents_response(index).await
    }

    async fn fetch_index_constituent_changes(
        &self,
        index: finance_query_base::models::indices::MajorIndex,
    ) -> Result<Vec<finance_query_base::models::indices::IndexConstituentChange>> {
        crate::adapters::fmp::indices::fetch_index_constituent_changes_response(index).await
    }
}

#[async_trait::async_trait]
impl CommoditiesProvider for FmpProvider {
    async fn fetch_commodity_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::commodities::CommodityQuote> {
        crate::adapters::fmp::commodities::fetch_canonical_commodity_quote(symbol).await
    }
}

#[async_trait::async_trait]
impl CryptoProvider for FmpProvider {
    async fn fetch_crypto_quote(
        &self,
        id: &str,
        vs_currency: &str,
    ) -> Result<finance_query_base::models::crypto::CryptoQuote> {
        crate::adapters::fmp::crypto::fetch_canonical_crypto_quote(id, vs_currency).await
    }

    async fn fetch_crypto_news(
        &self,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::corporate::news::News>> {
        crate::adapters::fmp::corporate::news::fetch_crypto_news_response(limit).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FmpProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn accepts_request_budget(&self) -> bool {
        true
    }

    async fn initialize(&self) -> Result<()> {
        let _ = crate::adapters::fmp::build_client()?;
        Ok(())
    }

    fn rate_limit_remaining(&self) -> Option<f64> {
        crate::adapters::fmp::rate_limiter().and_then(|l| l.available_estimate())
    }

    fn as_quote(&self) -> Option<&dyn QuoteProvider> {
        Some(self)
    }
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
    fn as_fundamentals(&self) -> Option<&dyn FundamentalsProvider> {
        Some(self)
    }
    fn as_corporate(&self) -> Option<&dyn CorporateProvider> {
        Some(self)
    }
    fn as_discovery(&self) -> Option<&dyn DiscoveryProvider> {
        Some(self)
    }
    fn as_calendar(&self) -> Option<&dyn CalendarProvider> {
        Some(self)
    }
    fn as_market(&self) -> Option<&dyn MarketProvider> {
        Some(self)
    }
    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }
    fn as_indices(&self) -> Option<&dyn IndicesProvider> {
        Some(self)
    }
    fn as_commodities(&self) -> Option<&dyn CommoditiesProvider> {
        Some(self)
    }
    fn as_filings(&self) -> Option<&dyn FilingsProvider> {
        Some(self)
    }
}

/// Fetch daily or intraday candles for `[from, to]`, picking the endpoint by
/// interval granularity.
async fn fetch_candles(
    symbol: &str,
    interval: finance_query_base::Interval,
    from: String,
    to: String,
) -> Result<Vec<finance_query_base::models::chart::Candle>> {
    let params = crate::adapters::fmp::quote::HistoricalPriceParams {
        from: Some(from),
        to: Some(to),
    };
    match interval {
        finance_query_base::Interval::OneDay
        | finance_query_base::Interval::OneWeek
        | finance_query_base::Interval::OneMonth
        | finance_query_base::Interval::ThreeMonths => {
            crate::adapters::fmp::quote::fetch_daily_chart_candles(symbol, Some(params)).await
        }
        _ => {
            let code = fmp_interval_str(interval)
                .ok_or_else(|| Operation::Chart.not_supported(Provider::Fmp))?;
            crate::adapters::fmp::quote::fetch_intraday_chart_candles(symbol, code, Some(params))
                .await
        }
    }
}

fn range_dates(range: finance_query_base::TimeRange) -> (String, String) {
    finance_query_base::providers::range_to_dates(range)
}

/// Convert a unix timestamp to YYYY-MM-DD date string.
fn timestamp_to_date_str(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

/// Map finance_query_base::Interval to FMP's intraday interval string. `TwoMinutes`,
/// `NinetyMinutes`, and `FiveDays` have no FMP equivalent (its
/// historical-chart endpoint only documents
/// 1min/5min/15min/30min/1hour/4hour) and return `None`.
fn fmp_interval_str(interval: finance_query_base::Interval) -> Option<&'static str> {
    Some(match interval {
        finance_query_base::Interval::OneMinute => "1min",
        finance_query_base::Interval::FiveMinutes => "5min",
        finance_query_base::Interval::FifteenMinutes => "15min",
        finance_query_base::Interval::ThirtyMinutes => "30min",
        finance_query_base::Interval::OneHour => "1hour",
        finance_query_base::Interval::TwoMinutes
        | finance_query_base::Interval::NinetyMinutes
        | finance_query_base::Interval::FiveDays => {
            return None;
        }
        _ => "1hour",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::Interval;

    #[test]
    fn timestamp_to_date_str_formats_utc_day() {
        // 2024-01-02T00:00:00Z.
        assert_eq!(timestamp_to_date_str(1_704_153_600), "2024-01-02");
        // Within the day still rounds to the same date string.
        assert_eq!(timestamp_to_date_str(1_704_153_600 + 3_600), "2024-01-02");
    }

    #[test]
    fn timestamp_to_date_str_clamps_invalid_to_epoch() {
        assert_eq!(timestamp_to_date_str(i64::MAX), "1970-01-01");
    }

    #[test]
    fn fmp_interval_str_maps_intraday_and_falls_back() {
        assert_eq!(fmp_interval_str(Interval::OneMinute), Some("1min"));
        assert_eq!(fmp_interval_str(Interval::FiveMinutes), Some("5min"));
        assert_eq!(fmp_interval_str(Interval::FifteenMinutes), Some("15min"));
        assert_eq!(fmp_interval_str(Interval::ThirtyMinutes), Some("30min"));
        assert_eq!(fmp_interval_str(Interval::OneHour), Some("1hour"));
        // Daily/weekly/monthly aren't intraday intervals → documented fallback.
        assert_eq!(fmp_interval_str(Interval::OneDay), Some("1hour"));
        assert_eq!(fmp_interval_str(Interval::OneWeek), Some("1hour"));
    }

    #[test]
    fn fmp_interval_str_has_no_mapping_for_unsupported_granularities() {
        assert_eq!(fmp_interval_str(Interval::TwoMinutes), None);
        assert_eq!(fmp_interval_str(Interval::NinetyMinutes), None);
        assert_eq!(fmp_interval_str(Interval::FiveDays), None);
    }

    #[test]
    fn range_dates_returns_well_formed_ordered_bounds() {
        let (from, to) = range_dates(finance_query_base::TimeRange::OneMonth);
        // YYYY-MM-DD shape.
        assert_eq!(from.len(), 10);
        assert_eq!(to.len(), 10);
        assert_eq!(from.matches('-').count(), 2);
        // Start precedes end (lexicographic works for ISO dates).
        assert!(from <= to, "from {from} should be <= to {to}");
    }
}
