//! Route/spec reconciliation manifest (`cargo soothfast spec check`).

#![allow(dead_code)]

soothfast::bench_main!();

/// Get current quote and company data (price, market cap, PE ratio, 52-week range, etc.) for one or more stock symbols (comma-separated). A single symbol returns one quote object; multiple symbols return a paginated batch of quotes plus per-symbol errors.
///
/// Implements `tools::FinanceTools::get_quote`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_quote",
    method = "TOOL",
    path = "get_quote",
    params = "SymbolsParams"
)]
fn route_mcp_get_quote() {}

/// Get similar stocks (peer tickers with a similarity score) for a symbol.
///
/// Implements `tools::FinanceTools::get_recommendations`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_recommendations",
    method = "TOOL",
    path = "get_recommendations",
    params = "RecommendationsParams"
)]
fn route_mcp_get_recommendations() {}

/// Get historical stock split history for a symbol.
///
/// Implements `tools::FinanceTools::get_splits`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_splits",
    method = "TOOL",
    path = "get_splits",
    params = "SplitsParams"
)]
fn route_mcp_get_splits() {}

/// Get historical OHLCV candlestick chart data for one or more stock symbols (comma-separated). A single symbol supports start/end absolute timestamps and returns one chart; multiple symbols return a batch of charts plus per-symbol errors (interval/range only; start/end are rejected), each with its own pageInfo.
///
/// Implements `tools::FinanceTools::get_chart`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_chart",
    method = "TOOL",
    path = "get_chart",
    params = "ChartParams"
)]
fn route_mcp_get_chart() {}

/// Get a time-sorted calendar of upcoming financial events (earnings with estimates, ex-dividend and dividend-payment dates, options expirations, and, when FRED is configured, market-wide economic releases) across multiple symbols. Answers 'what's coming up for my portfolio?' in one call.
///
/// Implements `tools::FinanceTools::get_calendar`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_calendar",
    method = "TOOL",
    path = "get_calendar",
    params = "CalendarParams"
)]
fn route_mcp_get_calendar() {}

/// Get a market-wide event calendar over a date range: earnings, IPOs, dividends, splits, economic releases, market holidays, or live exchange open/closed status. Unlike get_calendar (per-symbol), this spans the whole market.
///
/// Implements `tools::FinanceTools::get_market_calendar`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_market_calendar",
    method = "TOOL",
    path = "get_market_calendar",
    params = "MarketCalendarParams"
)]
fn route_mcp_get_market_calendar() {}

/// Get lightweight close-price sparklines for multiple symbols. Faster and smaller than get_chart; use it when you only need price direction/trend across many symbols.
///
/// Implements `tools::FinanceTools::get_spark`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_spark",
    method = "TOOL",
    path = "get_spark",
    params = "BatchSymbolsParams"
)]
fn route_mcp_get_spark() {}

/// Get income statement, balance sheet, or cash flow statement for one or more stock symbols (comma-separated). A single symbol returns one statement; multiple symbols return a batch plus per-symbol errors.
///
/// Implements `tools::FinanceTools::get_financials`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_financials",
    method = "TOOL",
    path = "get_financials",
    params = "FinancialsParams"
)]
fn route_mcp_get_financials() {}

/// Get all 56 technical analysis indicator values (SMA, EMA, RSI, MACD, Bollinger Bands, Ichimoku, etc.) for one or more stock symbols (comma-separated). A single symbol returns one indicators object; multiple symbols return a paginated batch plus per-symbol errors.
///
/// Implements `tools::FinanceTools::get_indicators`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_indicators",
    method = "TOOL",
    path = "get_indicators",
    params = "IndicatorsParams"
)]
fn route_mcp_get_indicators() {}

/// Search for stocks, ETFs, and companies by name or ticker symbol.
///
/// Implements `tools::FinanceTools::search`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "search",
    method = "TOOL",
    path = "search",
    params = "SearchParams"
)]
fn route_mcp_search() {}

