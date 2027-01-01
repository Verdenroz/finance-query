//! Financial Modeling Prep (FMP) provider implementation.

use chrono::{Datelike, NaiveDate};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::providers::{
    CalendarProvider, ChartProvider, CommoditiesProvider, CorporateProvider, CryptoProvider,
    DiscoveryProvider, FilingsProvider, ForexProvider, FundamentalsProvider, IndicesProvider,
    MarketProvider, Operation, Provider, ProviderAdapter, ProviderCore, QuoteProvider,
};
use finance_query_base::support::common::crypto_chart::range_start;
use finance_query_base::support::common::sessions::{SESSION_LOOKBACK_DAYS, last_sessions};
use finance_query_base::{Interval, TimeRange};

use crate::adapters::fmp::quote::bars::MINUTE_WINDOW_DAYS;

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
        interval: Interval,
        range: TimeRange,
    ) -> Result<finance_query_base::models::chart::Chart> {
        let candles = range_candles(symbol, interval, range, chrono::Utc::now()).await?;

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
        interval: Interval,
        start: i64,
        end: i64,
    ) -> Result<finance_query_base::models::chart::Chart> {
        // FMP days are New York days, so a UTC date would skip the evening bars.
        let day = |ts: i64, name: &str| {
            chrono::DateTime::from_timestamp(ts, 0)
                .map(finance_query_base::support::calendar::new_york_date)
                .ok_or_else(|| {
                    FinanceError::invalid_parameter(name, format!("{ts} is out of range"))
                })
        };
        let (from, to) = (day(start, "start")?, day(end, "end")?);
        let candles = fetch_candles(symbol, interval, from, to, Operation::ChartRange).await?;
        let candles = within_window(candles, start, end);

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
/// publishes no raw SEC filing surface, only insider, congressional, and
/// fails-to-deliver data, so it reports `NotSupported` there and dispatch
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
        limit: u32,
        page: u32,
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
    ) -> Result<finance_query_base::models::discovery::reference::ScreenResults> {
        crate::adapters::fmp::discovery::screener::fetch_screener_response(filters).await
    }

    async fn fetch_listing_status(
        &self,
        status: finance_query_base::ListingStatus,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        if status == finance_query_base::ListingStatus::Active {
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

/// Fetch daily or intraday candles for `[from, to]`.
///
/// Intervals FMP does not serve natively, and minute windows it would return
/// only part of, are `NotSupported` so dispatch falls through to the next provider.
async fn fetch_candles(
    symbol: &str,
    interval: Interval,
    from: NaiveDate,
    to: NaiveDate,
    operation: Operation,
) -> Result<Vec<finance_query_base::models::chart::Candle>> {
    let unsupported = || operation.not_supported(Provider::Fmp);
    if interval == Interval::OneDay {
        return crate::adapters::fmp::quote::fetch_daily_chart_candles(symbol, from, to).await;
    }
    let params = crate::adapters::fmp::quote::HistoricalPriceParams {
        from: Some(from.to_string()),
        to: Some(to.to_string()),
    };
    let code = fmp_interval_str(interval).ok_or_else(unsupported)?;
    if interval == Interval::OneMinute && (to - from).num_days() >= MINUTE_WINDOW_DAYS {
        return Err(unsupported());
    }
    crate::adapters::fmp::quote::fetch_intraday_chart_candles(symbol, code, Some(params)).await
}

async fn range_candles(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<finance_query_base::models::chart::Candle>> {
    let sessions = match range {
        TimeRange::OneDay => Some(1),
        TimeRange::FiveDays => Some(5),
        _ => None,
    }
    .filter(|_| !trades_around_the_clock(symbol));
    let (from, to) = range_dates_at(range, now, sessions.is_some());
    let Some(sessions) = sessions else {
        if !trades_around_the_clock(symbol) {
            return fetch_candles(symbol, interval, from, to, Operation::Chart).await;
        }
        return round_the_clock_candles(symbol, interval, range, now, from, to).await;
    };
    let candles = if interval == Interval::OneMinute && sessions == 1 {
        newest_minute_candles(symbol, from, to).await?
    } else {
        fetch_candles(symbol, interval, from, to, Operation::Chart).await?
    };
    Ok(last_sessions(candles, sessions))
}

/// Days fetched before `from` for a 24-hour pair: one for New York days
/// starting after UTC ones, plus a forex weekend that runs into a holiday.
const ROUND_THE_CLOCK_LOOKBACK_DAYS: i64 = 5;

/// Bars of `range` for a crypto or forex pair, counted back from the end of the
/// newest bar (or `now`, if sooner), so a forex range asked for over a weekend
/// or holiday still holds the last trading hours.
async fn round_the_clock_candles(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
    now: chrono::DateTime<chrono::Utc>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<finance_query_base::models::chart::Candle>> {
    let from = from - chrono::Duration::days(ROUND_THE_CLOCK_LOOKBACK_DAYS);
    let minute_day = interval == Interval::OneMinute && range == TimeRange::OneDay;
    let candles = if minute_day {
        newest_minute_candles(symbol, from, to).await?
    } else {
        fetch_candles(symbol, interval, from, to, Operation::Chart).await?
    };
    let Some(newest) = candles.last().map(|c| c.timestamp) else {
        return Ok(candles);
    };
    let end = now.timestamp().min(newest + interval.duration_secs());
    let start = range_start(range, end);
    let candles = match candles.first() {
        Some(first) if minute_day && first.timestamp > start => {
            let new_york_day = |t: i64| {
                chrono::DateTime::from_timestamp(t, 0)
                    .map(finance_query_base::support::calendar::new_york_date)
            };
            match (new_york_day(start), new_york_day(newest)) {
                (Some(first_day), Some(last_day)) => {
                    fetch_candles(symbol, interval, first_day, last_day, Operation::Chart).await?
                }
                _ => candles,
            }
        }
        _ => candles,
    };
    Ok(within_window(candles, start, end))
}

/// Walks back one minute window at a time to the newest one holding bars.
async fn newest_minute_candles(
    symbol: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<finance_query_base::models::chart::Candle>> {
    let mut last = to;
    loop {
        let first = (last - chrono::Duration::days(MINUTE_WINDOW_DAYS - 1)).max(from);
        let candles =
            fetch_candles(symbol, Interval::OneMinute, first, last, Operation::Chart).await?;
        if !candles.is_empty() || first == from {
            return Ok(candles);
        }
        last = first - chrono::Duration::days(1);
    }
}

/// Candles stamped within `[start, end]`: FMP is queried by whole days, so
/// it returns bars outside the window.
fn within_window(
    mut candles: Vec<finance_query_base::models::chart::Candle>,
    start: i64,
    end: i64,
) -> Vec<finance_query_base::models::chart::Candle> {
    candles.retain(|c| (start..=end).contains(&c.timestamp));
    candles
}

/// Whether `symbol` is an FMP crypto or forex pair (`BTCUSD`, `EURUSD`), which
/// trades around the clock instead of in New York sessions.
fn trades_around_the_clock(symbol: &str) -> bool {
    const QUOTES: [&str; 12] = [
        "USD", "USDT", "USDC", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD", "BTC", "ETH",
    ];
    symbol.len() >= 6
        && symbol
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && QUOTES.iter().any(|quote| {
            symbol
                .strip_suffix(quote)
                .is_some_and(|base| base.len() >= 3)
        })
}

/// Ends on the UTC date, the day crypto and forex bars run on; year-to-date
/// starts on January 1 of the New York year, and one and five day ranges cut
/// to sessions reach back far enough to hold them.
fn range_dates_at(
    range: TimeRange,
    now: chrono::DateTime<chrono::Utc>,
    cut_to_sessions: bool,
) -> (NaiveDate, NaiveDate) {
    let to = now.date_naive();
    let from = match range {
        TimeRange::YearToDate => {
            let year = finance_query_base::support::calendar::new_york_date(now).year();
            NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(to)
        }
        TimeRange::OneDay | TimeRange::FiveDays if cut_to_sessions => {
            to - chrono::Duration::days(SESSION_LOOKBACK_DAYS)
        }
        _ => to - chrono::Duration::days(range.approx_duration_secs() / 86_400),
    };
    (from, to)
}

/// FMP's native intraday intervals; its historical-chart endpoint documents
/// 1min/5min/15min/30min/1hour/4hour.
fn fmp_interval_str(interval: Interval) -> Option<&'static str> {
    match interval {
        Interval::OneMinute => Some("1min"),
        Interval::FiveMinutes => Some("5min"),
        Interval::FifteenMinutes => Some("15min"),
        Interval::ThirtyMinutes => Some("30min"),
        Interval::OneHour => Some("1hour"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_to_date_on_new_years_eve_evening_keeps_the_new_york_year_and_the_utc_end() {
        let evening = "2027-01-01T01:30:00Z".parse().unwrap();
        let day = |s: &str| s.parse::<NaiveDate>().unwrap();

        assert_eq!(
            range_dates_at(TimeRange::YearToDate, evening, false),
            (day("2026-01-01"), day("2027-01-01"))
        );
        assert_eq!(
            range_dates_at(TimeRange::OneDay, evening, true).1,
            day("2027-01-01")
        );
    }

    #[test]
    fn fmp_interval_str_maps_native_intraday_intervals_only() {
        assert_eq!(fmp_interval_str(Interval::OneMinute), Some("1min"));
        assert_eq!(fmp_interval_str(Interval::FiveMinutes), Some("5min"));
        assert_eq!(fmp_interval_str(Interval::FifteenMinutes), Some("15min"));
        assert_eq!(fmp_interval_str(Interval::ThirtyMinutes), Some("30min"));
        assert_eq!(fmp_interval_str(Interval::OneHour), Some("1hour"));
        for interval in [
            Interval::TwoMinutes,
            Interval::NinetyMinutes,
            Interval::OneDay,
            Interval::FiveDays,
            Interval::OneWeek,
            Interval::OneMonth,
            Interval::ThreeMonths,
        ] {
            assert_eq!(fmp_interval_str(interval), None, "{interval:?}");
        }
    }

    #[test]
    fn within_window_drops_bars_outside_the_bounds() {
        use finance_query_base::models::chart::Candle;
        let bar = |t: i64| Candle::__new(t, 1.0, 2.0, 0.5, 1.5, 10.0, None, None);
        let candles = vec![bar(100), bar(200), bar(300), bar(400)];
        let kept = within_window(candles, 200, 300);
        let stamps: Vec<i64> = kept.iter().map(|c| c.timestamp).collect();
        assert_eq!(stamps, [200, 300]);
    }

    #[tokio::test]
    async fn coarser_than_daily_intervals_are_not_supported() {
        for interval in [Interval::OneWeek, Interval::OneMonth, Interval::ThreeMonths] {
            let err = FmpProvider
                .fetch_chart("AAPL", interval, TimeRange::OneYear)
                .await
                .unwrap_err();
            assert!(
                matches!(
                    err,
                    FinanceError::NotSupported {
                        operation: Operation::Chart,
                        ..
                    }
                ),
                "{interval:?}: {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn minute_windows_longer_than_fmp_serves_are_not_supported() {
        let err = FmpProvider
            .fetch_chart("AAPL", Interval::OneMinute, TimeRange::FiveDays)
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err:?}");

        let err = FmpProvider
            .fetch_chart_range("AAPL", Interval::OneMinute, 1_704_153_600, 1_704_499_200)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                FinanceError::NotSupported {
                    operation: Operation::ChartRange,
                    ..
                }
            ),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn out_of_range_chart_bounds_are_invalid() {
        let err = FmpProvider
            .fetch_chart_range("AAPL", Interval::OneDay, i64::MAX, i64::MAX)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn a_range_starting_on_a_new_york_evening_queries_that_new_york_day() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/stable/historical-chart/5min")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("from".into(), "2026-12-21".into()),
                mockito::Matcher::UrlEncoded("to".into(), "2026-12-21".into()),
            ]))
            .with_body(
                r#"[{"date":"2026-12-21 19:30:00","open":1.0,"high":2.0,"low":0.5,"close":1.5,"volume":10}]"#,
            )
            .expect(1)
            .create_async()
            .await;
        let mut key = finance_query_base::support::keys::ScopedKey::new(
            "test-key".into(),
            std::time::Duration::from_secs(5),
        );
        key.base_url = Some(server.url());
        let keys = finance_query_base::support::keys::KeyMap::from([("fmp", key)]);

        let start = 1_797_897_600;
        let chart = finance_query_base::support::keys::scope(
            std::sync::Arc::new(keys),
            FmpProvider.fetch_chart_range("BTCUSD", Interval::FiveMinutes, start, start + 10_800),
        )
        .await
        .unwrap();

        mock.assert_async().await;
        let stamps: Vec<i64> = chart.candles.iter().map(|c| c.timestamp).collect();
        assert_eq!(stamps, [start + 1_800]);
    }

    #[test]
    fn range_dates_span_the_range_ending_today() {
        let (from, to) = range_dates_at(TimeRange::OneMonth, chrono::Utc::now(), false);
        assert_eq!(to, chrono::Utc::now().date_naive());
        assert_eq!((to - from).num_days(), 30);

        let (from, _) = range_dates_at(TimeRange::YearToDate, chrono::Utc::now(), false);
        assert_eq!(from.ordinal(), 1);
    }

    const SESSIONS: [&str; 12] = [
        "2025-05-15",
        "2025-05-16",
        "2025-05-19",
        "2025-05-20",
        "2025-05-21",
        "2025-05-22",
        "2025-05-23",
        "2025-05-27",
        "2025-05-28",
        "2025-05-29",
        "2025-05-30",
        "2025-06-02",
    ];

    async fn with_server<T>(
        server: &mockito::Server,
        fetch: impl std::future::Future<Output = Result<T>>,
    ) -> T {
        let mut key = finance_query_base::support::keys::ScopedKey::new(
            "test-key".into(),
            std::time::Duration::from_secs(5),
        );
        key.base_url = Some(server.url());
        let keys = std::sync::Arc::new([("fmp", key)].into_iter().collect());
        finance_query_base::support::keys::scope(keys, fetch)
            .await
            .unwrap()
    }

    /// Sessions of the bars returned at `now` by a server holding `SESSIONS`
    /// up to that day and answering only the requested window.
    async fn sessions_at(now: &str, interval: Interval, range: TimeRange) -> Vec<String> {
        let now: chrono::DateTime<chrono::Utc> = now.parse().unwrap();
        let today = finance_query_base::support::calendar::new_york_date(now).to_string();
        let mut server = mockito::Server::new_async().await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex("^/stable/historical-".into()),
            )
            .with_body_from_request(move |request| {
                let url = request.path_and_query();
                let param = |name: &str| {
                    url.split(['?', '&'])
                        .find_map(|pair| pair.strip_prefix(name))
                        .unwrap()
                };
                let (from, to) = (param("from="), param("to="));
                let times: &[&str] = if url.starts_with("/stable/historical-chart/") {
                    &[" 09:30:00", " 15:55:00"]
                } else {
                    &[""]
                };
                let rows: Vec<_> = SESSIONS
                    .iter()
                    .filter(|d| (from..=to).contains(*d) && **d < today.as_str())
                    .flat_map(|day| {
                        times.iter().map(move |time| {
                            serde_json::json!({"date": format!("{day}{time}"),
                                "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0})
                        })
                    })
                    .collect();
                serde_json::Value::from(rows).to_string().into()
            })
            .create_async()
            .await;
        let candles = with_server(&server, range_candles("AAPL", interval, range, now)).await;
        let mut days: Vec<String> = candles
            .iter()
            .map(|c| {
                let at = chrono::DateTime::from_timestamp(c.timestamp, 0).unwrap();
                finance_query_base::support::calendar::new_york_date(at).to_string()
            })
            .collect();
        days.dedup();
        days
    }

    #[tokio::test]
    async fn short_ranges_on_a_sunday_end_on_friday() {
        let sunday = "2025-06-01T16:00:00Z";
        for interval in [Interval::FiveMinutes, Interval::OneDay] {
            assert_eq!(
                sessions_at(sunday, interval, TimeRange::OneDay).await,
                ["2025-05-30"],
                "{interval:?}"
            );
            assert_eq!(
                sessions_at(sunday, interval, TimeRange::FiveDays).await,
                SESSIONS[6..11],
                "{interval:?}"
            );
        }
    }

    #[tokio::test]
    async fn short_ranges_on_monday_before_the_open_end_on_friday() {
        let monday = "2025-06-02T12:00:00Z";
        for interval in [Interval::FiveMinutes, Interval::OneDay] {
            assert_eq!(
                sessions_at(monday, interval, TimeRange::OneDay).await,
                ["2025-05-30"],
                "{interval:?}"
            );
            assert_eq!(
                sessions_at(monday, interval, TimeRange::FiveDays).await,
                SESSIONS[6..11],
                "{interval:?}"
            );
        }
    }

    #[tokio::test]
    async fn short_ranges_after_a_holiday_skip_it() {
        let tuesday = "2025-05-27T12:00:00Z";
        for interval in [Interval::FiveMinutes, Interval::OneDay] {
            assert_eq!(
                sessions_at(tuesday, interval, TimeRange::OneDay).await,
                ["2025-05-23"],
                "{interval:?}"
            );
            assert_eq!(
                sessions_at(tuesday, interval, TimeRange::FiveDays).await,
                SESSIONS[2..7],
                "{interval:?}"
            );
        }
    }

    #[test]
    fn crypto_and_forex_pairs_trade_around_the_clock() {
        for symbol in ["BTCUSD", "EURUSD", "ETHBTC", "DOGEUSDT"] {
            assert!(trades_around_the_clock(symbol), "{symbol}");
        }
        for symbol in ["AAPL", "GOOGL", "BRK.B", "SPY", "VOD.L"] {
            assert!(!trades_around_the_clock(symbol), "{symbol}");
        }
    }

    /// Hourly bars of `range` for BTCUSD at `now` from a server that serves
    /// every New York hour of each requested day up to `now`.
    async fn crypto_hours_at(now: &str, range: TimeRange) -> Vec<i64> {
        pair_hours_at("BTCUSD", Interval::FiveMinutes, now, range, |_| true).await
    }

    /// Forex trades from Sunday 17:00 to Friday 17:00 New York time, and this
    /// mock also closes it on December 25.
    fn forex_open(at: chrono::NaiveDateTime) -> bool {
        use chrono::{Timelike, Weekday};
        let evening = at.hour() >= 17;
        let weekend = match at.weekday() {
            Weekday::Fri => evening,
            Weekday::Sat => true,
            Weekday::Sun => !evening,
            _ => false,
        };
        !weekend && (at.month(), at.day()) != (12, 25)
    }

    async fn forex_hours_at(interval: Interval, now: &str, range: TimeRange) -> Vec<i64> {
        pair_hours_at("EURUSD", interval, now, range, forex_open).await
    }

    /// Bars of `range` for `symbol` at `now` from a server that serves every
    /// New York hour of each requested day up to `now` for which `open` holds.
    async fn pair_hours_at(
        symbol: &'static str,
        interval: Interval,
        now: &str,
        range: TimeRange,
        open: fn(chrono::NaiveDateTime) -> bool,
    ) -> Vec<i64> {
        let now: chrono::DateTime<chrono::Utc> = now.parse().unwrap();
        let mut server = mockito::Server::new_async().await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex("^/stable/historical-chart/".into()),
            )
            .with_body_from_request(move |request| {
                let url = request.path_and_query();
                let param = |name: &str| {
                    let value = url
                        .split(['?', '&'])
                        .find_map(|pair| pair.strip_prefix(name))
                        .unwrap();
                    value.parse::<NaiveDate>().unwrap()
                };
                let (from, to) = (param("from="), param("to="));
                let rows: Vec<_> = from
                    .iter_days()
                    .take_while(|day| *day <= to)
                    .flat_map(|day| (0..24).map(move |hour| day.and_hms_opt(hour, 0, 0).unwrap()))
                    .filter(|at| {
                        open(*at)
                            && crate::adapters::fmp::quote::bars::new_york_seconds(*at)
                                .is_some_and(|t| t <= now.timestamp())
                    })
                    .map(|at| {
                        serde_json::json!({"date": at.format("%Y-%m-%d %H:%M:%S").to_string(),
                            "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0})
                    })
                    .collect();
                serde_json::Value::from(rows).to_string().into()
            })
            .create_async()
            .await;

        let candles = with_server(&server, range_candles(symbol, interval, range, now)).await;
        candles.iter().map(|c| c.timestamp).collect()
    }

    fn hourly_from(start: &str, hours: i64) -> Vec<i64> {
        let start = start.parse::<chrono::DateTime<chrono::Utc>>().unwrap();
        (0..hours).map(|h| start.timestamp() + h * 3_600).collect()
    }

    #[tokio::test]
    async fn one_day_of_crypto_after_new_york_midnight_keeps_the_trailing_day() {
        assert_eq!(
            crypto_hours_at("2025-06-03T04:30:00Z", TimeRange::OneDay).await,
            hourly_from("2025-06-02T05:00:00Z", 24)
        );
    }

    #[tokio::test]
    async fn one_day_of_crypto_in_the_new_york_afternoon_keeps_the_trailing_day() {
        assert_eq!(
            crypto_hours_at("2025-06-03T20:00:00Z", TimeRange::OneDay).await,
            hourly_from("2025-06-02T20:00:00Z", 25)
        );
    }

    #[tokio::test]
    async fn one_day_of_crypto_before_utc_dawn_keeps_the_trailing_day() {
        assert_eq!(
            crypto_hours_at("2025-06-03T02:00:00Z", TimeRange::OneDay).await,
            hourly_from("2025-06-02T02:00:00Z", 25)
        );
    }

    #[tokio::test]
    async fn five_days_of_crypto_keep_the_trailing_five_days() {
        assert_eq!(
            crypto_hours_at("2025-06-03T20:00:00Z", TimeRange::FiveDays).await,
            hourly_from("2025-05-29T20:00:00Z", 5 * 24 + 1)
        );
    }

    #[tokio::test]
    async fn one_day_of_forex_on_a_sunday_morning_keeps_fridays_trailing_day() {
        // Forex closed at 21:00Z on Friday 2025-06-06.
        for interval in [Interval::FiveMinutes, Interval::OneMinute] {
            assert_eq!(
                forex_hours_at(interval, "2025-06-08T14:00:00Z", TimeRange::OneDay).await,
                hourly_from("2025-06-05T21:00:00Z", 24),
                "{interval:?}"
            );
        }
    }

    #[tokio::test]
    async fn five_days_of_forex_over_a_weekend_end_at_fridays_close() {
        assert_eq!(
            forex_hours_at(
                Interval::FiveMinutes,
                "2025-06-08T14:00:00Z",
                TimeRange::FiveDays
            )
            .await,
            hourly_from("2025-06-01T21:00:00Z", 120)
        );
    }

    #[tokio::test]
    async fn one_day_of_forex_after_a_christmas_friday_keeps_the_last_trading_day() {
        // 2026-12-25 is a Friday; the last bar is 23:00 New York on Thursday.
        for interval in [Interval::FiveMinutes, Interval::OneMinute] {
            assert_eq!(
                forex_hours_at(interval, "2026-12-27T14:00:00Z", TimeRange::OneDay).await,
                hourly_from("2026-12-24T05:00:00Z", 24),
                "{interval:?}"
            );
        }
    }

    #[tokio::test]
    async fn one_day_of_minute_bars_reaches_back_over_a_long_weekend() {
        let tuesday = "2025-05-27T12:00:00Z";
        assert_eq!(
            sessions_at(tuesday, Interval::OneMinute, TimeRange::OneDay).await,
            ["2025-05-23"]
        );
    }
}
