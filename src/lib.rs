//! # finance-query
//!
//! A Rust library for querying financial data.
//! Inspired by yfinance, with smart lazy loading for efficient data fetching.
//!
//! ## Quick Start
//!
//! ```no_run
//! use finance_query::Ticker;
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     // Simple: Create a ticker with default configuration
//!     let ticker = Ticker::new("AAPL").await?;
//!
//!     // First access to any quote property fetches ALL quote modules in one request
//!     if let Some(financials) = ticker.financial_data().await? {
//!         println!("Financial data: {:?}", financials);
//!     }
//!
//!     // Subsequent accesses use cached data (no additional network calls)
//!     if let Some(profile) = ticker.asset_profile().await? {
//!         println!("Company profile: {:?}", profile);
//!     }
//!
//!     // Chart data is fetched separately and cached by interval/range
//!     let chart = ticker.chart(
//!         finance_query::Interval::OneDay,
//!         finance_query::TimeRange::OneMonth
//!     ).await?;
//!     println!("Candles: {}", chart.candles.len());
//!
//!     // Builder pattern: Fluent configuration
//!     let ticker_jp = Ticker::builder("7203.T")
//!         .lang("ja-JP")
//!         .region_code("JP")
//!         .timeout(std::time::Duration::from_secs(30))
//!         .build()
//!         .await?;
//!
//!     Ok(())
//! }
//! ```
//!
//! ## Lazy Loading and Caching
//!
//! The library fetches on demand and caches by default:
//! - **Quote data**: all quote modules fetched together on first property access, then reused
//! - **Chart data**: fetched and cached per (interval, range) combination
//! - **Recommendations**: fetched once and cached
//!
//! A handle caches each response for 60 seconds by default. Use `.cache(ttl)`
//! on the builder to change that window, or `.no_cache()` to fetch fresh on
//! every call.

#![warn(missing_docs)]
#![warn(rustdoc::missing_crate_level_docs)]

extern crate self as finance_query;

// === Modules ===
// Public modules
/// Error types and result definitions.
pub use finance_query_base::error;
/// Non-symbol-specific operations (search, lookup, screeners, market data, etc.).
pub mod finance;
pub mod edgar {
    //! SEC EDGAR API client (keyless — always available, no feature flag needed).
    //!
    //!
    //! Requires a one-time [`init`] call with a contact email address.
    pub use finance_query_edgar::adapters::edgar::{
        EdgarOptions, archive, company_facts, filing_index, init, init_with, resolve_cik, search,
        submissions,
    };
}

// Internal modules
#[doc(hidden)]
pub use finance_query_base::__InitFields;
pub use finance_query_base::init;
pub(crate) use finance_query_base::models;
use finance_query_types::constants;
mod client_handle;
mod providers;
mod ticker;
mod tickers;

// Feature-gated external data source modules
#[cfg(feature = "alphavantage")]
pub mod alphavantage {
    //! Alpha Vantage configuration and calls only it serves (requires the
    //! `alphavantage` feature).
    //!
    //! Call [`init`] before constructing a provider when the API key should
    //! come from application configuration instead of the process environment.
    pub use crate::models::calendar::{EarningsCalendarEntry, IpoCalendarEntry};
    pub use finance_query_alphavantage::adapters::alphavantage::api::{
        earnings_calendar, ipo_calendar,
    };
    pub use finance_query_alphavantage::adapters::alphavantage::{init, init_with};
    pub use finance_query_base::support::singleton::InitOptions;
}

#[cfg(feature = "fmp")]
pub mod fmp {
    //! Financial Modeling Prep configuration and calls only it serves
    //! (requires the `fmp` feature).
    //!
    //! Quotes, charts, fundamentals, corporate, and research data are served
    //! through [`Providers`](crate::Providers); the adapter's raw response
    //! types stay internal.
    pub use crate::models::corporate::insider_trade::FmpInsiderTransaction;
    pub use crate::models::fundamentals::{AnalystEstimate, AnalystRecommendation};
    pub use finance_query_base::support::singleton::InitOptions;
    pub use finance_query_fmp::adapters::fmp::api::{
        analyst_estimates, analyst_recommendations, insider_trading,
    };
    pub use finance_query_fmp::adapters::fmp::{init, init_with};
}