/// Discover tickers filtered by type (equity, ETF, mutual fund, index, future, currency, cryptocurrency).
///
/// Implements `tools::FinanceTools::lookup`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "lookup",
    method = "TOOL",
    path = "lookup",
    params = "LookupParams"
)]
fn route_mcp_lookup() {}

/// Get results from a predefined stock screener (e.g., most-actives, day-gainers, undervalued-growth-stocks).
///
/// Implements `tools::FinanceTools::screener`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "screener",
    method = "TOOL",
    path = "screener",
    params = "ScreenerParams"
)]
fn route_mcp_screener() {}

/// Run a custom stock or mutual fund screener with a boolean filter tree, sorting and extra columns. Call screener_fields first to list the valid fields, operators and values.
///
/// Implements `tools::FinanceTools::custom_screener`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "custom_screener",
    method = "TOOL",
    path = "custom_screener",
    params = "CustomScreenerParams"
)]
fn route_mcp_custom_screener() {}

/// List the fields, units, operators and allowed values the custom_screener tool accepts for a quote type.
///
/// Implements `tools::FinanceTools::screener_fields`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "screener_fields",
    method = "TOOL",
    path = "screener_fields",
    params = "ScreenerFieldsParams"
)]
fn route_mcp_screener_fields() {}

/// Get recent news. If a symbol is provided, returns news for that stock; otherwise returns general market news.
///
/// Implements `tools::FinanceTools::get_news`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_news",
    method = "TOOL",
    path = "get_news",
    params = "NewsParams"
)]
fn route_mcp_get_news() {}

/// Fetch RSS/Atom news from financial publishers (Bloomberg, WSJ, MarketWatch, FT, SEC, etc.).
///
/// Implements `tools::FinanceTools::get_feeds`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_feeds",
    method = "TOOL",
    path = "get_feeds",
    params = "FeedsParams"
)]
fn route_mcp_get_feeds() {}

/// Get market overview with major indices and currencies for a region.
///
/// Implements `tools::FinanceTools::get_market_summary`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_market_summary",
    method = "TOOL",
    path = "get_market_summary",
    params = "MarketSummaryParams"
)]
fn route_mcp_get_market_summary() {}

/// Get the crypto Fear & Greed Index: market sentiment from extreme fear (0) to extreme greed (100).
///
/// Implements `tools::FinanceTools::get_fear_and_greed`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_fear_and_greed",
    method = "TOOL",
    path = "get_fear_and_greed",
    params = "FearAndGreedParams"
)]
fn route_mcp_get_fear_and_greed() {}

/// Get currently trending stock tickers for a region.
///
/// Implements `tools::FinanceTools::get_trending`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_trending",
    method = "TOOL",
    path = "get_trending",
    params = "TrendingParams"
)]
fn route_mcp_get_trending() {}

/// Get world market indices (S&P 500, DAX, Nikkei, etc.), optionally filtered by region.
///
/// Implements `tools::FinanceTools::get_indices`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_indices",
    method = "TOOL",
    path = "get_indices",
    params = "IndicesParams"
)]
fn route_mcp_get_indices() {}

/// Get a commodity's current quote (e.g. gold, silver, crude oil), provider-routed (Yahoo, keyless).
///
/// Implements `tools::FinanceTools::get_commodity`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_commodity",
    method = "TOOL",
    path = "get_commodity",
    params = "CommodityParams"
)]
fn route_mcp_get_commodity() {}

/// Get a futures contract's current quote, provider-routed (Yahoo, keyless).
///
/// Implements `tools::FinanceTools::get_futures`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_futures",
    method = "TOOL",
    path = "get_futures",
    params = "FuturesParams"
)]
fn route_mcp_get_futures() {}

/// Get a currency pair's current exchange rate, provider-routed (Capability::FOREX).
///
/// Implements `tools::FinanceTools::get_forex`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_forex",
    method = "TOOL",
    path = "get_forex",
    params = "ForexParams"
)]
fn route_mcp_get_forex() {}

