//! Implementation crate behind `finance-query`. Not a public API: depend on
//! `finance-query` and its feature flags instead.

#![warn(rustdoc::missing_crate_level_docs)]

extern crate self as finance_query;

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_base", "finance_query")
    };
}

// === Modules ===
// Public modules
/// External data source adapters (internal — use the public API modules).
pub(crate) mod adapters;
/// Error types and result definitions.
pub mod error;
/// Non-symbol-specific operations (search, lookup, screeners, market data, etc.).
pub mod finance;
pub mod edgar {
    //! SEC EDGAR API client (keyless — always available, no feature flag needed).
    //!
    //!
    //! Requires a one-time [`init`] call with a contact email address.
    pub use crate::adapters::edgar::{
        archive, company_facts, filing_index, init, init_with_config, init_with_rate, resolve_cik,
        search, submissions,
    };
}

// Internal modules
mod backoff;
pub mod config;
mod init;
/// Internals the `finance-query` provider code reaches into; not public API.
pub mod support;
use finance_query_types::constants;
#[doc(hidden)]
pub use init::__InitFields;
pub mod models;
#[cfg(feature = "risk")]
use finance_query_types::perf_metrics;
pub mod providers;
pub(crate) mod rate_limiter;
mod scrapers;
mod ticker;
mod tickers;
mod utils;

#[cfg(feature = "fred")]
pub mod fred {
    //! FRED economic data API (requires `fred` feature).
    //!
    //! Access 800k+ macroeconomic time series and US Treasury yield curve data.
    pub use crate::adapters::fred::{
        ReleaseDate, init, init_with_timeout, release_dates, series, treasury_yields,
    };
    pub use crate::models::economic::{MacroObservation, MacroSeries, TreasuryYield};
}

pub mod feeds;

#[cfg(feature = "risk")]
pub mod risk;

#[cfg(feature = "translation")]
pub mod translation;

// ============================================================================
// High-level API - Primary interface for most use cases
// ============================================================================
pub mod domains;
pub use models::quote::response::QuoteSummaryResponse;