#[cfg(feature = "massive")]
pub mod massive {
    //! Massive (formerly Polygon.io) configuration (requires the `massive`
    //! feature).
    //!
    //! REST operations route through [`Providers`](crate::Providers) and
    //! Massive's real-time channels through
    //! [`streaming`](crate::streaming). Only key configuration is exposed
    //! here; the adapter's raw response types stay internal.
    pub use finance_query_base::support::singleton::InitOptions;
    pub use finance_query_massive::adapters::massive::{init, init_with};
}

#[cfg(feature = "fred")]
pub mod fred {
    //! FRED economic data API (requires `fred` feature).
    //!
    //! Access 800k+ macroeconomic time series and US Treasury yield curve data.
    pub use crate::models::economic::{MacroSeries, TreasuryYield};
    pub use finance_query_base::support::singleton::InitOptions;
    pub use finance_query_fred::adapters::fred::{
        init, init_with, release_dates, series, treasury_yields,
    };
}

#[cfg(feature = "coingecko")]
pub mod coingecko {
    //! CoinGecko cryptocurrency data (requires `coingecko` feature).
    //!
    //! Keyless shortcuts, the crypto counterpart to [`finance`](crate::finance).
    //! [`Market::crypto_trending`](crate::domains::Market::crypto_trending) and
    //! [`crypto_global`](crate::domains::Market::crypto_global) reach the same
    //! data through provider routing when other CRYPTO providers are configured.
    pub use finance_query_coingecko::adapters::coingecko::{
        CoinQuote, coin, coins, fetch_crypto_global_response as global,
        fetch_crypto_trending_response as trending, fetch_symbol_search_response as search,
    };
}

#[cfg(feature = "gdelt")]
pub mod gdelt {
    //! GDELT global news search (requires `gdelt` feature, keyless).
    //!
    //! Keyless shortcut for callers that want GDELT specifically;
    //! [`Ticker::news`](crate::Ticker::news) reaches the same data through
    //! `Capability::CORPORATE` when GDELT is routed.
    pub use finance_query_gdelt::adapters::gdelt::fetch_news_response as news;
}

#[cfg(feature = "cftc")]
pub mod cftc {
    //! CFTC Commitments of Traders positioning (requires `cftc` feature, keyless).
    //!
    //! Keyless shortcut;
    //! [`FuturesContract::commitments_of_traders`](crate::FuturesContract::commitments_of_traders)
    //! reaches the same data through `Capability::FUTURES` when CFTC is routed.
    pub use finance_query_cftc::adapters::cftc::fetch_commitments_of_traders_response as commitments_of_traders;
}

#[cfg(feature = "openfigi")]
pub mod openfigi {
    //! Security-identifier resolution via OpenFIGI (requires `openfigi`
    //! feature, keyless).
    //!
    //! Resolves a CUSIP, ISIN, SEDOL, or FIGI to the instruments carrying it —
    //! the missing step for any dataset that identifies holdings by CUSIP
    //! rather than ticker, such as 13F filings.
    //!
    //! Lives here rather than behind the Providers API because resolution is
    //! not tied to a symbol handle and maps onto no
    //! [`Capability`](crate::Capability), the same reasoning that puts
    //! [`edgar`](crate::edgar) and [`fred`](crate::fred) at the crate root.
    //!
    //! No API key is required; `OPENFIGI_API_KEY` is optional and only raises
    //! the quota.
    //!
    //! ```no_run
    //! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    //! use finance_query::openfigi;
    //!
    //! // One CUSIP maps to every venue listing of the security.
    //! for listing in openfigi::resolve_cusip("037833100").await? {
    //!     println!("{:?} on {:?}", listing.ticker, listing.exchange_code);
    //! }
    //! # Ok(())
    //! # }
    //! ```