/// Get a company's identity/classification profile (name, description, asset type, exchange, currency, country, sector, industry, market capitalization).
///
/// Implements `tools::FinanceTools::get_company_profile`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_company_profile",
    method = "TOOL",
    path = "get_company_profile",
    params = "CompanyProfileParams"
)]
fn route_mcp_get_company_profile() {}

/// Get congressional trading disclosures for a symbol. Uses FMP when FMP_API_KEY is set, keyless House PTR filings otherwise.
///
/// Implements `tools::FinanceTools::get_congressional_trades`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_congressional_trades",
    method = "TOOL",
    path = "get_congressional_trades",
    params = "CongressionalTradesParams"
)]
fn route_mcp_get_congressional_trades() {}

/// Get market-wide crypto news (FMP when FMP_API_KEY is set, otherwise GDELT).
///
/// Implements `tools::FinanceTools::get_crypto_news`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_crypto_news",
    method = "TOOL",
    path = "get_crypto_news",
    params = "CryptoNewsParams"
)]
fn route_mcp_get_crypto_news() {}

/// Get a stock's earnings-surprise history (actual vs. estimated EPS).
///
/// Implements `tools::FinanceTools::get_earnings_surprises`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_earnings_surprises",
    method = "TOOL",
    path = "get_earnings_surprises",
    params = "EarningsSurprisesParams"
)]
fn route_mcp_get_earnings_surprises() {}

/// Get an earnings call transcript for a symbol. Provide quarter and year for a specific call, or omit both for the latest (Yahoo only).
///
/// Implements `tools::FinanceTools::get_earnings_transcript`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_earnings_transcript",
    method = "TOOL",
    path = "get_earnings_transcript",
    params = "EarningsTranscriptParams"
)]
fn route_mcp_get_earnings_transcript() {}

/// Get fails-to-deliver records for a symbol. Uses FMP when FMP_API_KEY is set, keyless EDGAR otherwise (requires EDGAR_EMAIL env var).
///
/// Implements `tools::FinanceTools::get_fails_to_deliver`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_fails_to_deliver",
    method = "TOOL",
    path = "get_fails_to_deliver",
    params = "FailsToDeliverParams"
)]
fn route_mcp_get_fails_to_deliver() {}

/// Get market-wide forex news (FMP when FMP_API_KEY is set, otherwise GDELT).
///
/// Implements `tools::FinanceTools::get_forex_news`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_forex_news",
    method = "TOOL",
    path = "get_forex_news",
    params = "ForexNewsParams"
)]
fn route_mcp_get_forex_news() {}

/// Get daily FINRA short-sale volume for a symbol (keyless).
///
/// Implements `tools::FinanceTools::get_short_volume`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_short_volume",
    method = "TOOL",
    path = "get_short_volume",
    params = "ShortVolumeParams"
)]
fn route_mcp_get_short_volume() {}

/// Get a DeFi protocol's total value locked and per-chain split (DefiLlama, keyless).
///
/// Implements `tools::FinanceTools::get_protocol_tvl`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_protocol_tvl",
    method = "TOOL",
    path = "get_protocol_tvl",
    params = "ProtocolTvlParams"
)]
fn route_mcp_get_protocol_tvl() {}

/// Get a DeFi protocol's TVL history, oldest first (DefiLlama, keyless).
///
/// Implements `tools::FinanceTools::get_protocol_tvl_history`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_protocol_tvl_history",
    method = "TOOL",
    path = "get_protocol_tvl_history",
    params = "ProtocolTvlHistoryParams"
)]
fn route_mcp_get_protocol_tvl_history() {}

/// Get reference detail for one symbol (name, exchange, employees; CIK and SIC code require EDGAR_EMAIL env var).
///
/// Implements `tools::FinanceTools::get_symbol_details`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_symbol_details",
    method = "TOOL",
    path = "get_symbol_details",
    params = "SymbolDetailsParams"
)]
fn route_mcp_get_symbol_details() {}

