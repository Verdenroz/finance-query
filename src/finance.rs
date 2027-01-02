use crate::constants::Region;
use crate::constants::industries::Industry;
use crate::constants::screeners::Screener;
use crate::constants::sectors::Sector;
use crate::error::{FinanceError, Result};
use crate::models::corporate::earnings_transcript::EarningsTranscript;
use crate::models::discovery::screeners::{ScreenerOptions, ScreenerResults};
use crate::models::discovery::search::SearchResults;
use crate::models::market::industries::IndustryData;
use crate::models::market::sectors::SectorData;
use finance_query_yahoo::adapters::yahoo;

// Re-export options for convenience
use crate::models::discovery::lookup::LookupOptions;
use crate::models::discovery::search::SearchOptions;

/// Search for stock symbols and companies
///
/// # Arguments
///
/// * `query` - Search term (company name, symbol, etc.)
/// * `options` - Search configuration options
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, SearchOptions, Region};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Simple search with defaults
/// let results = finance::search("Apple", &SearchOptions::default()).await?;
/// println!("Found {} results", results.result_count());
///
/// // Search with custom options
/// let options = SearchOptions::new()
///     .quotes_count(10)
///     .news_count(5)
///     .enable_research_reports(true)
///     .region(Region::Canada);
/// let results = finance::search("NVDA", &options).await?;
/// println!("Found {} quotes", results.quotes.len());
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] when the quote and news counts
/// are both zero and research reports are off, a search that can only
/// return nothing.
pub async fn search(query: &str, options: &SearchOptions) -> Result<SearchResults> {
    if options.get_quotes_count() == 0
        && options.get_news_count() == 0
        && !options.get_enable_research_reports()
    {
        return Err(FinanceError::invalid_parameter(
            "quotes_count",
            "quotes_count and news_count are both 0 with research reports off",
        ));
    }
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    let results = client.search(query, options).await;
    #[cfg(feature = "sentiment")]
    let results = results.map(|mut r| {
        for article in r.news.0.iter_mut() {
            if let Some(title) = article.title.as_deref() {
                article.sentiment = Some(crate::models::sentiment::analyze(title));
            }
        }
        r
    });
    results
}

/// Look up symbols by type (equity, ETF, mutual fund, index, future, currency, cryptocurrency)
///
/// Unlike search, lookup specializes in discovering tickers filtered by asset type.
/// Optionally fetches logo URLs via an additional API call.
///
/// # Arguments
///
/// * `query` - Search term (company name, symbol, etc.)
/// * `options` - Lookup configuration options
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, LookupOptions, LookupType, Region};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Simple lookup with defaults
/// let results = finance::lookup("Apple", &LookupOptions::default()).await?;
/// println!("Found {} results", results.result_count());
///
/// // Lookup equities with logos
/// let options = LookupOptions::new()
///     .lookup_type(LookupType::Equity)
///     .count(10)
///     .include_logo(true);
/// let results = finance::lookup("NVDA", &options).await?;
/// for quote in &results.quotes {
///     println!("{}: {:?}", quote.symbol, quote.logo_url);
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] when the options' count is zero.
pub async fn lookup(
    query: &str,
    options: &LookupOptions,
) -> Result<crate::models::discovery::lookup::LookupResults> {
    if options.get_count() == 0 {
        return Err(FinanceError::invalid_parameter(
            "count",
            "must be at least 1",
        ));
    }
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    client.lookup(query, options).await
}

/// Fetch data from a predefined Yahoo Finance screener
///
/// Returns stocks/funds matching the criteria of the selected screener, one page at a time.
/// `ScreenerResults::total` reports the matches across all pages.
///
/// # Arguments
///
/// * `screener` - The predefined screener to use
/// * `options` - Page size (1 to 250) and the index of the first result
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, Screener, ScreenerOptions};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let options = ScreenerOptions::default();
///
/// // Get top gainers
/// let gainers = finance::screener(Screener::DayGainers, &options).await?;
/// println!("Top gainers: {:#?}", gainers);
///
/// // Get the second page of the most shorted stocks
/// let page = ScreenerOptions::new().count(25)?.offset(25);
/// let shorted = finance::screener(Screener::MostShortedStocks, &page).await?;
/// # Ok(())
/// # }
/// ```
pub async fn screener(screener: Screener, options: &ScreenerOptions) -> Result<ScreenerResults> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::discovery::screeners::fetch(&client, screener, options).await
}