    pub use crate::models::discovery::figi::{MappingFilter, SecurityIdKind, SecurityMapping};
    pub use finance_query_openfigi::adapters::openfigi::api::{
        resolve, resolve_cusip, resolve_isin, resolve_many, resolve_many_with, resolve_sedol,
    };
}

#[cfg(feature = "defillama")]
pub mod defillama {
    //! Market-wide DeFi data via DefiLlama (requires `defillama` feature, keyless).
    //!
    //! Chain rankings and stablecoin supplies describe the market as a whole,
    //! not one asset, so there is no symbol handle to hang them off — they sit
    //! at the crate root the way [`edgar`](crate::edgar) and
    //! [`fred`](crate::fred) do.
    //!
    //! Protocol-shaped data *is* symbol-shaped and lives on
    //! [`CryptoCoin::tvl`](crate::CryptoCoin::tvl) instead.
    //!
    //! ```no_run
    //! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    //! use finance_query::defillama;
    //!
    //! for chain in defillama::chains().await?.into_iter().take(5) {
    //!     println!("{}: ${:?}", chain.name, chain.tvl);
    //! }
    //! # Ok(())
    //! # }
    //! ```

    pub use crate::models::crypto::defi::{ChainAllocation, ChainTvl, StablecoinSupply};
    pub use finance_query_defillama::adapters::defillama::api::{chains, stablecoins};
}

pub use finance_query_base::feeds;

#[cfg(feature = "risk")]
pub use finance_query_base::risk;

#[cfg(feature = "translation")]
pub use finance_query_base::translation;

// ============================================================================
// High-level API - Primary interface for most use cases
// ============================================================================
pub use finance_query_base::domains;
pub use models::quote::response::QuoteSummaryResponse;

pub use finance_query_base::quote;
pub use providers::CryptoProvider;
pub use providers::EconomicProvider;
pub use providers::ForexProvider;
pub use providers::config::{Providers, ProvidersBuilder};
pub use providers::{
    CalendarProvider, ChartProvider, CommoditiesProvider, CorporateProvider, DiscoveryProvider,
    FilingsProvider, FundamentalsProvider, FuturesProvider, IndicesProvider, MarketProvider,
    OptionsProvider, ProviderAdapter, ProviderCore, QuoteProvider,
};
pub use providers::{
    Capability, CustomId, Fetch, Operation, PageCursor, Provider, ProviderHealth, ProviderOptions,
    ProviderPage, RetryPolicy, StockBarsRequest, StockListingRequest,
};
pub use providers::{ProviderSet, Routes};

/// The attribute every capability trait implementation needs.
///
/// Re-exported so a downstream crate does not add its own `async-trait`
/// dependency and risk a version mismatch with this one. The trade is that
/// this crate's semver now covers `async-trait`: an `async-trait` 0.2 would
/// be a breaking change here, because downstream impls use this attribute.
pub use async_trait::async_trait;
/// The calendar-date type of every date field and parameter.
pub use chrono::NaiveDate;
pub use client_handle::ClientHandle;
pub use ticker::{Ticker, TickerBuilder};

// Domain-specific query handles — constructable via Providers factory methods.
/// Created via [`Providers::crypto`].
pub use domains::CryptoCoin;
/// Created via [`Providers::economic_catalog`].
pub use domains::EconomicCatalog;
/// Created via [`Providers::economic`].
pub use domains::EconomicIndicator;
/// Created via [`Providers::forex`].
pub use domains::ForexPair;

// Remaining Capability handles — indices, futures, commodities, filings, discovery
/// Created via [`Providers::commodity`].
pub use domains::Commodity;
/// Created via [`Providers::discovery`].
pub use domains::Discovery;
/// Created via [`Providers::filings`].
pub use domains::Filings;
/// Created via [`Providers::futures`].
pub use domains::FuturesContract;
/// Created via [`Providers::index`].
pub use domains::Index;
/// Created via [`Providers::snapshot`].
pub use domains::Snapshot;
// `Market` is unconditional — its grouped-daily/crypto methods route through
// CHART/CRYPTO, which have their own (broader) per-method gating rather than
// requiring fmp/massive/alphavantage.
/// Created via [`Providers::market`].
pub use domains::Market;
/// Created via [`Providers::calendar`].
pub use domains::MarketCalendar;