/// Yahoo `quoteSummary` module types carried by [`QuoteSummaryResponse`].
///
/// A [`QuoteProvider`] implementation populates these; they are also what
/// [`Ticker::price`], [`Ticker::asset_profile`] and the other module
/// accessors return.
pub mod quote {
    pub use crate::models::corporate::calendar_events::EarningsCalendar;
    pub use crate::models::corporate::earnings::EarningsChart;
    pub use crate::models::corporate::earnings::FinancialsChart;
    pub use crate::models::corporate::earnings::QuarterlyEarnings;
    pub use crate::models::corporate::earnings::QuarterlyFinancials;
    pub use crate::models::corporate::earnings::YearlyFinancials;
    pub use crate::models::corporate::earnings_history::EarningsHistoryEntry;
    pub use crate::models::corporate::earnings_trend::EarningsEstimate;
    pub use crate::models::corporate::earnings_trend::EarningsTrendPeriod;
    pub use crate::models::corporate::earnings_trend::EpsRevisions;
    pub use crate::models::corporate::earnings_trend::EpsTrend;
    pub use crate::models::corporate::earnings_trend::RevenueEstimate;
    pub use crate::models::corporate::equity_performance::Benchmark;
    pub use crate::models::corporate::fund_ownership::FundOwner;
    pub use crate::models::corporate::fund_performance::AnnualReturn;
    pub use crate::models::corporate::fund_performance::AnnualTotalReturns;
    pub use crate::models::corporate::fund_performance::PastQuarterlyReturns;
    pub use crate::models::corporate::fund_performance::PerformanceOverviewCat;
    pub use crate::models::corporate::fund_performance::RiskOverviewStatistics;
    pub use crate::models::corporate::fund_performance::RiskOverviewStatisticsCat;
    pub use crate::models::corporate::fund_performance::RiskStatistic;
    pub use crate::models::corporate::fund_performance::TrailingReturns;
    pub use crate::models::corporate::fund_performance::TrailingReturnsCat;
    pub use crate::models::corporate::fund_performance::TrailingReturnsNav;
    pub use crate::models::corporate::fund_profile::FeesExpenses;
    pub use crate::models::corporate::fund_profile::FeesExpensesCat;
    pub use crate::models::corporate::fund_profile::ManagementInfo;
    pub use crate::models::corporate::insider_holders::InsiderHolder;
    pub use crate::models::corporate::insider_transactions::InsiderTransaction;
    pub use crate::models::corporate::institution_ownership::InstitutionOwner;
    pub use crate::models::corporate::recommendation_trend::RecommendationPeriod;
    pub use crate::models::corporate::sec_filings::SecExhibit;
    pub use crate::models::corporate::sec_filings::SecFiling;
    pub use crate::models::corporate::top_holdings::BondRating;
    pub use crate::models::corporate::top_holdings::EquityHoldings;
    pub use crate::models::corporate::top_holdings::Holding;
    pub use crate::models::corporate::top_holdings::SectorWeighting;
    pub use crate::models::corporate::upgrade_downgrade_history::GradeChange;
    pub use crate::models::corporate::{
        AssetProfile, CalendarEvents, CompanyOfficer, Earnings, EarningsHistory, EarningsTrend,
        EquityPerformance, FundOwnership, FundPerformance, FundProfile, InsiderHolders,
        InsiderTransactions, InstitutionOwnership, MajorHoldersBreakdown, NetSharePurchaseActivity,
        RecommendationTrend, SecFilings, SummaryProfile, TopHoldings, UpgradeDowngradeHistory,
    };
    pub use crate::models::fundamentals::balance_sheet_history::BalanceSheetHistory;
    pub use crate::models::fundamentals::balance_sheet_history::BalanceSheetHistoryQuarterly;
    pub use crate::models::fundamentals::cashflow_statement_history::CashflowStatementHistory;
    pub use crate::models::fundamentals::cashflow_statement_history::CashflowStatementHistoryQuarterly;
    pub use crate::models::fundamentals::income_statement_history::IncomeStatementHistory;
    pub use crate::models::fundamentals::income_statement_history::IncomeStatementHistoryQuarterly;
    pub use crate::models::fundamentals::{DefaultKeyStatistics, FinancialData, SummaryDetail};
    pub use crate::models::market::{IndexTrend, IndustryTrend, SectorTrend, TrendEstimate};
    pub use crate::models::quote::price::Price;
    pub use crate::models::quote::quote_type::QuoteTypeData;
    /// Types of the `equity_performance` module whose names repeat in this one.
    pub mod equity_performance {
        pub use crate::models::corporate::equity_performance::PerformanceOverview;
    }
    /// Types of the `fund_performance` module whose names repeat in this one.
    pub mod fund_performance {
        pub use crate::models::corporate::fund_performance::PerformanceOverview;
    }
}
pub use providers::CryptoProvider;
pub use providers::EconomicProvider;
pub use providers::ForexProvider;
pub use providers::{
    CalendarProvider, ChartProvider, CommoditiesProvider, CorporateProvider, DiscoveryProvider,
    FilingsProvider, FundamentalsProvider, FuturesProvider, IndicesProvider, MarketProvider,
    OptionsProvider, ProviderAdapter, ProviderCore, ProviderSet, QuoteProvider, Routes,
};
pub use providers::{
    Capability, CustomId, Fetch, Operation, PageCursor, Provider, ProviderHealth, ProviderPage,
    RetryPolicy, StockBarsRequest, StockListingRequest,
};

/// The attribute every capability trait implementation needs.
///
/// Re-exported so a downstream crate does not add its own `async-trait`
/// dependency and risk a version mismatch with this one. The trade is that
/// this crate's semver now covers `async-trait`: an `async-trait` 0.2 would
/// be a breaking change here, because downstream impls use this attribute.
pub use async_trait::async_trait;
pub use ticker::{ClientHandle, Ticker, TickerBuilder};

// Domain-specific query handles — constructable via Providers factory methods.
pub use domains::CryptoCoin;
pub use domains::ForexPair;
pub use domains::{EconomicCatalog, EconomicIndicator};

// Remaining Capability handles — indices, futures, commodities, filings, discovery
pub use domains::Commodity;
pub use domains::Discovery;
pub use domains::Filings;
pub use domains::FuturesContract;
pub use domains::Index;
pub use domains::Snapshot;
// `Market` is unconditional — its grouped-daily/crypto methods route through
// CHART/CRYPTO, which have their own (broader) per-method gating rather than
// requiring fmp/polygon/alphavantage.
pub use domains::Market;
pub use domains::MarketCalendar;

pub use tickers::{
    BatchCapitalGainsResponse, BatchChartsResponse, BatchDividendsResponse,
    BatchFinancialsResponse, BatchNewsResponse, BatchOptionsResponse, BatchQuotesAs,
    BatchQuotesResponse, BatchRecommendationsResponse, BatchSparksResponse, BatchSplitsResponse,
    SymbolMap, Tickers, TickersBuilder,
};