mod sealed {
    /// Keeps `CustomScreenerField` implementable only in this crate.
    pub trait Sealed {}
}

/// A custom screener field set the Yahoo screener can run: [`EquityField`](crate::EquityField)
/// or [`FundField`](crate::FundField).
///
/// Sealed: only those two implement it.
pub trait CustomScreenerField: crate::ScreenerField + sealed::Sealed {
    #[doc(hidden)]
    fn run(
        query: &crate::ScreenerQuery<Self>,
    ) -> impl std::future::Future<Output = Result<crate::CustomScreenerResults<Self>>> + Send;
}

async fn run_custom_screener<F: yahoo::discovery::screeners::WireField>(
    query: &crate::ScreenerQuery<F>,
) -> Result<crate::CustomScreenerResults<F>> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::discovery::screeners::fetch_custom(&client, query).await
}

macro_rules! custom_screener_field {
    ($($field:ty),*) => {
        $(
            impl sealed::Sealed for $field {}

            impl CustomScreenerField for $field {
                fn run(
                    query: &crate::ScreenerQuery<Self>,
                ) -> impl std::future::Future<Output = Result<crate::CustomScreenerResults<Self>>> + Send {
                    run_custom_screener(query)
                }
            }
        )*
    };
}

custom_screener_field!(crate::EquityField, crate::FundField);

/// Execute a custom screener query
///
/// Use [`EquityScreenerQuery`][crate::EquityScreenerQuery] for stock screeners
/// or [`FundScreenerQuery`][crate::FundScreenerQuery] for mutual fund screeners.
/// The page carries the requested columns; follow
/// [`ScreenerQuery::page_after`][crate::ScreenerQuery::page_after] to fetch the next one.
///
/// Sends Yahoo's default language and region (`en-US`, `US`): this function
/// takes no region, and `Providers::scope` does not carry one.
///
/// # Examples
///
/// ```no_run
/// use finance_query::{
///     EquityField, EquityRegion, EquityScreenerQuery, Region, SortOrder, finance,
/// };
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Find US large-cap stocks with high volume
/// let query = EquityScreenerQuery::new()
///     .count(25)?
///     .sort_by(EquityField::MarketCap, SortOrder::Descending)
///     .filter(EquityRegion.is(Region::UnitedStates))
///     .filter(EquityField::AvgVolume3M.gt(200_000.0))
///     .filter(EquityField::MarketCap.gt(10_000_000_000.0))
///     .columns([EquityField::ReturnOnEquity]);
///
/// let page = finance::custom_screener(&query).await?;
/// for row in &page.rows {
///     println!("{}: ROE {:?}", row.quote().symbol, row.get(EquityField::ReturnOnEquity));
/// }
/// # Ok(())
/// # }
/// ```
pub async fn custom_screener<F: CustomScreenerField>(
    query: &crate::ScreenerQuery<F>,
) -> Result<crate::CustomScreenerResults<F>> {
    F::run(query).await
}

/// Get general market news
///
/// # Examples
///
/// ```no_run
/// use finance_query::finance;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let news = finance::news().await?;
/// for article in news {
///     println!("{:?}: {}", article.published_at, article.title);
/// }
/// # Ok(())
/// # }
/// ```
pub async fn news() -> Result<Vec<crate::models::corporate::news::News>> {
    finance_query_yahoo::scrapers::stockanalysis::scrape_general_news()
        .await
        .map(crate::models::corporate::news::scored)
}