pub use tickers::{
    BatchCapitalGainsResponse, BatchChartsResponse, BatchDividendsResponse,
    BatchFinancialsResponse, BatchNewsResponse, BatchOptionsResponse, BatchQuotesAs,
    BatchQuotesResponse, BatchRecommendationsResponse, BatchSparksResponse, BatchSplitsResponse,
    SymbolError, SymbolMap, Tickers, TickersBuilder,
};

#[cfg(feature = "indicators")]
pub use tickers::BatchIndicatorsResponse;

// ============================================================================
// Error types and results
// ============================================================================
// Capability-routed response types (DISCOVERY / CALENDAR / MARKET / CHART)
pub use models::calendar::market::{
    CalendarDetail, CalendarKind, HolidayStatus, MarketCalendarEntry,
};
pub use models::chart::{PriceAdjustment, StockBar};
pub use models::discovery::listings::{StockListing, StockType, TickerChange};
pub use models::discovery::reference::{
    ExchangeInfo, ScreenCriteria, ScreenMatch, ScreenResults, SymbolDetails, SymbolMatch,
};
pub use models::market::performance::{
    IndustryPe, MoverDirection, MoverQuote, SectorPe, SectorPerformance, SectorPerformanceHistory,
};

pub use error::{ErrorCategory, FinanceError, Result, StreamErrorKind};

// ============================================================================
// Options - Configure API requests
// ============================================================================
pub use finance_query_base::support::singleton::InitOptions;
pub use models::discovery::lookup::{LookupOptions, LookupType};
pub use models::discovery::screeners::ScreenerOptions;
pub use models::discovery::search::SearchOptions;

// ============================================================================
// Parameter enums - Used with Ticker and finance methods
// ============================================================================
pub use constants::fundamental_types;
pub use constants::indices::Region as IndicesRegion;
pub use constants::screeners::Screener;
pub use constants::sectors::Sector;
pub use constants::{
    FiscalQuarter, Frequency, Interval, Region, StatementType, TimeRange, ValueFormat,
};
pub use finance_query_types::ParseEnumError;

// ============================================================================
// Response types - Top-level types returned by API methods
// ============================================================================
pub use models::sentiment::{Sentiment, SentimentLabel};
pub use models::{
    calendar::{CalendarEvent, EventKind},
    chart::Chart,
    chart::spark::Spark,
    corporate::earnings_transcript::EarningsTranscript,
    corporate::governance::{EmployeeCount, ExecutiveCompensation},
    corporate::news::News,
    corporate::press_release::PressRelease,
    corporate::recommendation::Recommendation,
    corporate::transcript::{Transcript, TranscriptWithMeta},
    discovery::lookup::LookupResults,
    discovery::screeners::ScreenerResults,
    discovery::search::SearchResults,
    discovery::trending::TrendingQuote,
    filings::{
        AcquiredDisposed, CompanyFacts, CongressionalTrade, EdgarSearchResults, EdgarSubmissions,
        FailToDeliver, FilingSearchFilters, FilingSearchHit, FilingSection, FilingSectionForm,
        InsiderTrade, InstitutionalHolding, ProviderFiling, ProviderFilings, RiskFactor, ShareType,
        TradeType, TransactionCode,
    },
    fundamentals::{
        CompanyProfile, EarningsSurprise, EtfCountryWeighting, EtfHolding, EtfProfile,
        EtfSectorWeighting, FinancialRatiosTtm, FinancialStatement, GradingAction, KeyMetricsTtm,
        PriceTargetConsensus, PriceTargetSummary, RatingConsensus, ShareFloat, ShortInterest,
        ShortVolume,
    },
    market::currencies::Currency,
    market::exchanges::Exchange,
    market::hours::MarketHours,
    market::industries::{
        BenchmarkPerformance, GrowthCompany, IndustryCompany, IndustryData, IndustryOverview,
        IndustryPerformance, IndustryResearchReport, PerformingCompany,
    },
    market::market_summary::MarketSummaryQuote,
    market::sectors::{
        SectorCompany, SectorData, SectorEtf, SectorIndustry, SectorMutualFund, SectorOverview,
        SectorResearchReport, SectorReturns,
    },
    options::Options,
    quote::Quote,
    sentiment::{FearAndGreed, FearGreedLabel, SymbolSentiment},
};
// Offline VADER sentiment scoring (feature-gated)
#[cfg(feature = "sentiment")]
pub use models::sentiment::analyze as analyze_sentiment;
// Multi-provider capability response types (feature-gated)
pub use models::commodities::CommodityQuote;
pub use models::crypto::defi::{ProtocolTvl, TvlPoint};
pub use models::crypto::{CryptoQuote, GlobalCryptoStats, TrendingCoin};
pub use models::economic::{
    EconomicCategory, EconomicRelease, EconomicSeries, EconomicSeriesMatch, MacroObservation,
    ReleaseDate, SeriesFrequency, TreasuryAuction, TreasuryAuctionQuery, TreasurySecurityType,
    UpcomingAuction,
};
pub use models::forex::ForexQuote;
pub use models::futures::FuturesQuote;
pub use models::futures::cot::{CommitmentsOfTraders, CotObservation};
pub use models::indices::{IndexConstituent, IndexConstituentChange, IndexQuote, MajorIndex};
pub use models::quote::snapshot::{AssetClass, MarketSnapshot};