#[cfg(feature = "indicators")]
pub use tickers::BatchIndicatorsResponse;

// ============================================================================
// Error types and results
// ============================================================================
// Capability-routed response types (DISCOVERY / CALENDAR / MARKET / CHART)
pub use models::calendar::market::{CalendarDetail, CalendarKind, MarketCalendarEntry};
pub use models::chart::{PriceAdjustment, StockBar};
pub use models::discovery::listings::{StockListing, StockType, TickerChange};
pub use models::discovery::reference::{
    ExchangeInfo, ScreenerFilters, ScreenerMatch, SymbolDetails, SymbolMatch,
};
pub use models::market::performance::{
    IndustryPe, MoverDirection, MoverQuote, SectorPe, SectorPerformance, SectorPerformanceHistory,
};

pub use error::{ErrorCategory, FinanceError, Result, StreamErrorKind};

// ============================================================================
// Options - Configure API requests
// ============================================================================
pub use finance::{LookupOptions, LookupType, SearchOptions};

// ============================================================================
// Parameter enums - Used with Ticker and finance methods
// ============================================================================
pub use constants::fundamental_types;
pub use constants::indices::Region as IndicesRegion;
pub use constants::screeners::Screener;
pub use constants::sectors::Sector;
pub use constants::{Frequency, Interval, Region, StatementType, TimeRange, ValueFormat};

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
        CompanyFacts, CongressionalTrade, EdgarSearchResults, EdgarSubmissions, FailToDeliver,
        FilingSearchFilters, FilingSearchHit, FilingSection, FilingSectionForm, InsiderTrade,
        InstitutionalHolding, ProviderFiling, ProviderFilings, RiskFactor,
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
    market::industries::IndustryData,
    market::market_summary::MarketSummaryQuote,
    market::sectors::SectorData,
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
    ReleaseDate, TreasuryAuction, TreasuryAuctionQuery, UpcomingAuction,
};
pub use models::forex::ForexQuote;
pub use models::futures::FuturesQuote;
pub use models::futures::cot::{CommitmentsOfTraders, CotObservation};
pub use models::indices::{IndexConstituent, IndexConstituentChange, IndexQuote, MajorIndex};
pub use models::quote::snapshot::{AssetClass, MarketSnapshot};

// ============================================================================
// Nested types - Commonly accessed fields within response types
// ============================================================================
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
        ResearchReport, ResearchReports, SearchNews, SearchNewsList, SearchQuote, SearchQuotes,
        ThumbnailResolution,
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
    ConditionValue, EquityField, EquityScreenerQuery, FundField, FundScreenerQuery,
    LogicalOperator, Operator, QueryCondition, QueryGroup, QueryOperand, ScreenerField,
    ScreenerFieldExt, ScreenerFundCategory, ScreenerPeerGroup, ScreenerQuery, ScreenerQuoteType,
    SortType,
};

// ============================================================================
// Real-time streaming
// ============================================================================
// WebSocket-based real-time price streaming with a Flow-like Stream API.
pub mod streaming;

// ============================================================================
// Format type parameters — phantom types for compile-time format selection
// ============================================================================

/// Compile-time format type parameters for [`Quote`] and other
/// `FormattedValue`-bearing structs.
///
/// | Marker | `F::Value<f64>` | Access pattern |
/// |---|---|---|
/// | [`format::Both`]  | `FormattedValue<f64>` | `.raw` / `.fmt` / `.long_fmt` |
/// | [`format::Raw`]   | `f64`                 | direct (no unwrapping) |
/// | [`format::Pretty`] | `String`             | human-readable string |
///
/// ```no_run
/// # use finance_query_base as finance_query;
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// use finance_query::{format, Ticker};
/// let ticker = Ticker::new("AAPL").await?;
/// let quote: finance_query::Quote<format::Raw> = ticker.quote().await?;
/// # Ok(())
/// # }
/// ```
pub mod format {
    pub use crate::models::format::{Both, Format, Pretty, Raw};
}

// ============================================================================
// DataFrame support (requires "dataframe" feature)
// ============================================================================
// When enabled, structs with #[derive(ToDataFrame)] get to_dataframe() and the ToDataFrame trait.
#[cfg(feature = "dataframe")]
mod dataframe;
#[cfg(feature = "dataframe")]
#[doc(hidden)]
pub use finance_query_types::__dataframe;
#[cfg(feature = "dataframe")]
pub use finance_query_types::{FrameEnum, ToDataFrame};