/// Get earnings transcript for a symbol
///
/// Yahoo only: this call is not routed through a provider set, so it ignores
/// configured routes and fallbacks. For a routed fetch use
/// [`Ticker::earnings_transcript`](crate::Ticker::earnings_transcript).
///
/// Fetches the earnings call transcript, handling all the complexity internally:
/// 1. Gets the company ID (quartrId) from the quote_type endpoint
/// 2. Scrapes available earnings calls
/// 3. Fetches the requested transcript
///
/// # Arguments
///
/// * `symbol` - Stock symbol (e.g., "AAPL", "MSFT")
/// * `quarter` - Optional fiscal quarter. If None, gets latest.
/// * `year` - Optional fiscal year. If None, gets latest.
///
/// # Examples
///
/// ```no_run
/// use finance_query::{FiscalQuarter, finance};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Get the latest transcript
/// let latest = finance::yahoo_transcript("AAPL", None, None).await?;
/// println!("Quarter: {:?} {:?}", latest.quarter, latest.year);
///
/// // Get a specific quarter
/// let q4_2024 = finance::yahoo_transcript("AAPL", Some(FiscalQuarter::Q4), Some(2024)).await?;
/// # Ok(())
/// # }
/// ```
pub async fn yahoo_transcript(
    symbol: &str,
    quarter: Option<crate::FiscalQuarter>,
    year: Option<i32>,
) -> Result<EarningsTranscript> {
    let symbol = finance_query_base::support::common::validate_symbol(symbol)?;
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    let transcript =
        yahoo::corporate::transcripts::fetch_for_symbol(&client, symbol, quarter, year).await;
    #[cfg(feature = "sentiment")]
    let transcript = transcript.map(|mut t| {
        t.score_sentiment();
        t
    });
    transcript
}

/// Get all earnings transcripts for a symbol
///
/// Yahoo only: this call is not routed through a provider set, so it ignores
/// configured routes and fallbacks.
///
/// Fetches transcripts for all available earnings calls.
///
/// # Arguments
///
/// * `symbol` - Stock symbol (e.g., "AAPL", "MSFT")
/// * `limit` - Optional maximum number of transcripts. If None, fetches all.
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] if `limit` is zero.
///
/// # Examples
///
/// ```no_run
/// use finance_query::finance;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Get all transcripts
/// let all = finance::yahoo_transcripts("AAPL", None).await?;
///
/// // Get only the 5 most recent
/// let recent = finance::yahoo_transcripts("AAPL", Some(5)).await?;
/// for t in &recent {
///     println!("{:?}: {:?} {:?}", t.title, t.quarter, t.year);
/// }
/// # Ok(())
/// # }
/// ```
pub async fn yahoo_transcripts(
    symbol: &str,
    limit: Option<u32>,
) -> Result<Vec<EarningsTranscript>> {
    let symbol = finance_query_base::support::common::validate_symbol(symbol)?;
    if limit == Some(0) {
        return Err(FinanceError::invalid_parameter(
            "limit",
            "must be at least 1",
        ));
    }
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    let transcripts = yahoo::corporate::transcripts::fetch_all_for_symbol(
        &client,
        symbol,
        limit.map(|l| l as usize),
    )
    .await;
    #[cfg(feature = "sentiment")]
    let transcripts = transcripts.map(|mut list| {
        for t in list.iter_mut() {
            t.score_sentiment();
        }
        list
    });
    transcripts
}

/// Get market hours/status
///
/// Returns the current status for various markets.
///
/// # Arguments
///
/// * `region` - Optional region override. If None, uses default (US).
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, Region};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Get US market hours (default)
/// let hours = finance::hours(None).await?;
///
/// // Get Japan market hours
/// let jp_hours = finance::hours(Some(Region::Japan)).await?;
/// # Ok(())
/// # }
/// ```
pub async fn hours(region: Option<Region>) -> Result<crate::models::market::hours::MarketHours> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::market::hours::fetch(&client, region.map(|r| r.region())).await
}

/// Fetch detailed sector data from Yahoo Finance
///
/// Returns comprehensive sector information including overview, performance,
/// top companies, ETFs, mutual funds, industries, and research reports.
///
/// Sends Yahoo's default language and region (`en-US`, `US`): this function
/// takes no region, and `Providers::scope` does not carry one.
///
/// # Arguments
///
/// * `sector_type` - The sector to fetch data for
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, Sector};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let sector = finance::sector(Sector::Technology).await?;
/// println!("Sector: {} ({} companies)", sector.name,
///     sector.overview.as_ref().map(|o| o.companies_count.unwrap_or(0)).unwrap_or(0));
///
/// for company in sector.top_companies.iter().take(5) {
///     println!("  {} - {:?}", company.symbol, company.name);
/// }
/// # Ok(())
/// # }
/// ```
pub async fn sector(sector_type: Sector) -> Result<SectorData> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::market::sectors::fetch(&client, sector_type).await
}