/// Get additions and removals from an index's constituent list.
///
/// Implements `tools::FinanceTools::get_index_constituent_changes`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_index_constituent_changes",
    method = "TOOL",
    path = "get_index_constituent_changes",
    params = "IndexConstituentChangesParams"
)]
fn route_mcp_get_index_constituent_changes() {}

/// Get sector performance per session, most recent first.
///
/// Implements `tools::FinanceTools::get_sector_performance_history`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_sector_performance_history",
    method = "TOOL",
    path = "get_sector_performance_history",
    params = "SectorPerformanceHistoryParams"
)]
fn route_mcp_get_sector_performance_history() {}

/// Get provider-routed analyst upgrades and downgrades for a symbol.
///
/// Implements `tools::FinanceTools::get_grading_actions`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_grading_actions",
    method = "TOOL",
    path = "get_grading_actions",
    params = "GradingActionsParams"
)]
fn route_mcp_get_grading_actions() {}

/// Get disclosed executive compensation by year for a symbol.
///
/// Implements `tools::FinanceTools::get_executive_compensation`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_executive_compensation",
    method = "TOOL",
    path = "get_executive_compensation",
    params = "ExecutiveCompensationParams"
)]
fn route_mcp_get_executive_compensation() {}

/// Get analyst price-target counts and averages per window (FMP only, requires FMP_API_KEY).
///
/// Implements `tools::FinanceTools::get_price_target_summary`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_price_target_summary",
    method = "TOOL",
    path = "get_price_target_summary",
    params = "PriceTargetSummaryParams"
)]
fn route_mcp_get_price_target_summary() {}

/// Get trailing-twelve-month key metrics for a symbol.
///
/// Implements `tools::FinanceTools::get_key_metrics_ttm`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_key_metrics_ttm",
    method = "TOOL",
    path = "get_key_metrics_ttm",
    params = "KeyMetricsTtmParams"
)]
fn route_mcp_get_key_metrics_ttm() {}

/// Get trailing-twelve-month financial ratios for a symbol.
///
/// Implements `tools::FinanceTools::get_ratios_ttm`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_ratios_ttm",
    method = "TOOL",
    path = "get_ratios_ttm",
    params = "RatiosTtmParams"
)]
fn route_mcp_get_ratios_ttm() {}

/// Get an index's current constituent list. Wikipedia serves the S&P 500 keyless; FMP serves the Nasdaq 100 and Dow Jones when FMP_API_KEY is set.
///
/// Implements `tools::FinanceTools::get_index_constituents`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_index_constituents",
    method = "TOOL",
    path = "get_index_constituents",
    params = "IndexConstituentsParams"
)]
fn route_mcp_get_index_constituents() {}

/// Get current market hours and open/closed status for a region.
///
/// Implements `tools::FinanceTools::get_market_hours`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_market_hours",
    method = "TOOL",
    path = "get_market_hours",
    params = "MarketHoursParams"
)]
fn route_mcp_get_market_hours() {}

/// Get comprehensive sector data (overview, performance, top companies, ETFs) for one of the 11 GICS sectors.
///
/// Implements `tools::FinanceTools::get_sector`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_sector",
    method = "TOOL",
    path = "get_sector",
    params = "SectorParams"
)]
fn route_mcp_get_sector() {}

/// Get aggregate performance for every market sector, provider-routed (Yahoo per-sector overview pages, keyless). Distinct from get_sector (per-sector Yahoo-only shortcut).
///
/// Implements `tools::FinanceTools::get_sector_performance`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_sector_performance",
    method = "TOOL",
    path = "get_sector_performance",
    params = "SectorPerformanceParams"
)]
fn route_mcp_get_sector_performance() {}

/// Get price/earnings ratios by market sector, provider-routed (Yahoo screener fan-out, keyless).
///
/// Implements `tools::FinanceTools::get_sector_pe`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_sector_pe",
    method = "TOOL",
    path = "get_sector_pe",
    params = "SectorPeParams"
)]
fn route_mcp_get_sector_pe() {}

