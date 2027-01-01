//! Massive (formerly Polygon.io) provider implementation.

use std::borrow::Cow;

use crate::adapters::massive;
use finance_query_base::StockBarsRequest;
use finance_query_base::error::Result;
use finance_query_base::models::quote::QuoteSummaryResponse;
use finance_query_base::providers::Operation;
use finance_query_base::providers::{
    CalendarProvider, ChartProvider, CorporateProvider, CryptoProvider, DiscoveryProvider,
    EconomicProvider, FilingsProvider, ForexProvider, FundamentalsProvider, FuturesProvider,
    IndicesProvider, OptionsProvider, ProviderAdapter, ProviderCore, QuoteProvider,
};

#[doc(hidden)]
pub struct MassiveProvider;

/// A stock ticker in the case Massive serves it under.
///
/// Massive tickers are case-sensitive: preferred shares carry a lowercase `p`
/// (`ABRpD`) and are sent as given; every other ticker is uppercased.
pub(crate) fn massive_ticker(symbol: &str) -> Cow<'_, str> {
    let preferred = symbol.split_once('p').is_some_and(|(root, series)| {
        !root.is_empty()
            && root.bytes().all(|b| b.is_ascii_uppercase())
            && series.bytes().all(|b| b.is_ascii_uppercase())
    });
    if preferred || !symbol.bytes().any(|b| b.is_ascii_lowercase()) {
        Cow::Borrowed(symbol)
    } else {
        Cow::Owned(symbol.to_ascii_uppercase())
    }
}

fn massive_tickers<'a>(symbols: &[&'a str]) -> Vec<Cow<'a, str>> {
    symbols.iter().map(|s| massive_ticker(s)).collect()
}

fn massive_bars_request(request: &StockBarsRequest) -> Result<Cow<'_, StockBarsRequest>> {
    let ticker = massive_ticker(request.symbol());
    if ticker == request.symbol() {
        return Ok(Cow::Borrowed(request));
    }
    let rebuilt = StockBarsRequest::new(
        &ticker,
        request.from(),
        request.to(),
        request.interval(),
        request.adjustment(),
    )?
    .with_sort(request.sort())
    .with_page_size(request.page_size())?;
    Ok(Cow::Owned(rebuilt))
}

impl ProviderCore for MassiveProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Massive
    }
}

#[async_trait::async_trait]
impl QuoteProvider for MassiveProvider {
    async fn fetch_quote(&self, symbol: &str) -> Result<QuoteSummaryResponse> {
        massive::fetch_quote_response(&massive_ticker(symbol)).await
    }

    async fn fetch_quotes_batch(
        &self,
        symbols: &[&str],
    ) -> Result<Vec<(String, QuoteSummaryResponse)>> {
        massive::fetch_quotes_batch_response(
            &massive_tickers(symbols)
                .iter()
                .map(|s| s.as_ref())
                .collect::<Vec<_>>(),
        )
        .await
    }

    async fn fetch_unified_snapshot(
        &self,
        symbols: &[&str],
    ) -> Result<Vec<finance_query_base::models::quote::snapshot::MarketSnapshot>> {
        massive::unified::fetch_unified_snapshot_response(
            &massive_tickers(symbols)
                .iter()
                .map(|s| s.as_ref())
                .collect::<Vec<_>>(),
        )
        .await
    }
}

#[async_trait::async_trait]
impl ChartProvider for MassiveProvider {
    async fn fetch_stock_bars_page(
        &self,
        request: &StockBarsRequest,
        cursor: Option<&finance_query_base::PageCursor>,
    ) -> Result<finance_query_base::ProviderPage<finance_query_base::StockBar>> {
        massive::fetch_stock_bars_page(&*massive_bars_request(request)?, cursor).await
    }
    async fn fetch_chart(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        range: finance_query_base::TimeRange,
    ) -> Result<finance_query_base::models::chart::Chart> {
        massive::fetch_chart_response(&massive_ticker(symbol), interval, range).await
    }

    async fn fetch_chart_range(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        start: i64,
        end: i64,
    ) -> Result<finance_query_base::models::chart::Chart> {
        massive::fetch_chart_range_response(&massive_ticker(symbol), interval, start, end).await
    }

    async fn fetch_grouped_daily(
        &self,
        date: chrono::NaiveDate,
    ) -> Result<Vec<(String, finance_query_base::models::chart::Candle)>> {
        massive::fetch_grouped_daily_response(&date.to_string()).await
    }