/// Fetch detailed industry data from Yahoo Finance
///
/// Returns comprehensive industry information including overview, performance,
/// top companies, top performing companies, top growth companies, and research reports.
///
/// Sends Yahoo's default language and region (`en-US`, `US`): this function
/// takes no region, and `Providers::scope` does not carry one.
///
/// # Arguments
///
/// * `industry` - The industry to fetch, such as [`Industry::Semiconductors`]
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, Industry};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let industry = finance::industry(Industry::Semiconductors).await?;
/// println!("Industry: {} ({} companies)", industry.name,
///     industry.overview.as_ref().map(|o| o.companies_count.unwrap_or(0)).unwrap_or(0));
///
/// for company in industry.top_companies.iter().take(5) {
///     println!("  {} - {:?}", company.symbol, company.name);
/// }
/// # Ok(())
/// # }
/// ```
pub async fn industry(industry: Industry) -> Result<IndustryData> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::market::industries::fetch(&client, industry.as_slug()).await
}

/// Get list of available currencies
///
/// Returns currency information from Yahoo Finance.
///
/// Sends Yahoo's default language and region (`en-US`, `US`): this function
/// takes no region, and `Providers::scope` does not carry one.
///
/// # Examples
///
/// ```no_run
/// use finance_query::finance;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let currencies = finance::currencies().await?;
/// # Ok(())
/// # }
/// ```
pub async fn currencies() -> Result<Vec<crate::models::market::currencies::Currency>> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::market::currencies::fetch(&client).await
}

/// Get list of supported exchanges
///
/// Scrapes the Yahoo Finance help page for a list of supported exchanges
/// with their symbol suffixes and data delay information.
///
/// # Examples
///
/// ```no_run
/// use finance_query::finance;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let exchanges = finance::exchanges().await?;
/// for exchange in &exchanges {
///     let suffix = exchange.suffix.as_deref().unwrap_or("none");
///     println!("{} - {} ({suffix})", exchange.country, exchange.market);
/// }
/// # Ok(())
/// # }
/// ```
pub async fn exchanges() -> Result<Vec<crate::models::market::exchanges::Exchange>> {
    finance_query_yahoo::scrapers::yahoo_exchanges::scrape_exchanges().await
}

/// Get market summary
///
/// Returns market summary with major indices, currencies, and commodities.
///
/// # Arguments
///
/// * `region` - Optional region for localization. If None, uses default (US).
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, Region};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Use default (US)
/// let summary = finance::market_summary(None).await?;
/// // Or specify a region
/// let summary = finance::market_summary(Some(Region::Canada)).await?;
/// # Ok(())
/// # }
/// ```
pub async fn market_summary(
    region: Option<Region>,
) -> Result<Vec<crate::models::market::market_summary::MarketSummaryQuote>> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::market::market_summary::fetch(&client, region).await
}

/// Get trending tickers for a region
///
/// Returns trending stocks for a specific region.
///
/// # Arguments
///
/// * `region` - Optional region for localization. If None, uses default (US).
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, Region};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Use default (US)
/// let trending = finance::trending(None).await?;
/// // Or specify a region
/// let trending = finance::trending(Some(Region::Canada)).await?;
/// # Ok(())
/// # }
/// ```
pub async fn trending(
    region: Option<Region>,
) -> Result<Vec<crate::models::discovery::trending::TrendingQuote>> {
    let client = yahoo::session::get_or_auth(&yahoo::client::ambient_config()).await?;
    yahoo::market::trending::fetch(&client, region).await
}

/// Fetch the current crypto Fear & Greed Index from Alternative.me.
///
/// Returns a 0 to 100 sentiment score and its classification. No API key required.
///
/// # Examples
///
/// ```no_run
/// use finance_query::finance;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let fg = finance::fear_and_greed().await?;
/// println!("Fear & Greed: {} ({})", fg.value, fg.classification.as_str());
/// # Ok(())
/// # }
/// ```
pub async fn fear_and_greed() -> Result<crate::models::sentiment::FearAndGreed> {
    yahoo::market::fear_and_greed::fetch().await
}