/// Get comprehensive industry data (overview, performance, top companies) for a specific industry slug.
///
/// Implements `tools::FinanceTools::get_industry`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_industry",
    method = "TOOL",
    path = "get_industry",
    params = "IndustryParams"
)]
fn route_mcp_get_industry() {}

/// Get ownership data for a stock: major holders, institutional/fund ownership, or insider activity.
///
/// Implements `tools::FinanceTools::get_holders`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_holders",
    method = "TOOL",
    path = "get_holders",
    params = "HoldersParams"
)]
fn route_mcp_get_holders() {}

/// Get analyst data for a stock: recommendation trends, upgrades/downgrades, earnings estimates, or earnings history.
///
/// Implements `tools::FinanceTools::get_analysis`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_analysis",
    method = "TOOL",
    path = "get_analysis",
    params = "AnalysisParams"
)]
fn route_mcp_get_analysis() {}

/// Get a stock's consensus analyst rating rollup (strong buy/buy/hold/sell/strong sell counts and a headline consensus label).
///
/// Implements `tools::FinanceTools::get_rating_consensus`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_rating_consensus",
    method = "TOOL",
    path = "get_rating_consensus",
    params = "RatingConsensusParams"
)]
fn route_mcp_get_rating_consensus() {}

/// Get a stock's consensus analyst price target (high/low/mean/median).
///
/// Implements `tools::FinanceTools::get_price_target_consensus`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_price_target_consensus",
    method = "TOOL",
    path = "get_price_target_consensus",
    params = "PriceTargetConsensusParams"
)]
fn route_mcp_get_price_target_consensus() {}

/// Get an ETF's profile and holdings (net assets, expense ratio, sector/country weightings, top holdings).
///
/// Implements `tools::FinanceTools::get_etf_profile`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_etf_profile",
    method = "TOOL",
    path = "get_etf_profile",
    params = "EtfProfileParams"
)]
fn route_mcp_get_etf_profile() {}

/// Get dividend history for one or more dividend-paying stocks (comma-separated symbols). A single symbol returns paginated dividend history plus analytics (CAGR, average payment, payout count); multiple symbols return a batch of dividend histories plus per-symbol errors (no analytics for batch).
///
/// Implements `tools::FinanceTools::get_dividends`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_dividends",
    method = "TOOL",
    path = "get_dividends",
    params = "DividendsParams"
)]
fn route_mcp_get_dividends() {}

/// Get risk analytics: VaR (95/99%), Sharpe/Sortino/Calmar ratios, beta, and maximum drawdown for a symbol.
///
/// Implements `tools::FinanceTools::get_risk`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_risk",
    method = "TOOL",
    path = "get_risk",
    params = "RiskParams"
)]
fn route_mcp_get_risk() {}

/// Get sectioned text of one SEC filing by accession number (10-K or 8-K). Routes through EDGAR (best-effort HTML extraction) or Massive when configured.
///
/// Implements `tools::FinanceTools::get_filing_sections`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_filing_sections",
    method = "TOOL",
    path = "get_filing_sections",
    params = "FilingSectionsParams"
)]
fn route_mcp_get_filing_sections() {}

/// Get risk factors extracted from a symbol's SEC filings. Routes through EDGAR (best-effort HTML extraction) or Massive when configured.
///
/// Implements `tools::FinanceTools::get_risk_factors`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_risk_factors",
    method = "TOOL",
    path = "get_risk_factors",
    params = "RiskFactorsParams"
)]
fn route_mcp_get_risk_factors() {}

/// Get a company's own press releases, distinct from get_news (press coverage). Served by FMP when FMP_API_KEY is set, otherwise by EDGAR 8-K exhibits.
///
/// Implements `tools::FinanceTools::get_press_releases`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_press_releases",
    method = "TOOL",
    path = "get_press_releases",
    params = "PressReleasesParams"
)]
fn route_mcp_get_press_releases() {}