// ============================================================================
// Nested types - Commonly accessed fields within response types
// ============================================================================
pub use finance_query_base::OptionType;
pub use models::{
    chart::{
        Candle, CapitalGain, ChartEvents, ChartMeta, Dividend, DividendAnalytics, GroupedBars,
        Split,
    },
    corporate::recommendation::SimilarSymbol,
    corporate::transcript::{
        Paragraph, Sentence, SpeakerData, SpeakerMapping, TranscriptContent, TranscriptData,
        TranscriptMetadata, Word,
    },
    discovery::lookup::LookupQuote,
    discovery::screeners::ScreenerQuote,
    discovery::search::{
        NewsThumbnail, ResearchReport, ResearchReports, SearchNews, SearchNewsList, SearchQuote,
        SearchQuotes, ThumbnailResolution,
    },
    filings::filing_index::{EdgarFilingIndex, EdgarFilingIndexDirectory, EdgarFilingIndexItem},
    filings::{
        CikEntry, EdgarFiling, EdgarFilingFile, EdgarFilingRecent, EdgarFilings, EdgarSearchHit,
        EdgarSearchHitsContainer, EdgarSearchSource, EdgarSearchTotal, FactConcept, FactUnit,
        FactsByTaxonomy,
    },
    market::hours::MarketTime,
    market::market_summary::SparkData,
    options::{Contracts, OptionChain, OptionContract, OptionsQuote},
    quote::FormattedValue,
    quote::{MarketState, QuoteType, RecommendationKey},
};

// ============================================================================
// Query builders - Types for constructing custom screener queries
// ============================================================================
pub use constants::exchange_codes::ExchangeCode;
pub use constants::industries::Industry;
pub use models::discovery::screeners::{
    CustomScreenerResults, EquityCategoryCondition, EquityExchange, EquityField, EquityFilter,
    EquityIndustry, EquityPeerGroup, EquityRegion, EquityScreenerQuery, EquitySector, FundCategory,
    FundCategoryCondition, FundExchange, FundField, FundFilter, FundScreenerQuery,
    ScreenerCategory, ScreenerCategoryField, ScreenerComparison, ScreenerField, ScreenerFieldInfo,
    ScreenerFieldKind, ScreenerFilter, ScreenerFundCategory, ScreenerPeerGroup, ScreenerQuery,
    ScreenerQuoteType, ScreenerRow, ScreenerUnit, ScreenerValue, SortOrder,
};

// ============================================================================
// Real-time streaming
// ============================================================================
// WebSocket-based real-time price streaming with a Flow-like Stream API.
pub mod streaming;