/// Fetch the crypto Fear & Greed Index from Alternative.me, current value
/// plus up to `limit - 1` historical readings (newest first).
///
/// Alternative.me's index specifically tracks crypto (Bitcoin) market
/// sentiment from volatility, momentum, social media, dominance, and
/// Google Trends signals. No API key required.
///
/// # Arguments
///
/// * `limit` - Number of readings to return, newest first (`1` for just the
///   current value; e.g. `30` for the trailing month).
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] if `limit` is zero.
///
/// # Examples
///
/// ```no_run
/// use finance_query::finance;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let history = finance::fear_and_greed_crypto(7).await?;
/// let latest = &history[0];
/// println!("Crypto Fear & Greed: {} ({})", latest.value, latest.classification.as_str());
/// # Ok(())
/// # }
/// ```
pub async fn fear_and_greed_crypto(
    limit: u32,
) -> Result<Vec<crate::models::sentiment::FearAndGreed>> {
    if limit == 0 {
        return Err(FinanceError::invalid_parameter(
            "limit",
            "must be at least 1",
        ));
    }
    yahoo::market::fear_and_greed::fetch_history(limit).await
}

/// Get world market indices quotes
///
/// Returns quotes for major world indices, optionally filtered by region.
///
/// # Arguments
///
/// * `region` - Optional region filter. If None, returns all world indices.
///
/// # Examples
///
/// ```no_run
/// use finance_query::{finance, IndicesRegion};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Get all world indices
/// let all = finance::indices(None).await?;
/// println!("Fetched {} indices", all.success_count());
///
/// // Get only Americas indices
/// let americas = finance::indices(Some(IndicesRegion::Americas)).await?;
/// # Ok(())
/// # }
/// ```
pub async fn indices(
    region: Option<crate::constants::indices::Region>,
) -> crate::error::Result<crate::BatchQuotesResponse> {
    use crate::Tickers;
    use crate::constants::indices::all_symbols;

    let symbols: Vec<&str> = match region {
        Some(r) => r.symbols().to_vec(),
        None => all_symbols(),
    };

    let tickers = Tickers::new(symbols).await?;
    tickers.quotes().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::config::ClientConfig;

    fn rejects(result: Result<impl std::fmt::Debug>, param: &str) -> bool {
        matches!(result, Err(crate::FinanceError::InvalidParameter { param: p, .. }) if p == param)
    }

    #[tokio::test]
    async fn a_search_asking_for_nothing_is_rejected() {
        let nothing = SearchOptions::new().quotes_count(0).news_count(0);
        assert!(rejects(search("apple", &nothing).await, "quotes_count"));
    }

    #[tokio::test]
    async fn a_zero_count_lookup_is_rejected() {
        let options = LookupOptions::new().count(0);
        assert!(rejects(lookup("apple", &options).await, "count"));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn finance_calls_share_one_session() {
        let config = ClientConfig::default();
        let first = yahoo::session::get_or_auth(&config).await.unwrap();

        let _ = search("apple", &SearchOptions::default()).await;
        let _ = hours(None).await;

        let after = yahoo::session::get_or_auth(&config).await.unwrap();
        assert!(std::sync::Arc::ptr_eq(&first, &after));
    }

    #[tokio::test]
    async fn a_zero_transcript_limit_is_rejected_before_any_request() {
        let err = yahoo_transcripts("AAPL", Some(0)).await.unwrap_err();

        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn a_zero_fear_and_greed_limit_is_rejected_before_any_request() {
        let err = fear_and_greed_crypto(0).await.unwrap_err();

        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn a_blank_transcript_symbol_is_rejected() {
        for symbol in ["", "  ", ".", ".."] {
            assert!(rejects(
                yahoo_transcript(symbol, None, None).await,
                "symbol"
            ));
            assert!(rejects(yahoo_transcripts(symbol, Some(1)).await, "symbol"));
        }
    }
}