/// Get the options chain for a symbol. Provide an expiration date (YYYY-MM-DD) to get a specific expiry, or omit for the nearest expiration.
///
/// Implements `tools::FinanceTools::get_options`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_options",
    method = "TOOL",
    path = "get_options",
    params = "OptionsParams"
)]
fn route_mcp_get_options() {}

/// Get SEC EDGAR XBRL structured financial data for a company: headline us-gaap concepts, or those named in `concepts`. Requires EDGAR_EMAIL env var.
///
/// Implements `tools::FinanceTools::get_edgar_facts`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_edgar_facts",
    method = "TOOL",
    path = "get_edgar_facts",
    params = "EdgarFactsParams"
)]
fn route_mcp_get_edgar_facts() {}

/// Get SEC filing history and company metadata from EDGAR (up to 1000 most recent filings). Requires EDGAR_EMAIL env var.
///
/// Implements `tools::FinanceTools::get_edgar_submissions`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_edgar_submissions",
    method = "TOOL",
    path = "get_edgar_submissions",
    params = "EdgarSubmissionsParams"
)]
fn route_mcp_get_edgar_submissions() {}

/// Full-text search across SEC EDGAR filings with optional form type and date filters. Requires EDGAR_EMAIL env var.
///
/// Implements `tools::FinanceTools::get_edgar_search`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_edgar_search",
    method = "TOOL",
    path = "get_edgar_search",
    params = "EdgarSearchParams"
)]
fn route_mcp_get_edgar_search() {}

/// Get earnings call transcripts for a company. Returns paragraph-by-paragraph text (speaker name, role, company, start, end, text), paginated via paragraph_limit/paragraph_cursor since a full call can be tens of thousands of tokens.
///
/// Implements `tools::FinanceTools::get_transcripts`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_transcripts",
    method = "TOOL",
    path = "get_transcripts",
    params = "TranscriptsParams"
)]
fn route_mcp_get_transcripts() {}

/// Get FRED macroeconomic time series data (e.g., FEDFUNDS, CPIAUCSL, GDP, UNRATE). Requires FRED_API_KEY env var.
///
/// Implements `tools::FinanceTools::get_fred_series`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_fred_series",
    method = "TOOL",
    path = "get_fred_series",
    params = "FredSeriesParams"
)]
fn route_mcp_get_fred_series() {}

/// Get US Treasury yield curve data (1m through 30y) for a given year. No API key required.
///
/// Implements `tools::FinanceTools::get_treasury_yields`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_treasury_yields",
    method = "TOOL",
    path = "get_treasury_yields",
    params = "TreasuryYieldsParams"
)]
fn route_mcp_get_treasury_yields() {}

/// Get US Treasury securities auction results (bid-to-cover ratio, high yield or discount rate, and the primary-dealer/direct/indirect bidder split), newest first. Set upcoming=true for the announced schedule of auctions not yet held. No API key required.
///
/// Implements `tools::FinanceTools::get_treasury_auctions`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_treasury_auctions",
    method = "TOOL",
    path = "get_treasury_auctions",
    params = "TreasuryAuctionsParams"
)]
fn route_mcp_get_treasury_auctions() {}

/// Get top cryptocurrency coins by market cap from CoinGecko (no API key required); `count` takes 1 to 250.
///
/// Implements `tools::FinanceTools::get_crypto`.
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "get_crypto",
    method = "TOOL",
    path = "get_crypto",
    params = "CryptoParams"
)]
fn route_mcp_get_crypto() {}

/// Run a backtest of a prebuilt trading strategy (SMA/RSI/MACD/Bollinger/SuperTrend/Donchian) or a custom JSON strategy spec against a symbol's historical data. Returns summary performance metrics, a paginated equity curve, and a paginated trade list.
///
/// Implements `tools::FinanceTools::run_backtest`.
#[cfg(feature = "backtesting")]
#[soothfast::route(
    spec = "mcp-tools.json",
    operation = "run_backtest",
    method = "TOOL",
    path = "run_backtest",
    params = "RunBacktestParams"
)]
fn route_mcp_run_backtest() {}