    async fn fetch_crypto_grouped_daily(
        &self,
        date: chrono::NaiveDate,
    ) -> Result<Vec<(String, finance_query_base::models::chart::Candle)>> {
        massive::fetch_crypto_grouped_daily_response(&date.to_string()).await
    }

    async fn fetch_forex_grouped_daily(
        &self,
        date: chrono::NaiveDate,
    ) -> Result<Vec<(String, finance_query_base::models::chart::Candle)>> {
        massive::fetch_forex_grouped_daily_response(&date.to_string()).await
    }
}

#[async_trait::async_trait]
impl FundamentalsProvider for MassiveProvider {
    async fn fetch_financials(
        &self,
        symbol: &str,
        stmt_type: finance_query_base::StatementType,
        frequency: finance_query_base::Frequency,
    ) -> Result<finance_query_base::models::fundamentals::FinancialStatement> {
        massive::fetch_financials_response(&massive_ticker(symbol), stmt_type, frequency).await
    }

    async fn fetch_short_interest(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::ShortInterest>> {
        massive::fetch_short_interest_response(&massive_ticker(symbol)).await
    }

    async fn fetch_short_volume(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::ShortVolume>> {
        massive::fetch_short_volume_response(&massive_ticker(symbol)).await
    }

    async fn fetch_share_float(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::ShareFloat> {
        massive::fetch_share_float_response(&massive_ticker(symbol)).await
    }
}

#[async_trait::async_trait]
impl CorporateProvider for MassiveProvider {
    async fn fetch_news(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::news::News>> {
        massive::fetch_news_response(&massive_ticker(symbol)).await
    }

    async fn fetch_symbol_sentiment(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::sentiment::SymbolSentiment> {
        massive::fetch_symbol_sentiment_response(&massive_ticker(symbol)).await
    }

    async fn fetch_events(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::chart::events::ChartEvents> {
        massive::fetch_events_response(&massive_ticker(symbol)).await
    }

    async fn fetch_similar_symbols(
        &self,
        symbol: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::corporate::recommendation::SimilarSymbol>> {
        massive::fetch_similar_symbols_response(&massive_ticker(symbol), limit).await
    }
}

#[async_trait::async_trait]
impl OptionsProvider for MassiveProvider {
    async fn fetch_options(
        &self,
        symbol: &str,
        date: Option<chrono::NaiveDate>,
    ) -> Result<finance_query_base::models::options::Options> {
        massive::fetch_options_response(&massive_ticker(symbol), date).await
    }
}

#[async_trait::async_trait]
impl DiscoveryProvider for MassiveProvider {
    async fn fetch_stock_listings_page(
        &self,
        request: &finance_query_base::StockListingRequest,
        cursor: Option<&finance_query_base::PageCursor>,
    ) -> Result<finance_query_base::ProviderPage<finance_query_base::StockListing>> {
        massive::fetch_stock_listings_page(request, cursor).await
    }
    async fn fetch_symbol_details_at(
        &self,
        symbol: &str,
        date: chrono::NaiveDate,
    ) -> Result<finance_query_base::SymbolDetails> {
        massive::fetch_symbol_details_at(&massive_ticker(symbol), date).await
    }
    async fn fetch_ticker_changes(
        &self,
        id: &str,
    ) -> Result<Vec<finance_query_base::TickerChange>> {
        massive::fetch_ticker_changes(&massive_ticker(id)).await
    }
    async fn fetch_stock_types(&self, locale: &str) -> Result<Vec<finance_query_base::StockType>> {
        massive::fetch_stock_types(locale).await
    }
    async fn fetch_symbol_search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        massive::fetch_symbol_search_response(query, limit).await
    }

    async fn fetch_symbol_details(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::discovery::reference::SymbolDetails> {
        massive::fetch_symbol_details_response(&massive_ticker(symbol)).await
    }

    async fn fetch_exchanges(
        &self,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::ExchangeInfo>> {
        massive::fetch_exchanges_response().await
    }
}

#[async_trait::async_trait]
impl ForexProvider for MassiveProvider {
    async fn fetch_forex_quote(
        &self,
        from: &str,
        to: &str,
    ) -> Result<finance_query_base::models::forex::ForexQuote> {
        massive::fetch_forex_quote_response(from, to).await
    }
}

#[async_trait::async_trait]
impl FuturesProvider for MassiveProvider {
    async fn fetch_futures_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::futures::FuturesQuote> {
        massive::fetch_futures_quote_response(symbol).await
    }
}

#[async_trait::async_trait]
impl IndicesProvider for MassiveProvider {
    async fn fetch_index_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::indices::IndexQuote> {
        massive::fetch_indices_quote_response(symbol).await
    }
}

#[async_trait::async_trait]
impl FilingsProvider for MassiveProvider {
    async fn fetch_filings(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::filings::ProviderFilings> {
        massive::fetch_filings_response(&massive_ticker(symbol)).await
    }

    async fn fetch_filing_sections(
        &self,
        accession_number: &str,
        form: finance_query_base::models::filings::FilingSectionForm,
    ) -> Result<Vec<finance_query_base::models::filings::FilingSection>> {
        massive::fetch_filing_sections_response(None, accession_number, form).await
    }

    async fn fetch_filing_sections_for(
        &self,
        symbol: &str,
        accession_number: &str,
        form: finance_query_base::models::filings::FilingSectionForm,
    ) -> Result<Vec<finance_query_base::models::filings::FilingSection>> {
        massive::fetch_filing_sections_response(
            Some(&massive_ticker(symbol)),
            accession_number,
            form,
        )
        .await
    }

    async fn fetch_risk_factors(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::filings::RiskFactor>> {
        massive::fetch_risk_factors_response(&massive_ticker(symbol)).await
    }
}

#[async_trait::async_trait]
impl CalendarProvider for MassiveProvider {
    /// Massive serves the holiday calendar only; other kinds fall through to
    /// the next routed provider. It lists upcoming holidays only, so a range
    /// starting before today in New York falls through too.
    async fn fetch_market_calendar(
        &self,
        kind: finance_query_base::models::calendar::market::CalendarKind,
        range: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
    ) -> Result<Vec<finance_query_base::models::calendar::market::MarketCalendarEntry>> {
        let today = finance_query_base::support::calendar::new_york_date(chrono::Utc::now());
        if kind != finance_query_base::models::calendar::market::CalendarKind::MarketHoliday
            || range.is_some_and(|(from, _)| from < today)
        {
            return Err(self.not_supported(Operation::from_calendar(kind)));
        }
        let entries = massive::fetch_market_holidays_response().await?;
        let Some((from, to)) = range else {
            return Ok(entries);
        };
        Ok(entries
            .into_iter()
            .filter(|e| e.date.is_some_and(|date| (from..=to).contains(&date)))
            .collect())
    }
}

#[async_trait::async_trait]
impl CryptoProvider for MassiveProvider {
    async fn fetch_crypto_quote(
        &self,
        from: &str,
        to: &str,
    ) -> Result<finance_query_base::models::crypto::CryptoQuote> {
        massive::fetch_crypto_quote_response(from, to).await
    }
}

#[async_trait::async_trait]
impl EconomicProvider for MassiveProvider {
    async fn fetch_economic_series(
        &self,
        series_id: &str,
    ) -> Result<finance_query_base::models::economic::EconomicSeries> {
        massive::fetch_economic_series_response(series_id).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for MassiveProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn accepts_request_budget(&self) -> bool {
        true
    }

    async fn initialize(&self) -> Result<()> {
        let _ = massive::build_client()?;
        Ok(())
    }

    fn rate_limit_remaining(&self) -> Option<f64> {
        massive::rate_limiter().and_then(|l| l.available_estimate())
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
    fn as_options(&self) -> Option<&dyn OptionsProvider> {
        Some(self)
    }
    fn as_discovery(&self) -> Option<&dyn DiscoveryProvider> {
        Some(self)
    }
    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }
    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }
    fn as_indices(&self) -> Option<&dyn IndicesProvider> {
        Some(self)
    }
    fn as_futures(&self) -> Option<&dyn FuturesProvider> {
        Some(self)
    }
    fn as_filings(&self) -> Option<&dyn FilingsProvider> {
        Some(self)
    }
    fn as_calendar(&self) -> Option<&dyn CalendarProvider> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Days, NaiveDate, Utc};
    use finance_query_base::error::FinanceError;
    use finance_query_base::models::calendar::market::{CalendarKind, MarketCalendarEntry};
    use finance_query_base::support::keys::{self, KeyMap, ScopedKey, scope};
    use std::sync::Arc;
    use std::time::Duration;

    fn days_from_today(days: u64) -> NaiveDate {
        Utc::now()
            .date_naive()
            .checked_add_days(Days::new(days))
            .unwrap()
    }

    async fn holidays(
        dates: &[NaiveDate],
        range: (NaiveDate, NaiveDate),
    ) -> Result<Vec<MarketCalendarEntry>> {
        let mut server = mockito::Server::new_async().await;
        let body: Vec<_> = dates
            .iter()
            .map(|d| serde_json::json!({ "date": d.to_string(), "status": "closed" }))
            .collect();
        let _m = server
            .mock("GET", "/v1/marketstatus/upcoming")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_body(serde_json::json!(body).to_string())
            .create_async()
            .await;
        let mut key = ScopedKey::new("test-key".into(), Duration::from_secs(5));
        key.base_url = Some(server.url());

        keys::scope(
            Arc::new([("massive", key)].into()),
            MassiveProvider.fetch_market_calendar(CalendarKind::MarketHoliday, Some(range)),
        )
        .await
    }

    #[tokio::test]
    async fn holidays_outside_the_range_are_dropped() {
        let dates = [
            days_from_today(5),
            days_from_today(10),
            days_from_today(20),
            days_from_today(30),
            days_from_today(40),
        ];

        let entries = holidays(&dates, (dates[1], dates[3])).await.unwrap();

        let kept: Vec<_> = entries.iter().filter_map(|e| e.date).collect();
        assert_eq!(kept, dates[1..4]);
    }

    #[tokio::test]
    async fn a_range_starting_in_the_past_is_not_supported() {
        let past = NaiveDate::from_ymd_opt(2001, 1, 1).unwrap();

        let err = holidays(&[days_from_today(5)], (past, days_from_today(30)))
            .await
            .unwrap_err();

        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err:?}");
    }

    async fn with_server<F: std::future::Future>(server: &mockito::Server, f: F) -> F::Output {
        let mut key = ScopedKey::new("test-key".into(), Duration::from_secs(5));
        key.base_url = Some(server.url());
        scope(Arc::new(KeyMap::from([("massive", key)])), f).await
    }

    #[test]
    fn tickers_keep_a_preferred_p_and_uppercase_the_rest() {
        for (input, sent) in [
            ("aapl", "AAPL"),
            ("Aapl", "AAPL"),
            ("AAPL", "AAPL"),
            ("brk.b", "BRK.B"),
            ("ABRpD", "ABRpD"),
            ("ABRp", "ABRp"),
            ("abrpd", "ABRPD"),
            ("pABR", "PABR"),
            ("I:SPX", "I:SPX"),
            ("x:btcusd", "X:BTCUSD"),
        ] {
            assert_eq!(massive_ticker(input), sent, "{input}");
        }
    }

    #[tokio::test]
    async fn a_lowercase_chart_request_asks_for_the_uppercase_ticker() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/v2/aggs/ticker/AAPL/range/".into()),
            )
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"ticker":"AAPL","status":"OK","resultsCount":1,"results":[{"o":1.0,"h":2.0,"l":0.5,"c":1.5,"v":100.0,"t":1704067200000}]}"#)
            .create_async()
            .await;

        let chart = with_server(
            &server,
            MassiveProvider.fetch_chart(
                "aapl",
                finance_query_base::Interval::OneDay,
                finance_query_base::TimeRange::OneMonth,
            ),
        )
        .await
        .unwrap();

        mock.assert_async().await;
        assert_eq!(chart.candles.len(), 1);
    }

    #[tokio::test]
    async fn a_lowercase_short_interest_request_asks_for_the_uppercase_ticker() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/stocks/v1/short-interest")
            .match_query(mockito::Matcher::UrlEncoded(
                "ticker".into(),
                "AAPL".into(),
            ))
            .with_body(r#"{"status":"OK","results":[{"settlement_date":"2024-01-12","short_interest":100}]}"#)
            .create_async()
            .await;

        let rows = with_server(&server, MassiveProvider.fetch_short_interest("aapl"))
            .await
            .unwrap();

        mock.assert_async().await;
        assert_eq!(rows.len(), 1);
    }

    #[tokio::test]
    async fn a_preferred_quote_request_keeps_the_lowercase_p() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/v2/snapshot/locale/us/markets/stocks/tickers/ABRpD")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"status":"OK","ticker":{"ticker":"ABRpD","prevDay":{"c":20.0}}}"#)
            .create_async()
            .await;

        let quote = with_server(&server, MassiveProvider.fetch_quote("ABRpD"))
            .await
            .unwrap();

        mock.assert_async().await;
        assert_eq!(quote.symbol, "ABRpD");
    }
}