/// Traits to import for method syntax on collections.
///
/// With the `dataframe` feature, `use finance_query::prelude::*;` brings
/// [`ToDataFrame`] into scope so `Vec<T>` and `[T]` convert with
/// `.to_dataframe()`.
pub mod prelude {
    #[cfg(feature = "dataframe")]
    pub use crate::ToDataFrame;
}

/// The polars version used in this crate's public signatures.
///
/// Use it to name polars types in code that touches this crate's signatures.
/// It enables only `lazy`, `polars-ops`, `fmt` and `dtype-struct`, so add
/// `polars` with `default-features = false` and the features you need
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
    // Individual indicator types
    BollingerBands,
    BollingerBandsData,
    BullBearPowerData,
    // Candlestick pattern types
    CandlePattern,
    DonchianChannelsData,
    ElderRayData,
    IchimokuData,
    Indicator,
    IndicatorError,
    IndicatorResult,
    IndicatorsSummary,
    KeltnerChannelsData,
    MacdData,
    MacdResult,
    PatternSentiment,
    StochasticData,
    SuperTrendData,
    atr,
    patterns,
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

/// Decode a Yahoo pricing frame from arbitrary bytes, for `fuzz/fuzz_targets`.
///
/// Not part of the public API. Requires the `fuzzing` feature.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub fn __fuzz_pricing(bytes: &[u8]) {
    use crate::streaming::yahoo::pricing::PricingData;

    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    let _ = PricingData::from_base64(&encoded).map(streaming::PriceUpdate::from);
    let _ = PricingData::from_base64(&String::from_utf8_lossy(bytes));
}

/// Wrappers over internal parsers for `benches/`.
///
/// Not part of the public API. Requires the `bench-internals` feature.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub mod __bench {
    use crate::adapters::yahoo::quote::quotes::parse_quotes_batch;
    use crate::models::quote::Quote;
    use crate::streaming::PriceUpdate;
    use crate::streaming::yahoo::pricing::{MarketHoursTypeProto, PricingData, QuoteTypeProto};

    /// A base64 pricing frame shaped like a live equity tick.
    pub fn pricing_frame() -> String {
        let data = PricingData {
            id: "AAPL".into(),
            price: 189.5,
            time: 1_700_000_000_000,
            currency: "USD".into(),
            exchange: "NMS".into(),
            quote_type: QuoteTypeProto::Equity as i32,
            market_hours: MarketHoursTypeProto::RegularMarket as i32,
            change_percent: -0.25,
            day_volume: 51_234_567,
            day_high: 190.1,
            day_low: 188.2,
            change: -0.48,
            short_name: "Apple Inc.".into(),
            open_price: 189.0,
            previous_close: 189.98,
            bid: 189.25,
            bid_size: 4,
            ask: 189.75,
            ask_size: 2,
            price_hint: 2,
            ..Default::default()
        };
        base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            prost::Message::encode_to_vec(&data),
        )
    }

    /// Decode a base64 pricing frame into the public update type.
    pub fn decode_pricing(encoded: &str) -> Option<PriceUpdate> {
        PricingData::from_base64(encoded)
            .ok()
            .map(PriceUpdate::from)
    }

    /// Run a Yahoo WebSocket text frame through the stream handler and return
    /// the update it broadcast.
    pub fn handle_text_frame(text: &str) -> Option<PriceUpdate> {
        let (tx, mut rx) = tokio::sync::broadcast::channel(1);
        crate::streaming::yahoo::handle_text_message(text, &tx).ok()?;
        rx.try_recv().ok()
    }

    /// Parse a Yahoo batch-quote body and convert each row to a [`Quote`].
    pub fn parse_quote_batch(body: &[u8]) -> crate::Result<Vec<(String, Quote)>> {
        Ok(parse_quotes_batch(body)?
            .into_iter()
            .map(|(symbol, response)| (symbol, Quote::from_response(&response, None, None)))
            .collect())
    }

    /// Parse a Yahoo chart body into a [`Chart`](crate::Chart).
    pub fn parse_chart(body: &[u8]) -> crate::Result<crate::Chart> {
        crate::adapters::yahoo::chart::parse_chart_data(serde_json::from_slice(body)?, "AAPL")
    }

    /// Parse a Yahoo quote-summary body and convert it to a [`Quote`].
    pub fn parse_quote_summary(body: &[u8]) -> crate::Result<Quote> {
        let response = crate::adapters::yahoo::quote::summary::parse_summary(
            serde_json::from_slice(body)?,
            "AAPL",
        )?;
        Ok(Quote::from_response(&response, None, None))
    }
}