// ============================================================================
// Format type parameters — phantom types for compile-time format selection
// ============================================================================

pub use finance_query_base::format;

// ============================================================================
// DataFrame support (requires "dataframe" feature)
// ============================================================================
// When enabled, structs with #[derive(ToDataFrame)] get to_dataframe() and the ToDataFrame trait.
#[cfg(feature = "dataframe")]
#[doc(hidden)]
pub use finance_query_types::__dataframe;
#[cfg(feature = "dataframe")]
pub use finance_query_types::{FrameEnum, ToDataFrame};

pub use finance_query_base::prelude;

/// The polars version used in this crate's public signatures.
///
/// Use it to name polars types in code that touches this crate's signatures.
/// It enables `lazy`, `polars-ops`, `fmt`, `dtype-struct`, `dtype-datetime`,
/// `dtype-date`, `dtype-categorical`, `dtype-u8`, `timezones` and `streaming`,
/// so add `polars` with `default-features = false` and the features you need
/// (for example `csv` or `parquet`) to your own dependencies. polars is
/// bumped only in a semver-major release of finance-query.
#[cfg(feature = "dataframe")]
pub use polars;

// ============================================================================
// Technical Indicators (requires "indicators" feature)
// ============================================================================
// Technical analysis indicators for price data (SMA, EMA, RSI, MACD, Bollinger Bands).
// When enabled, Chart gets extension methods: chart.sma(), chart.ema(), chart.rsi(), etc.
#[cfg(feature = "indicators")]
pub use finance_query_types::indicators;

#[cfg(feature = "indicators")]
pub use indicators::{
    // Summary types
    AroonData,
    BollingerBandsData,
    // Candlestick pattern types
    CandlePattern,
    CustomIndicator,
    DonchianChannelsData,
    ElderRayData,
    IchimokuData,
    Indicator,
    IndicatorError,
    IndicatorInput,
    IndicatorOutput,
    IndicatorResult,
    IndicatorsSummary,
    KeltnerChannelsData,
    MacdData,
    PatternSentiment,
    StochasticData,
    SupertrendData,
};

// ============================================================================
// Backtesting Engine (requires "backtesting" feature)
// ============================================================================
// Strategy backtesting with pre-built and custom strategies, position tracking,
// stop-loss/take-profit, comprehensive performance metrics, parameter optimization,
// walk-forward validation, Monte Carlo simulation, and multi-symbol portfolio.
#[cfg(feature = "backtesting")]
pub use finance_query_backtesting as backtesting;

// ============================================================================
// Compile-time thread-safety assertions
// ============================================================================
// Ticker and Tickers must be Send + Sync so they can be shared across
// async tasks and held across .await points (e.g., in Arc, tokio::spawn).
const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    let _ = assert_send_sync::<Ticker>;
    let _ = assert_send_sync::<Tickers>;
};

#[cfg(all(feature = "fuzzing", feature = "housetrades"))]
#[doc(hidden)]
pub use finance_query_congress::adapters::housetrades::fuzz::{
    __fuzz_pdf_extract_lines, __fuzz_pdf_unencrypted,
};

#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub use finance_query_yahoo::fuzz::__fuzz_pricing;

/// Wrappers over internal parsers for `benches/`.
///
/// Not part of the public API. Requires the `bench-internals` feature.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub mod __bench {
    pub use finance_query_yahoo::bench::*;

    #[cfg(feature = "housetrades")]
    pub use finance_query_congress::adapters::housetrades::fuzz::house_ptr_lines;
    #[cfg(feature = "fmp")]
    pub use finance_query_fmp::adapters::fmp::bench::{
        canonicalize_fmp_cashflow, parse_fmp_daily_chart, parse_fmp_income,
        parse_fmp_intraday_chart, parse_fmp_quote,
    };
    #[cfg(feature = "massive")]
    pub use finance_query_massive::adapters::massive::bench::{
        parse_polygon_bars, parse_polygon_income, parse_polygon_quote,
    };
}
