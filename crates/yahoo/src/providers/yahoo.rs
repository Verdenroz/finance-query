//! Yahoo Finance provider implementation.
//!
//! Wraps YahooClient and delegates conversion to adapter functions
//! to keep this file focused on routing and lifecycle.

use crate::adapters::yahoo::client::YahooClient;
use crate::adapters::yahoo::session::LazySession;
use finance_query_base::config::ClientConfig;
use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::providers::Operation;
use finance_query_base::providers::{
    CalendarProvider, ChartProvider, CommoditiesProvider, CorporateProvider, DiscoveryProvider,
    FundamentalsProvider, FuturesProvider, IndicesProvider, MarketProvider, OptionsProvider,
    ProviderAdapter, ProviderCore, QuoteProvider,
};
use finance_query_base::support::common::dates::{epoch_day_of, midnight_epoch};
use finance_query_types::constants::{Interval, TimeRange};
use std::sync::Arc;

/// Completes the Yahoo-derived [`SymbolDetails`](finance_query_base::models::discovery::reference::SymbolDetails)
/// for a symbol with fields another source supplies.
#[doc(hidden)]
pub type SymbolDetailsHook = fn(
    String,
    finance_query_base::models::discovery::reference::SymbolDetails,
) -> futures::future::BoxFuture<
    'static,
    finance_query_base::models::discovery::reference::SymbolDetails,
>;

#[doc(hidden)]
pub struct YahooProvider {
    session: Arc<LazySession>,
    details_hook: Option<SymbolDetailsHook>,
}

impl YahooProvider {
    pub fn new(session: Arc<LazySession>) -> Self {
        Self {
            session,
            details_hook: None,
        }
    }

    pub fn with_details_hook(mut self, hook: SymbolDetailsHook) -> Self {
        self.details_hook = Some(hook);
        self
    }

    /// A provider whose session has not authenticated yet, for capability
    /// introspection; no request is made until a fetch needs the client.
    pub fn unauthenticated() -> Self {
        Self::new(Arc::new(LazySession::new(ClientConfig::default())))
    }

    async fn client(&self) -> Result<Arc<YahooClient>> {
        self.session.client().await
    }
}

impl ProviderCore for YahooProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Yahoo
    }
}

#[async_trait::async_trait]
impl QuoteProvider for YahooProvider {
    async fn fetch_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::quote::QuoteSummaryResponse> {
        crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol).await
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
        crate::adapters::yahoo::quote::quotes::fetch_quotes_batch(&*self.client().await?, symbols)
            .await
    }
}

#[async_trait::async_trait]
impl ChartProvider for YahooProvider {
    async fn fetch_chart(
        &self,
        symbol: &str,
        interval: Interval,
        range: TimeRange,
    ) -> Result<finance_query_base::models::chart::Chart> {
        crate::adapters::yahoo::chart::check_served(interval, range, chrono::Utc::now())?;
        crate::adapters::yahoo::chart::fetch_chart(&*self.client().await?, symbol, interval, range)
            .await
    }

    async fn fetch_chart_range(
        &self,
        symbol: &str,
        interval: Interval,
        start: i64,
        end: i64,
    ) -> Result<finance_query_base::models::chart::Chart> {
        crate::adapters::yahoo::chart::check_start_served(
            interval,
            start,
            chrono::Utc::now().timestamp(),
        )?;
        crate::adapters::yahoo::chart::check_span_served(interval, start, end)?;
        crate::adapters::yahoo::chart::fetch_chart_with_dates(
            &*self.client().await?,
            symbol,
            interval,
            start,
            end,
        )
        .await
    }

    async fn fetch_spark(
        &self,
        symbols: &[&str],
        interval: Interval,
        range: TimeRange,
    ) -> Result<Vec<(String, finance_query_base::models::chart::spark::Spark)>> {
        use crate::adapters::yahoo::common::requested_spelling;
        use crate::adapters::yahoo::quote::spark;
        use crate::adapters::yahoo::wire::SparkResponse;
        use futures::{StreamExt, TryStreamExt};

        let client = self.client().await?;
        let client = &client;
        let mut requests = Vec::new();
        for chunk in symbols.chunks(spark::MAX_SYMBOLS) {
            requests.push(spark::fetch(client, chunk, interval, range));
        }
        let pages: Vec<serde_json::Value> = futures::stream::iter(requests)
            .buffered(spark::MAX_CONCURRENT_REQUESTS)
            .try_collect()
            .await?;

        let mut out = Vec::new();
        for json in pages {
            for result in SparkResponse::from_json(json)?
                .spark
                .result
                .unwrap_or_default()
            {
                if let Some(mut spark) = result.into_spark(Some(interval), Some(range)) {
                    match requested_spelling(symbols, &result.symbol) {
                        Some(requested) => {
                            spark.symbol = requested.to_string();
                            out.push((spark.symbol.clone(), spark));
                        }
                        None => out.push((result.symbol.clone(), spark)),
                    }
                }
            }
        }
        Ok(out)
    }
}

#[async_trait::async_trait]
impl FundamentalsProvider for YahooProvider {
    /// Derived from `defaultKeyStatistics` rather than a dedicated endpoint:
    /// Yahoo reports the current and prior-month settlement snapshots (with
    /// `shortRatio` as days-to-cover), so the default keyless route serves
    /// short interest without an API key. Route to Massive for deeper history.
    async fn fetch_short_interest(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::ShortInterest>> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        let stats = resp.default_key_statistics.ok_or_else(|| {
            finance_query_base::error::FinanceError::response_structure(
                "defaultKeyStatistics",
                format!("no key statistics returned for {symbol}"),
            )
        })?;

        let mut out = Vec::new();
        if let Some(shares) = stats.shares_short.as_ref().and_then(|v| v.raw) {
            out.push(init!(
                finance_query_base::models::fundamentals::ShortInterest {
                    settlement_date: stats
                        .date_short_interest
                        .as_ref()
                        .and_then(|v| v.raw)
                        .and_then(epoch_day_of),
                    short_interest: Some(shares as f64),
                    avg_daily_volume: None,
                    days_to_cover: stats.short_ratio.as_ref().and_then(|v| v.raw),
                }
            ));
        }
        if let Some(shares) = stats.shares_short_prior_month.as_ref().and_then(|v| v.raw) {
            out.push(init!(
                finance_query_base::models::fundamentals::ShortInterest {
                    settlement_date: stats
                        .shares_short_previous_month_date
                        .as_ref()
                        .and_then(|v| v.raw)
                        .and_then(epoch_day_of),
                    short_interest: Some(shares as f64),
                    avg_daily_volume: None,
                    days_to_cover: None,
                }
            ));
        }
        Ok(out)
    }

    /// Derived from `defaultKeyStatistics` (`floatShares` /
    /// `sharesOutstanding`) rather than a dedicated endpoint.
    async fn fetch_share_float(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::ShareFloat> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        let stats = resp.default_key_statistics.ok_or_else(|| {
            finance_query_base::error::FinanceError::response_structure(
                "defaultKeyStatistics",
                format!("no key statistics returned for {symbol}"),
            )
        })?;
        Ok(init!(
            finance_query_base::models::fundamentals::ShareFloat {
                symbol: Some(symbol.to_string()),
                float_percent: None,
                float_shares: stats.float_shares.as_ref().and_then(|v| v.raw),
                shares_outstanding: super::yahoo_ttm::company_shares(&stats),
                date: None,
            }
        ))
    }

    async fn fetch_financials(
        &self,
        symbol: &str,
        stmt_type: finance_query_base::StatementType,
        frequency: finance_query_base::Frequency,
    ) -> Result<finance_query_base::models::fundamentals::FinancialStatement> {
        let mut stmt = crate::adapters::yahoo::fundamentals::fetch(
            &*self.client().await?,
            symbol,
            stmt_type,
            frequency,
        )
        .await?;
        stmt.provider_id = Some(finance_query_base::providers::Provider::Yahoo);
        stmt.statement = finance_query_base::providers::statement_metrics::canonicalize(
            finance_query_base::providers::Provider::Yahoo,
            stmt_type,
            stmt.statement,
        );
        Ok(stmt)
    }

    /// Derived from `recommendationTrend`'s current-period ("0m") counts
    /// rather than a dedicated endpoint. `consensus` (a headline label like
    /// `"Buy"`) has no Yahoo equivalent and stays unset.
    async fn fetch_rating_consensus(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::RatingConsensus> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(recommendation_trend_to_rating_consensus(
            symbol,
            resp.recommendation_trend.map(|b| *b),
        ))
    }

    /// Assembled from `assetProfile` and `price`. Yahoo has no single
    /// endpoint matching this shape's fields.
    async fn fetch_company_profile(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::CompanyProfile> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(profile_and_price_to_company_profile(
            symbol,
            resp.asset_profile.map(|b| *b),
            resp.price.map(|b| *b),
        ))
    }

    /// Derived from `financialData`'s target-price fields rather than a
    /// dedicated endpoint.
    async fn fetch_price_target_consensus(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::PriceTargetConsensus> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(financial_data_to_price_target_consensus(
            symbol,
            resp.financial_data.map(|b| *b),
        ))
    }

    /// Derived from `upgradeDowngradeHistory`, the same module
    /// `Ticker::upgrade_downgrade_history()` surfaces.
    async fn fetch_grading_actions(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::GradingAction>> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(upgrade_downgrade_history_to_grading_actions(
            symbol,
            resp.upgrade_downgrade_history.map(|b| *b),
        ))
    }

    /// Derived from `earningsHistory`.
    async fn fetch_earnings_surprises(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::EarningsSurprise>> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(earnings_history_to_surprises(
            symbol,
            resp.earnings_history.map(|b| *b),
        ))
    }

    /// Assembled from `fundProfile`, `summaryDetail`, and `topHoldings`,
    /// modules already fetched on every quote call. Coverage is ragged
    /// against FMP/Alpha Vantage's own partial `EtfProfile` sources:
    /// `inception_date` stays unset since none of Yahoo's fund modules
    /// carry it.
    async fn fetch_etf_profile(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::EtfProfile> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        fund_modules_to_etf_profile(
            symbol,
            resp.price.map(|b| *b),
            resp.summary_detail.map(|b| *b),
            resp.fund_profile.map(|b| *b),
            resp.top_holdings.map(|b| *b),
        )
    }

    /// Computed locally from Yahoo's trailing income and cash-flow series, the
    /// quarterly balance sheet and the quote: see `super::yahoo_ttm` for which
    /// fields are derivable and which stay unset.
    async fn fetch_key_metrics_ttm(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::KeyMetricsTtm> {
        super::yahoo_ttm::fetch_key_metrics_ttm(&*self.client().await?, symbol).await
    }

    /// Computed locally from Yahoo's trailing income and cash-flow series, the
    /// quarterly balance sheet and the quote: see `super::yahoo_ttm` for which
    /// fields are derivable and which stay unset.
    async fn fetch_ratios_ttm(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::fundamentals::FinancialRatiosTtm> {
        super::yahoo_ttm::fetch_ratios_ttm(&*self.client().await?, symbol).await
    }
}

fn recommendation_trend_to_rating_consensus(
    symbol: &str,
    trend: Option<finance_query_base::models::corporate::RecommendationTrend>,
) -> finance_query_base::models::fundamentals::RatingConsensus {
    let period = trend.and_then(|t| {
        t.trend
            .into_iter()
            .find(|p| p.period.as_deref() == Some("0m"))
    });
    init!(finance_query_base::models::fundamentals::RatingConsensus {
        symbol: Some(symbol.to_string()),
        strong_buy: period.as_ref().and_then(|p| p.strong_buy),
        buy: period.as_ref().and_then(|p| p.buy),
        hold: period.as_ref().and_then(|p| p.hold),
        sell: period.as_ref().and_then(|p| p.sell),
        strong_sell: period.as_ref().and_then(|p| p.strong_sell),
        consensus: None,
    })
}

fn profile_and_price_to_company_profile(
    symbol: &str,
    profile: Option<finance_query_base::models::corporate::AssetProfile>,
    price: Option<finance_query_base::models::quote::price::Price>,
) -> finance_query_base::models::fundamentals::CompanyProfile {
    init!(finance_query_base::models::fundamentals::CompanyProfile {
        symbol: Some(symbol.to_string()),
        name: price
            .as_ref()
            .and_then(|p| p.short_name.clone().or_else(|| p.long_name.clone())),
        description: profile
            .as_ref()
            .and_then(|p| p.long_business_summary.clone()),
        asset_type: price
            .as_ref()
            .and_then(|p| p.quote_type)
            .map(|t| t.to_string()),
        exchange: price.as_ref().and_then(|p| p.exchange_name.clone()),
        currency: price.as_ref().and_then(|p| p.currency.clone()),
        country: profile.as_ref().and_then(|p| p.country.clone()),
        sector: profile.as_ref().and_then(|p| p.sector.clone()),
        industry: profile.as_ref().and_then(|p| p.industry.clone()),
        market_cap: price
            .as_ref()
            .and_then(|p| p.market_cap.as_ref())
            .and_then(|v| v.raw)
            .map(|v| v as f64),
        isin: None,
        cusip: None,
        active: None,
        is_etf: None,
        is_adr: None,
        is_fund: None,
        cik: None,
        ipo_date: None,
        provider_id: Some(finance_query_base::Provider::Yahoo),
    })
}

fn profile_and_price_to_symbol_details(
    symbol: &str,
    profile: Option<finance_query_base::models::corporate::AssetProfile>,
    price: Option<finance_query_base::models::quote::price::Price>,
    key_stats: Option<finance_query_base::models::quote::DefaultKeyStatistics>,
) -> finance_query_base::models::discovery::reference::SymbolDetails {
    let company_profile =
        profile_and_price_to_company_profile(symbol, profile.clone(), price.clone());
    init!(
        finance_query_base::models::discovery::reference::SymbolDetails {
            symbol: symbol.to_string(),
            name: company_profile.name,
            description: company_profile.description,
            exchange: company_profile.exchange,
            asset_type: company_profile.asset_type,
            market_cap: company_profile.market_cap,
            cik: None,
            sic_code: None,
            sic_description: None,
            homepage_url: profile.as_ref().and_then(|p| p.website.clone()),
            employees: profile
                .as_ref()
                .and_then(|p| p.full_time_employees)
                .map(|v| v as u64),
            list_date: None,
            shares_outstanding: key_stats
                .as_ref()
                .and_then(super::yahoo_ttm::company_shares),
            composite_figi: None,
            share_class_figi: None,
            active: None,
            delisted_at: None,
            provider_id: Some(finance_query_base::Provider::Yahoo),
        }
    )
}

fn financial_data_to_price_target_consensus(
    symbol: &str,
    data: Option<finance_query_base::models::quote::FinancialData>,
) -> finance_query_base::models::fundamentals::PriceTargetConsensus {
    init!(
        finance_query_base::models::fundamentals::PriceTargetConsensus {
            symbol: Some(symbol.to_string()),
            target_high: data
                .as_ref()
                .and_then(|d| d.target_high_price.as_ref())
                .and_then(|v| v.raw),
            target_low: data
                .as_ref()
                .and_then(|d| d.target_low_price.as_ref())
                .and_then(|v| v.raw),
            target_consensus: data
                .as_ref()
                .and_then(|d| d.target_mean_price.as_ref())
                .and_then(|v| v.raw),
            target_median: data
                .as_ref()
                .and_then(|d| d.target_median_price.as_ref())
                .and_then(|v| v.raw),
        }
    )
}

fn upgrade_downgrade_history_to_grading_actions(
    symbol: &str,
    history: Option<finance_query_base::models::quote::UpgradeDowngradeHistory>,
) -> Vec<finance_query_base::models::fundamentals::GradingAction> {
    history
        .map(|h| h.history)
        .unwrap_or_default()
        .into_iter()
        .map(|g| {
            init!(finance_query_base::models::fundamentals::GradingAction {
                symbol: Some(symbol.to_string()),
                date: g.grade_date.and_then(epoch_day_of),
                grading_company: g.firm,
                previous_grade: g.from_grade,
                new_grade: g.to_grade,
            })
        })
        .collect()
}

fn earnings_history_to_surprises(
    symbol: &str,
    history: Option<finance_query_base::models::quote::EarningsHistory>,
) -> Vec<finance_query_base::models::fundamentals::EarningsSurprise> {
    let mut surprises: Vec<_> = history
        .map(|h| h.history)
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            init!(finance_query_base::models::fundamentals::EarningsSurprise {
                symbol: Some(symbol.to_string()),
                period_end: e.quarter.and_then(|v| v.raw).and_then(epoch_day_of),
                report_date: None,
                actual_eps: e.eps_actual.and_then(|v| v.raw),
                estimated_eps: e.eps_estimate.and_then(|v| v.raw),
                surprise: e.eps_difference.and_then(|v| v.raw),
                surprise_percent: e.surprise_percent.and_then(|v| v.raw),
            })
        })
        .collect();
    surprises.sort_by_key(|s| std::cmp::Reverse(s.period_end));
    surprises
}

fn fund_modules_to_etf_profile(
    symbol: &str,
    price: Option<finance_query_base::models::quote::price::Price>,
    summary_detail: Option<finance_query_base::models::quote::SummaryDetail>,
    fund_profile: Option<finance_query_base::models::quote::FundProfile>,
    top_holdings: Option<finance_query_base::models::quote::TopHoldings>,
) -> Result<finance_query_base::models::fundamentals::EtfProfile> {
    if fund_profile.is_none() && top_holdings.is_none() {
        return Err(finance_query_base::error::FinanceError::symbol_not_found(
            symbol,
            "not a fund",
        ));
    }
    let (asset_type, fees) = match fund_profile {
        Some(p) => (p.legal_type, p.fees_expenses_investment),
        None => (None, None),
    };
    let (holdings, sector_weightings) = match top_holdings {
        Some(t) => (t.holdings.unwrap_or_default(), t.sector_weightings),
        None => (Vec::new(), None),
    };

    Ok(init!(
        finance_query_base::models::fundamentals::EtfProfile {
            symbol: Some(symbol.to_string()),
            name: price
                .as_ref()
                .and_then(|p| p.short_name.clone().or_else(|| p.long_name.clone())),
            asset_type,
            // Yahoo reports total net assets in millions; the canonical field is
            // an absolute value (confirmed against Alpha Vantage's own mapping).
            net_assets: fees
                .as_ref()
                .and_then(|f| f.total_net_assets.as_ref())
                .and_then(|v| v.raw)
                .map(|millions| millions * 1_000_000.0),
            net_expense_ratio: fees
                .as_ref()
                .and_then(|f| f.annual_report_expense_ratio.as_ref())
                .and_then(|v| v.raw),
            portfolio_turnover: fees
                .as_ref()
                .and_then(|f| f.annual_holdings_turnover.as_ref())
                .and_then(|v| v.raw),
            dividend_yield: summary_detail
                .and_then(|s| s.dividend_yield)
                .and_then(|v| v.raw),
            inception_date: None,
            holdings: holdings
                .into_iter()
                .map(
                    |h| init!(finance_query_base::models::fundamentals::EtfHolding {
                        symbol: h.symbol,
                        description: h.holding_name,
                        weight: h.holding_percent.and_then(|v| v.raw).map(|p| p / 100.0),
                    })
                )
                .collect(),
            sector_weightings: sector_weightings
                .map(sector_weighting_rows)
                .unwrap_or_default(),
            country_weightings: Vec::new(),
        }
    ))
}

fn sector_weighting_rows(
    sw: finance_query_base::models::corporate::top_holdings::SectorWeighting,
) -> Vec<finance_query_base::models::fundamentals::EtfSectorWeighting> {
    use finance_query_types::constants::sectors::Sector;
    [
        (Sector::RealEstate, sw.realestate),
        (Sector::ConsumerCyclical, sw.consumer_cyclical),
        (Sector::BasicMaterials, sw.basic_materials),
        (Sector::ConsumerDefensive, sw.consumer_defensive),
        (Sector::Technology, sw.technology),
        (Sector::CommunicationServices, sw.communication_services),
        (Sector::FinancialServices, sw.financial_services),
        (Sector::Utilities, sw.utilities),
        (Sector::Industrials, sw.industrials),
        (Sector::Energy, sw.energy),
        (Sector::Healthcare, sw.healthcare),
    ]
    .into_iter()
    .filter_map(|(sector, weight)| {
        weight.and_then(|v| v.raw).map(|w| {
            init!(
                finance_query_base::models::fundamentals::EtfSectorWeighting {
                    sector: Some(sector.display_name().to_string()),
                    weight: Some(w),
                }
            )
        })
    })
    .collect()
}

#[async_trait::async_trait]
impl FuturesProvider for YahooProvider {
    /// Derived from the generic quote endpoint, the same resolution trick
    /// used for indices and commodities. `expiration_date` and `underlying`
    /// stay unset: Yahoo's quote modules carry no contract metadata for
    /// futures instruments.
    async fn fetch_futures_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::futures::FuturesQuote> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(price_and_summary_to_futures_quote(
            symbol,
            resp.price.map(|b| *b),
            resp.summary_detail.map(|b| *b),
        ))
    }
}

fn price_and_summary_to_futures_quote(
    symbol: &str,
    price: Option<finance_query_base::models::quote::price::Price>,
    summary_detail: Option<finance_query_base::models::quote::SummaryDetail>,
) -> finance_query_base::models::futures::FuturesQuote {
    init!(finance_query_base::models::futures::FuturesQuote {
        symbol: symbol.to_string(),
        name: price
            .as_ref()
            .and_then(|p| p.short_name.clone().or_else(|| p.long_name.clone())),
        underlying: None,
        exchange: price.as_ref().and_then(|p| p.exchange_name.clone()),
        expiration_date: None,
        price: price.as_ref().and_then(|p| p.current_price()),
        change: price.as_ref().and_then(|p| p.day_change()),
        change_percent: price.as_ref().and_then(|p| p.day_change_percent()),
        open_interest: summary_detail
            .and_then(|s| s.open_interest)
            .and_then(|v| v.raw),
        volume: price
            .as_ref()
            .and_then(|p| p.regular_market_volume.as_ref())
            .and_then(|v| v.raw),
        timestamp: price.and_then(|p| p.regular_market_time),
    })
}

#[async_trait::async_trait]
impl CorporateProvider for YahooProvider {
    async fn fetch_news(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::news::News>> {
        crate::scrapers::stockanalysis::scrape_symbol_news(self.session.config(), symbol).await
    }

    async fn fetch_events(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::chart::events::ChartEvents> {
        crate::adapters::yahoo::chart::fetch_events(&*self.client().await?, symbol).await
    }

    async fn fetch_similar_symbols(
        &self,
        symbol: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::corporate::recommendation::SimilarSymbol>> {
        crate::adapters::yahoo::corporate::recommendations::fetch(
            &*self.client().await?,
            symbol,
            limit,
        )
        .await
    }

    async fn fetch_earnings_transcript(
        &self,
        symbol: &str,
        quarter: Option<finance_query_base::FiscalQuarter>,
        year: Option<i32>,
    ) -> Result<finance_query_base::models::corporate::earnings_transcript::EarningsTranscript>
    {
        crate::adapters::yahoo::corporate::transcripts::fetch_for_symbol(
            &*self.client().await?,
            symbol,
            quarter,
            year,
        )
        .await
    }
}

#[async_trait::async_trait]
impl MarketProvider for YahooProvider {
    /// Derived from Yahoo's predefined screeners (`day_gainers`,
    /// `day_losers`, `most_actives`) rather than a dedicated movers endpoint,
    /// so movers work on the default keyless route.
    async fn fetch_market_movers(
        &self,
        direction: finance_query_base::models::market::performance::MoverDirection,
    ) -> Result<Vec<finance_query_base::models::market::performance::MoverQuote>> {
        use finance_query_base::models::market::performance::MoverDirection;
        use finance_query_types::constants::screeners::Screener;

        let screener = match direction {
            MoverDirection::Gainers => Screener::DayGainers,
            MoverDirection::Losers => Screener::DayLosers,
            MoverDirection::MostActive => Screener::MostActives,
            _ => {
                return Err(finance_query_base::providers::Operation::MarketMovers
                    .not_supported(finance_query_base::Provider::Yahoo));
            }
        };
        let results = crate::adapters::yahoo::discovery::screeners::fetch(
            &*self.client().await?,
            screener,
            &finance_query_base::models::discovery::screeners::ScreenerOptions::default(),
        )
        .await?;
        Ok(screener_quotes_to_movers(results))
    }

    /// Fans out over Yahoo's per-sector overview pages, one request per
    /// sector. There's no bulk sector-performance endpoint. A retriable
    /// failure fails the call; another failed sector is omitted, and the call
    /// fails when every sector does.
    async fn fetch_sector_performance(
        &self,
    ) -> Result<Vec<finance_query_base::models::market::performance::SectorPerformance>> {
        use finance_query_types::constants::sectors::Sector;

        let client = self.client().await?;
        let client = &client;
        let fetches = Sector::all().iter().map(|&sector| async move {
            crate::adapters::yahoo::market::sectors::fetch(client, sector)
                .await
                .inspect_err(|err| {
                    tracing::warn!(target: log_target!(), "failed to fetch {sector:?} sector performance: {err}");
                })
        });
        let sectors = keep_sector_successes(futures::future::join_all(fetches).await)?;
        Ok(sectors
            .into_iter()
            .map(sector_data_to_performance)
            .collect())
    }

    async fn fetch_sector_performance_history(
        &self,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::market::performance::SectorPerformanceHistory>>
    {
        crate::adapters::yahoo::market::sector_history::fetch_sector_performance_history(
            &*self.client().await?,
            limit,
        )
        .await
    }

    /// Fans out over the 11 GICS sectors' equity screeners. There's no
    /// bulk sector-P/E endpoint, so this aggregates each sector's constituent
    /// trailing P/E by median (more outlier-robust than a mean against
    /// mega-cap or negative-earnings names). Industry P/E stays unrouted:
    /// the same fan-out over ~160 industry slugs is too costly for one
    /// call, and thin industries wouldn't have enough sampled P/Es for a
    /// meaningful aggregate. A sector with no positive trailing P/E sample is
    /// listed with no `pe`. A retriable failure fails the call; another
    /// failed sector is omitted, and the call fails when every sector does.
    async fn fetch_sector_pe(
        &self,
    ) -> Result<Vec<finance_query_base::models::market::performance::SectorPe>> {
        use crate::adapters::yahoo::discovery::screeners::{WireQuery, fetch_wire};
        use finance_query_types::constants::sectors::Sector;

        const SAMPLE_SIZE: u32 = 50;

        let client = self.client().await?;
        let client = &client;
        let fetches = Sector::all().iter().map(|&sector| async move {
            // Unfiltered, market-cap-sorted results skew toward foreign ADR/CDI
            // listings of the same mega-caps (e.g. "AAPL.BA"), which don't carry
            // trailingPE and would starve the median of real samples.
            let query = WireQuery::equity(
                [
                    ("sector", sector.display_name().to_string()),
                    ("region", "us".to_string()),
                ],
                [],
                Some(SAMPLE_SIZE),
            );
            let fetched = match query {
                Ok(query) => fetch_wire(client, &query).await,
                Err(err) => Err(err),
            };
            fetched
                .map(|quotes| {
                    Some(init!(finance_query_base::models::market::performance::SectorPe {
                        sector: sector.display_name().to_string(),
                        exchange: None,
                        pe: median_trailing_pe(&quotes),
                        date: None,
                    }))
                })
                .inspect_err(|err| {
                    tracing::warn!(target: log_target!(), "failed to fetch {sector:?} sector P/E: {err}");
                })
        });
        collect_sector_pe(futures::future::join_all(fetches).await)
    }
}

/// Sector P/Es from every sector that fetched, under [`keep_sector_successes`].
fn collect_sector_pe(
    results: Vec<Result<Option<finance_query_base::models::market::performance::SectorPe>>>,
) -> Result<Vec<finance_query_base::models::market::performance::SectorPe>> {
    Ok(keep_sector_successes(results)?
        .into_iter()
        .flatten()
        .collect())
}

/// Per-sector results with failed sectors skipped. A retriable failure fails
/// the call, so a partial list is not passed off as complete. Other failures
/// are skipped, and the first is returned only when every sector failed.
fn keep_sector_successes<T>(results: Vec<Result<T>>) -> Result<Vec<T>> {
    let mut first_error = None;
    let mut sectors = Vec::new();
    for result in results {
        match result {
            Ok(sector) => sectors.push(sector),
            Err(err) if err.is_retriable() => return Err(err),
            Err(err) => {
                first_error.get_or_insert(err);
            }
        }
    }
    match first_error {
        Some(err) if sectors.is_empty() => Err(err),
        _ => Ok(sectors),
    }
}

/// Median trailing P/E across screener rows, excluding non-positive or
/// non-finite values (negative-earnings companies aren't meaningfully
/// "priced" via P/E, so including them would skew the aggregate).
fn median_trailing_pe(
    quotes: &[finance_query_base::models::discovery::screeners::ScreenerQuote],
) -> Option<f64> {
    let mut values: Vec<f64> = quotes
        .iter()
        .filter_map(|q| q.trailing_pe.as_ref().and_then(|v| v.raw))
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        (values[mid - 1] + values[mid]) / 2.0
    } else {
        values[mid]
    })
}

fn sector_data_to_performance(
    data: finance_query_base::models::market::sectors::SectorData,
) -> finance_query_base::models::market::performance::SectorPerformance {
    init!(
        finance_query_base::models::market::performance::SectorPerformance {
            sector: data.name,
            exchange: None,
            change_percent: data
                .performance
                .and_then(|p| p.day_change_percent)
                .and_then(|v| v.raw),
        }
    )
}

/// Map screener rows to canonical mover quotes.
fn screener_quotes_to_movers(
    results: finance_query_base::models::discovery::screeners::ScreenerResults,
) -> Vec<finance_query_base::models::market::performance::MoverQuote> {
    results
        .quotes
        .into_iter()
        .map(|q| {
            init!(
                finance_query_base::models::market::performance::MoverQuote {
                    name: q.short_name.or(q.long_name),
                    symbol: q.symbol,
                    price: q.regular_market_price.raw,
                    change: q.regular_market_change.raw,
                    change_percent: q.regular_market_change_percent.raw,
                    exchange: None,
                }
            )
        })
        .collect()
}

#[async_trait::async_trait]
impl IndicesProvider for YahooProvider {
    /// Derived from the generic quote endpoint rather than a dedicated index
    /// endpoint: Yahoo resolves index symbols (`^GSPC`) the same way it
    /// resolves equities, so the default keyless route serves index quotes.
    async fn fetch_index_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::indices::IndexQuote> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(price_to_index_quote(symbol, resp.price.as_deref()))
    }
}

fn price_to_index_quote(
    symbol: &str,
    price: Option<&finance_query_base::models::quote::price::Price>,
) -> finance_query_base::models::indices::IndexQuote {
    init!(finance_query_base::models::indices::IndexQuote {
        symbol: symbol.to_string(),
        name: price.and_then(|p| p.short_name.clone().or_else(|| p.long_name.clone())),
        price: price.and_then(|p| p.current_price()),
        change: price.and_then(|p| p.day_change()),
        change_percent: price.and_then(|p| p.day_change_percent()),
        timestamp: price.and_then(|p| p.regular_market_time),
    })
}

#[async_trait::async_trait]
impl CommoditiesProvider for YahooProvider {
    /// Derived from the generic quote endpoint: Yahoo resolves commodity
    /// futures symbols (`GC=F`) the same way it resolves equities. `unit`
    /// stays unset, matching FMP's own commodity mapping.
    async fn fetch_commodity_quote(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::commodities::CommodityQuote> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        Ok(price_to_commodity_quote(symbol, resp.price.as_deref()))
    }
}

fn price_to_commodity_quote(
    symbol: &str,
    price: Option<&finance_query_base::models::quote::price::Price>,
) -> finance_query_base::models::commodities::CommodityQuote {
    init!(finance_query_base::models::commodities::CommodityQuote {
        symbol: symbol.to_string(),
        name: price.and_then(|p| p.short_name.clone().or_else(|| p.long_name.clone())),
        unit: None,
        price: price.and_then(|p| p.current_price()),
        change: price.and_then(|p| p.day_change()),
        change_percent: price.and_then(|p| p.day_change_percent()),
        timestamp: price.and_then(|p| p.regular_market_time),
    })
}

#[async_trait::async_trait]
impl DiscoveryProvider for YahooProvider {
    /// Derived from Yahoo's fuzzy quote search rather than a dedicated
    /// discovery endpoint, the same call `finance::search` makes, mapped
    /// onto the provider-neutral `SymbolMatch` shape.
    async fn fetch_symbol_search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        let options =
            crate::adapters::yahoo::discovery::search::SearchOptions::new().quotes_count(limit);
        let results = self.client().await?.search(query, &options).await?;
        Ok(search_quotes_to_symbol_matches(results.quotes))
    }

    /// Built from Yahoo's own profile/price/key-statistics modules, then
    /// passed through the details hook when one is set. `list_date` has no
    /// keyless source anywhere and stays unset on this path.
    async fn fetch_symbol_details(
        &self,
        symbol: &str,
    ) -> Result<finance_query_base::models::discovery::reference::SymbolDetails> {
        let resp =
            crate::adapters::yahoo::quote::summary::fetch_summary(&*self.client().await?, symbol)
                .await?;
        let details = profile_and_price_to_symbol_details(
            symbol,
            resp.asset_profile.map(|b| *b),
            resp.price.map(|b| *b),
            resp.default_key_statistics.map(|b| *b),
        );

        match self.details_hook {
            Some(hook) => Ok(hook(symbol.to_string(), details).await),
            None => Ok(details),
        }
    }

    /// Derived from Yahoo's custom equity screener. Sector, industry, beta,
    /// country, and actively-trading status stay unset: Yahoo's screener
    /// response carries none of them as a result column. A country must be a
    /// supported region code; `actively_trading`, `is_etf` and `is_fund` have
    /// no Yahoo filter, so setting one falls through to the next provider.
    async fn fetch_screener(
        &self,
        filters: &finance_query_base::models::discovery::reference::ScreenCriteria,
    ) -> Result<finance_query_base::models::discovery::reference::ScreenResults> {
        use crate::adapters::yahoo::discovery::screeners::{WireQuery, fetch_wire_page};
        use finance_query_base::models::discovery::screeners::EquityField;

        let region = filters
            .get_country()
            .map(|country| {
                country
                    .parse::<finance_query_types::constants::Region>()
                    .map(String::from)
                    .map_err(|_| self.not_supported(Operation::Screener))
            })
            .transpose()?;
        if filters.get_actively_trading().is_some()
            || filters.get_is_etf().is_some()
            || filters.get_is_fund().is_some()
        {
            return Err(self.not_supported(Operation::Screener));
        }

        let strings = [
            (
                "sector",
                filters
                    .get_sector()
                    .map(|sector| sector.display_name().to_string()),
            ),
            ("industry", filters.get_industry().map(String::from)),
            ("exchange", filters.get_exchange().map(String::from)),
            ("region", region),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key, value)));
        let ranges = [
            (
                EquityField::MarketCap,
                filters.get_market_cap_min(),
                filters.get_market_cap_max(),
            ),
            (
                EquityField::Price,
                filters.get_price_min(),
                filters.get_price_max(),
            ),
            (
                EquityField::Beta,
                filters.get_beta_min(),
                filters.get_beta_max(),
            ),
            (EquityField::Volume, filters.get_volume_min(), None),
        ];
        let query = WireQuery::equity(strings, ranges, filters.get_limit())?;
        let page = fetch_wire_page(&*self.client().await?, &query).await?;
        Ok(init!(
            finance_query_base::models::discovery::reference::ScreenResults {
                total: page.total,
                offset: page.offset,
                rows: screener_quotes_to_screener_matches(
                    page.rows
                        .into_iter()
                        .map(|row| row.quote().clone())
                        .collect()
                ),
            }
        ))
    }
}

fn search_quotes_to_symbol_matches(
    quotes: finance_query_base::models::discovery::search::SearchQuotes,
) -> Vec<finance_query_base::models::discovery::reference::SymbolMatch> {
    quotes
        .into_iter()
        .map(|q| {
            init!(
                finance_query_base::models::discovery::reference::SymbolMatch {
                    symbol: q.symbol,
                    id: None,
                    name: q.short_name.or(q.long_name),
                    exchange: q.exchange,
                    asset_type: q.quote_type.map(|t| t.to_string()),
                    currency: None,
                    active: None,
                    market_cap_rank: None,
                    thumbnail: q.logo_url.clone(),
                    image: q.logo_url,
                    ipo_date: None,
                    delisted_date: None,
                }
            )
        })
        .collect()
}

fn screener_quotes_to_screener_matches(
    quotes: Vec<finance_query_base::models::discovery::screeners::ScreenerQuote>,
) -> Vec<finance_query_base::models::discovery::reference::ScreenMatch> {
    quotes
        .into_iter()
        .map(|q| {
            init!(
                finance_query_base::models::discovery::reference::ScreenMatch {
                    symbol: q.symbol,
                    name: q.short_name.or(q.long_name),
                    price: q.regular_market_price.raw,
                    market_cap: q.market_cap.and_then(|v| v.raw).map(|v| v as f64),
                    sector: None,
                    industry: None,
                    beta: None,
                    volume: q.regular_market_volume.and_then(|v| v.raw),
                    exchange: q.exchange,
                    country: None,
                    is_etf: Some(q.quote_type == finance_query_base::models::quote::QuoteType::Etf),
                    is_actively_trading: None,
                    is_fund: Some(
                        q.quote_type == finance_query_base::models::quote::QuoteType::MutualFund
                    ),
                }
            )
        })
        .collect()
}

#[async_trait::async_trait]
impl CalendarProvider for YahooProvider {
    /// Yahoo serves live exchange open/closed status only. Other kinds fall
    /// through to the next routed provider. The range is ignored: this is
    /// a snapshot, not a dated event.
    async fn fetch_market_calendar(
        &self,
        kind: finance_query_base::models::calendar::market::CalendarKind,
        _range: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
    ) -> Result<Vec<finance_query_base::models::calendar::market::MarketCalendarEntry>> {
        if kind != finance_query_base::models::calendar::market::CalendarKind::MarketStatus {
            return Err(self.not_supported(Operation::from_calendar(kind)));
        }
        let hours =
            crate::adapters::yahoo::market::hours::fetch(&*self.client().await?, None).await?;
        Ok(market_times_to_calendar_entries(hours.markets))
    }
}

/// `HH:MM` at the market's own UTC offset, the form other providers use for holiday hours.
fn wall_clock(instant: Option<i64>, gmt_offset: Option<i32>) -> Option<String> {
    let local = chrono::DateTime::from_timestamp(instant? + i64::from(gmt_offset?), 0)?;
    Some(local.format("%H:%M").to_string())
}

fn market_times_to_calendar_entries(
    markets: Vec<finance_query_base::models::market::hours::MarketTime>,
) -> Vec<finance_query_base::models::calendar::market::MarketCalendarEntry> {
    markets
        .into_iter()
        .map(|m| {
            finance_query_base::models::calendar::market::MarketCalendarEntry::new(
                None,
                None,
                init!(
                    <finance_query_base::models::calendar::market::CalendarDetail>::MarketHoliday {
                        name: Some(m.name),
                        exchange: None,
                        status: None,
                        market_state: Some(m.status),
                        open: wall_clock(m.open, m.gmt_offset),
                        close: wall_clock(m.close, m.gmt_offset),
                    }
                ),
            )
        })
        .collect()
}

#[async_trait::async_trait]
impl OptionsProvider for YahooProvider {
    async fn fetch_options(
        &self,
        symbol: &str,
        date: Option<chrono::NaiveDate>,
    ) -> Result<finance_query_base::models::options::Options> {
        crate::adapters::yahoo::options::fetch(
            &*self.client().await?,
            symbol,
            date.map(midnight_epoch),
        )
        .await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for YahooProvider {
    fn accepts_endpoint(&self) -> bool {
        true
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
    fn as_market(&self) -> Option<&dyn MarketProvider> {
        Some(self)
    }
    fn as_indices(&self) -> Option<&dyn IndicesProvider> {
        Some(self)
    }
    fn as_commodities(&self) -> Option<&dyn CommoditiesProvider> {
        Some(self)
    }
    fn as_discovery(&self) -> Option<&dyn DiscoveryProvider> {
        Some(self)
    }
    fn as_calendar(&self) -> Option<&dyn CalendarProvider> {
        Some(self)
    }
    fn as_futures(&self) -> Option<&dyn FuturesProvider> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_live_sector_pe() {
        let provider = YahooProvider::unauthenticated();
        let pes = provider.fetch_sector_pe().await.unwrap();
        assert!(!pes.is_empty());
        assert!(pes.iter().any(|p| p.pe.is_some_and(|pe| pe > 0.0)));
    }

    fn fixture_asset_profile() -> finance_query_base::models::corporate::AssetProfile {
        serde_json::from_value(serde_json::json!({
            "website": "https://www.apple.com",
            "fullTimeEmployees": 164_000,
            "longBusinessSummary": "Apple Inc. designs, manufactures, and markets smartphones."
        }))
        .unwrap()
    }

    fn fixture_details_price() -> finance_query_base::models::quote::price::Price {
        serde_json::from_value(serde_json::json!({
            "shortName": "Apple Inc.",
            "exchangeName": "NMS",
            "quoteType": "EQUITY",
            "marketCap": {"raw": 3_500_000_000_000i64, "fmt": "3.5T"}
        }))
        .unwrap()
    }

    fn fixture_key_stats() -> finance_query_base::models::quote::DefaultKeyStatistics {
        serde_json::from_value(serde_json::json!({
            "sharesOutstanding": {"raw": 15_000_000_000i64, "fmt": "15B"}
        }))
        .unwrap()
    }

    #[test]
    fn symbol_details_maps_yahoo_fields_and_leaves_edgar_fields_unset() {
        let details = profile_and_price_to_symbol_details(
            "AAPL",
            Some(fixture_asset_profile()),
            Some(fixture_details_price()),
            Some(fixture_key_stats()),
        );
        assert_eq!(details.symbol, "AAPL");
        assert_eq!(details.name.as_deref(), Some("Apple Inc."));
        assert_eq!(details.exchange.as_deref(), Some("NMS"));
        assert_eq!(details.asset_type.as_deref(), Some("EQUITY"));
        assert_eq!(
            details.homepage_url.as_deref(),
            Some("https://www.apple.com")
        );
        assert_eq!(details.employees, Some(164_000));
        assert_eq!(details.market_cap, Some(3_500_000_000_000.0));
        assert_eq!(details.shares_outstanding, Some(15_000_000_000));
        assert_eq!(details.cik, None);
        assert_eq!(details.sic_code, None);
        assert_eq!(details.list_date, None);
    }

    #[test]
    fn symbol_details_counts_shares_across_every_class() {
        let key_stats = serde_json::from_value(serde_json::json!({
            "sharesOutstanding": {"raw": 5_888_000_000i64},
            "impliedSharesOutstanding": {"raw": 12_294_000_000i64}
        }))
        .unwrap();

        let details = profile_and_price_to_symbol_details("GOOGL", None, None, Some(key_stats));

        assert_eq!(details.shares_outstanding, Some(12_294_000_000));
    }

    #[test]
    fn screener_rows_map_to_mover_quotes() {
        let results: finance_query_base::models::discovery::screeners::ScreenerResults =
            serde_json::from_value(serde_json::json!({
                "quotes": [{
                    "symbol": "NVDA",
                    "shortName": "NVIDIA Corporation",
                    "quoteType": "EQUITY",
                    "exchange": "NMS",
                    "regularMarketPrice": {"raw": 1234.5, "fmt": "1,234.50"},
                    "regularMarketChange": {"raw": 56.7, "fmt": "56.70"},
                    "regularMarketChangePercent": {"raw": 4.81, "fmt": "4.81%"}
                }],
                "type": "day-gainers",
                "description": "Day gainers"
            }))
            .unwrap();
        let movers = screener_quotes_to_movers(results);
        assert_eq!(movers.len(), 1);
        assert_eq!(movers[0].symbol, "NVDA");
        assert_eq!(movers[0].name.as_deref(), Some("NVIDIA Corporation"));
        assert_eq!(movers[0].price, Some(1234.5));
        assert_eq!(movers[0].change, Some(56.7));
        assert_eq!(movers[0].change_percent, Some(4.81));
    }

    fn fixture_price() -> finance_query_base::models::quote::price::Price {
        serde_json::from_value(serde_json::json!({
            "shortName": "S&P 500",
            "regularMarketPrice": {"raw": 5678.9, "fmt": "5,678.90"},
            "regularMarketChange": {"raw": 12.3, "fmt": "12.30"},
            "regularMarketChangePercent": {"raw": 0.22, "fmt": "0.22%"},
            "regularMarketTime": 1_700_000_000
        }))
        .unwrap()
    }

    #[test]
    fn price_maps_to_index_quote() {
        let quote = price_to_index_quote("^GSPC", Some(&fixture_price()));
        assert_eq!(quote.symbol, "^GSPC");
        assert_eq!(quote.name.as_deref(), Some("S&P 500"));
        assert_eq!(quote.price, Some(5678.9));
        assert_eq!(quote.change, Some(12.3));
        assert_eq!(quote.change_percent, Some(0.22));
        assert_eq!(quote.timestamp, Some(1_700_000_000));
    }

    #[test]
    fn price_maps_to_commodity_quote() {
        let quote = price_to_commodity_quote("GC=F", Some(&fixture_price()));
        assert_eq!(quote.symbol, "GC=F");
        assert_eq!(quote.name.as_deref(), Some("S&P 500"));
        assert_eq!(quote.unit, None);
        assert_eq!(quote.price, Some(5678.9));
        assert_eq!(quote.change, Some(12.3));
        assert_eq!(quote.change_percent, Some(0.22));
    }

    #[test]
    fn search_quotes_map_to_symbol_matches() {
        let quotes: finance_query_base::models::discovery::search::SearchQuotes =
            serde_json::from_value(serde_json::json!([{
                "symbol": "AAPL",
                "shortName": "Apple Inc.",
                "quoteType": "EQUITY",
                "exchange": "NMS",
                "logoUrl": "https://logo.example/aapl.png"
            }]))
            .unwrap();
        let matches = search_quotes_to_symbol_matches(quotes);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].symbol, "AAPL");
        assert_eq!(matches[0].name.as_deref(), Some("Apple Inc."));
        assert_eq!(matches[0].exchange.as_deref(), Some("NMS"));
        assert_eq!(matches[0].asset_type.as_deref(), Some("EQUITY"));
        assert_eq!(
            matches[0].thumbnail.as_deref(),
            Some("https://logo.example/aapl.png")
        );
    }

    #[test]
    fn screener_quotes_map_to_screener_matches() {
        let quotes: Vec<finance_query_base::models::discovery::screeners::ScreenerQuote> =
            serde_json::from_value(serde_json::json!([{
                "symbol": "NVDA",
                "shortName": "NVIDIA Corporation",
                "quoteType": "EQUITY",
                "exchange": "NMS",
                "regularMarketPrice": {"raw": 1234.5, "fmt": "1,234.50"},
                "regularMarketChange": {"raw": 56.7, "fmt": "56.70"},
                "regularMarketChangePercent": {"raw": 4.81, "fmt": "4.81%"},
                "marketCap": {"raw": 3_000_000_000_000_i64, "fmt": "3.00T"},
                "regularMarketVolume": {"raw": 45_000_000, "fmt": "45M"}
            }]))
            .unwrap();
        let matches = screener_quotes_to_screener_matches(quotes);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].symbol, "NVDA");
        assert_eq!(matches[0].name.as_deref(), Some("NVIDIA Corporation"));
        assert_eq!(matches[0].price, Some(1234.5));
        assert_eq!(matches[0].market_cap, Some(3_000_000_000_000.0));
        assert_eq!(matches[0].volume, Some(45_000_000.0));
        assert_eq!(matches[0].exchange.as_deref(), Some("NMS"));
        assert_eq!(matches[0].is_etf, Some(false));
    }

    #[test]
    fn market_times_map_to_calendar_entries() {
        let markets = vec![
            serde_json::from_value::<finance_query_base::models::market::hours::MarketTime>(
                serde_json::json!({
                    "id": "us",
                    "name": "U.S. markets",
                    "status": "closed",
                    "open": 1_785_715_200,
                    "close": 1_785_738_600,
                    "gmtOffset": 32_400
                }),
            )
            .unwrap(),
        ];
        let entries = market_times_to_calendar_entries(markets);
        assert_eq!(entries.len(), 1);
        let finance_query_base::models::calendar::market::CalendarDetail::MarketHoliday {
            name,
            exchange,
            status,
            market_state,
            open,
            close,
            ..
        } = &entries[0].detail
        else {
            unreachable!()
        };
        assert_eq!(name.as_deref(), Some("U.S. markets"));
        assert_eq!(*exchange, None);
        assert_eq!(*status, None);
        assert_eq!(
            *market_state,
            Some(finance_query_base::models::quote::MarketState::Closed)
        );
        assert_eq!(open.as_deref(), Some("09:00"));
        assert_eq!(close.as_deref(), Some("15:30"));
    }

    #[test]
    fn sector_data_maps_to_sector_performance() {
        let data: finance_query_base::models::market::sectors::SectorData =
            serde_json::from_value(serde_json::json!({
                "name": "Technology",
                "key": "technology",
                "performance": {
                    "dayChangePercent": {"raw": 1.23, "fmt": "1.23%"}
                },
                "topCompanies": [],
                "topEtfs": [],
                "topMutualFunds": [],
                "industries": [],
                "researchReports": []
            }))
            .unwrap();
        let performance = sector_data_to_performance(data);
        assert_eq!(performance.sector, "Technology");
        assert_eq!(performance.exchange, None);
        assert_eq!(performance.change_percent, Some(1.23));
    }

    fn quote_with_pe(
        pe: Option<f64>,
    ) -> finance_query_base::models::discovery::screeners::ScreenerQuote {
        serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "quoteType": "EQUITY",
            "exchange": "NMS",
            "regularMarketPrice": {"raw": 200.0, "fmt": "200.00"},
            "regularMarketChange": {"raw": 1.0, "fmt": "1.00"},
            "regularMarketChangePercent": {"raw": 0.5, "fmt": "0.50%"},
            "trailingPE": pe.map(|v| serde_json::json!({"raw": v, "fmt": v.to_string()})),
        }))
        .unwrap()
    }

    #[test]
    fn median_trailing_pe_of_an_odd_sample_is_the_middle_value() {
        let quotes = [10.0, 20.0, 30.0].map(|pe| quote_with_pe(Some(pe)));
        assert_eq!(median_trailing_pe(&quotes), Some(20.0));
    }

    #[test]
    fn median_trailing_pe_of_an_even_sample_averages_the_middle_two() {
        let quotes = [10.0, 20.0, 30.0, 40.0].map(|pe| quote_with_pe(Some(pe)));
        assert_eq!(median_trailing_pe(&quotes), Some(25.0));
    }

    #[test]
    fn median_trailing_pe_excludes_negative_and_missing_values() {
        let quotes = [
            quote_with_pe(Some(15.0)),
            quote_with_pe(Some(-5.0)),
            quote_with_pe(None),
            quote_with_pe(Some(25.0)),
        ];
        assert_eq!(median_trailing_pe(&quotes), Some(20.0));
    }

    #[test]
    fn median_trailing_pe_of_no_valid_samples_is_none() {
        let quotes = [quote_with_pe(Some(-5.0)), quote_with_pe(None)];
        assert_eq!(median_trailing_pe(&quotes), None);
    }

    #[test]
    fn recommendation_trend_maps_current_period_to_rating_consensus() {
        let trend: finance_query_base::models::corporate::RecommendationTrend =
            serde_json::from_value(serde_json::json!({
                "trend": [
                    {"period": "0m", "strongBuy": 5, "buy": 10, "hold": 3, "sell": 1, "strongSell": 0},
                    {"period": "-1m", "strongBuy": 4, "buy": 9, "hold": 4, "sell": 1, "strongSell": 0}
                ]
            }))
            .unwrap();
        let consensus = recommendation_trend_to_rating_consensus("AAPL", Some(trend));
        assert_eq!(consensus.symbol.as_deref(), Some("AAPL"));
        assert_eq!(consensus.strong_buy, Some(5));
        assert_eq!(consensus.buy, Some(10));
        assert_eq!(consensus.hold, Some(3));
        assert_eq!(consensus.sell, Some(1));
        assert_eq!(consensus.strong_sell, Some(0));
        assert_eq!(consensus.consensus, None);
    }

    #[test]
    fn profile_and_price_map_to_company_profile() {
        let profile: finance_query_base::models::corporate::AssetProfile =
            serde_json::from_value(serde_json::json!({
                "country": "United States",
                "sector": "Technology",
                "industry": "Consumer Electronics",
                "longBusinessSummary": "Designs and sells consumer electronics."
            }))
            .unwrap();
        let price: finance_query_base::models::quote::price::Price =
            serde_json::from_value(serde_json::json!({
                "shortName": "Apple Inc.",
                "quoteType": "EQUITY",
                "exchangeName": "NMS",
                "currency": "USD",
                "marketCap": {"raw": 3_000_000_000_000_i64, "fmt": "3.00T"}
            }))
            .unwrap();
        let company = profile_and_price_to_company_profile("AAPL", Some(profile), Some(price));
        assert_eq!(company.symbol.as_deref(), Some("AAPL"));
        assert_eq!(company.name.as_deref(), Some("Apple Inc."));
        assert_eq!(
            company.description.as_deref(),
            Some("Designs and sells consumer electronics.")
        );
        assert_eq!(company.asset_type.as_deref(), Some("EQUITY"));
        assert_eq!(company.exchange.as_deref(), Some("NMS"));
        assert_eq!(company.currency.as_deref(), Some("USD"));
        assert_eq!(company.country.as_deref(), Some("United States"));
        assert_eq!(company.sector.as_deref(), Some("Technology"));
        assert_eq!(company.industry.as_deref(), Some("Consumer Electronics"));
        assert_eq!(company.market_cap, Some(3_000_000_000_000.0));
    }

    #[test]
    fn financial_data_maps_to_price_target_consensus() {
        let data: finance_query_base::models::quote::FinancialData =
            serde_json::from_value(serde_json::json!({
                "targetHighPrice": {"raw": 250.0, "fmt": "250.00"},
                "targetLowPrice": {"raw": 180.0, "fmt": "180.00"},
                "targetMeanPrice": {"raw": 215.0, "fmt": "215.00"},
                "targetMedianPrice": {"raw": 210.0, "fmt": "210.00"}
            }))
            .unwrap();
        let consensus = financial_data_to_price_target_consensus("AAPL", Some(data));
        assert_eq!(consensus.symbol.as_deref(), Some("AAPL"));
        assert_eq!(consensus.target_high, Some(250.0));
        assert_eq!(consensus.target_low, Some(180.0));
        assert_eq!(consensus.target_consensus, Some(215.0));
        assert_eq!(consensus.target_median, Some(210.0));
    }

    #[test]
    fn upgrade_downgrade_history_maps_to_grading_actions() {
        let history: finance_query_base::models::quote::UpgradeDowngradeHistory =
            serde_json::from_value(serde_json::json!({
                "history": [{
                    "epochGradeDate": 1_700_000_000,
                    "firm": "Morgan Stanley",
                    "fromGrade": "Hold",
                    "toGrade": "Buy",
                    "action": "up"
                }]
            }))
            .unwrap();
        let actions = upgrade_downgrade_history_to_grading_actions("AAPL", Some(history));
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].symbol.as_deref(), Some("AAPL"));
        assert_eq!(
            actions[0].date,
            chrono::NaiveDate::from_ymd_opt(2023, 11, 14)
        );
        assert_eq!(
            actions[0].grading_company.as_deref(),
            Some("Morgan Stanley")
        );
        assert_eq!(actions[0].previous_grade.as_deref(), Some("Hold"));
        assert_eq!(actions[0].new_grade.as_deref(), Some("Buy"));
    }

    #[test]
    fn earnings_history_maps_to_surprises() {
        let history: finance_query_base::models::quote::EarningsHistory =
            serde_json::from_value(serde_json::json!({
                "history": [{
                    "quarter": {"raw": 1_700_000_000, "fmt": "3Q2023"},
                    "epsActual": {"raw": 1.5, "fmt": "1.50"},
                    "epsEstimate": {"raw": 1.4, "fmt": "1.40"},
                    "epsDifference": {"raw": 0.1, "fmt": "0.10"},
                    "surprisePercent": {"raw": 6.34, "fmt": "6.34%"}
                }]
            }))
            .unwrap();
        let surprises = earnings_history_to_surprises("AAPL", Some(history));
        assert_eq!(surprises.len(), 1);
        assert_eq!(surprises[0].symbol.as_deref(), Some("AAPL"));
        assert_eq!(
            surprises[0].period_end,
            chrono::NaiveDate::from_ymd_opt(2023, 11, 14)
        );
        assert_eq!(surprises[0].report_date, None);
        assert_eq!(surprises[0].actual_eps, Some(1.5));
        assert_eq!(surprises[0].estimated_eps, Some(1.4));
        assert_eq!(surprises[0].surprise, Some(0.1));
        assert!((surprises[0].surprise_percent.unwrap() - 6.34).abs() < 1e-9);
    }

    #[test]
    fn earnings_surprises_come_newest_first() {
        let history: finance_query_base::models::quote::EarningsHistory =
            serde_json::from_value(serde_json::json!({
                "history": [
                    {"quarter": {"raw": 1_690_000_000, "fmt": "2Q2023"}},
                    {"quarter": {"raw": 1_700_000_000, "fmt": "3Q2023"}}
                ]
            }))
            .unwrap();
        let surprises = earnings_history_to_surprises("AAPL", Some(history));
        assert!(surprises[0].period_end > surprises[1].period_end);
    }

    #[test]
    fn fund_modules_map_to_etf_profile() {
        let price = fixture_price();
        let summary_detail: finance_query_base::models::quote::SummaryDetail =
            serde_json::from_value(serde_json::json!({
                "dividendYield": {"raw": 0.0058, "fmt": "0.58%"}
            }))
            .unwrap();
        let fund_profile: finance_query_base::models::quote::FundProfile =
            serde_json::from_value(serde_json::json!({
                "legalType": "Exchange Traded Fund",
                "feesExpensesInvestment": {
                    "annualReportExpenseRatio": {"raw": 0.002, "fmt": "0.20%"},
                    "annualHoldingsTurnover": {"raw": 0.07, "fmt": "7.00%"},
                    "totalNetAssets": {"raw": 300_000.0, "fmt": "300,000"}
                }
            }))
            .unwrap();
        let top_holdings: finance_query_base::models::quote::TopHoldings =
            serde_json::from_value(serde_json::json!({
                "holdings": [{
                    "symbol": "MSFT",
                    "holdingName": "Microsoft Corp",
                    "holdingPercent": {"raw": 8.1, "fmt": "8.10%"}
                }],
                "sectorWeightings": {
                    "technology": {"raw": 0.45, "fmt": "45.00%"},
                    "healthcare": {"raw": 0.12, "fmt": "12.00%"}
                }
            }))
            .unwrap();
        let profile = fund_modules_to_etf_profile(
            "QQQ",
            Some(price),
            Some(summary_detail),
            Some(fund_profile),
            Some(top_holdings),
        )
        .unwrap();
        assert_eq!(profile.symbol.as_deref(), Some("QQQ"));
        assert_eq!(profile.name.as_deref(), Some("S&P 500"));
        assert_eq!(profile.asset_type.as_deref(), Some("Exchange Traded Fund"));
        assert_eq!(profile.net_assets, Some(300_000_000_000.0));
        assert_eq!(profile.net_expense_ratio, Some(0.002));
        assert_eq!(profile.portfolio_turnover, Some(0.07));
        assert_eq!(profile.dividend_yield, Some(0.0058));
        assert_eq!(profile.inception_date, None);
        assert_eq!(profile.holdings.len(), 1);
        assert_eq!(profile.holdings[0].symbol.as_deref(), Some("MSFT"));
        assert!((profile.holdings[0].weight.unwrap() - 0.081).abs() < 1e-12);
        assert_eq!(profile.sector_weightings.len(), 2);
        assert!(
            profile
                .sector_weightings
                .iter()
                .any(|s| s.sector.as_deref() == Some("Technology") && s.weight == Some(0.45))
        );
    }

    #[test]
    fn sector_pe_skips_a_failed_sector_only_when_a_retry_cannot_help() {
        use finance_query_base::error::FinanceError;

        let failed = || {
            Err(FinanceError::provider_error(
                finance_query_base::Provider::Yahoo,
                "bad sector",
            ))
        };
        assert!(collect_sector_pe(vec![failed(), failed()]).is_err());
        assert!(
            collect_sector_pe(vec![failed(), Ok(None)])
                .unwrap()
                .is_empty()
        );

        let throttled = collect_sector_pe(vec![Err(FinanceError::rate_limited(None)), Ok(None)]);
        assert!(
            matches!(throttled, Err(FinanceError::RateLimited { .. })),
            "{throttled:?}"
        );
    }

    #[test]
    fn a_symbol_without_fund_modules_is_not_a_fund() {
        let err = fund_modules_to_etf_profile("AAPL", None, None, None, None).unwrap_err();
        assert!(err.is_not_found(), "{err}");
    }

    #[test]
    fn price_and_summary_map_to_futures_quote() {
        let price: finance_query_base::models::quote::price::Price =
            serde_json::from_value(serde_json::json!({
                "shortName": "E-mini S&P 500 Dec 26",
                "exchangeName": "CME",
                "regularMarketPrice": {"raw": 5678.9, "fmt": "5,678.90"},
                "regularMarketChange": {"raw": 12.3, "fmt": "12.30"},
                "regularMarketChangePercent": {"raw": 0.22, "fmt": "0.22%"},
                "regularMarketVolume": {"raw": 150_000, "fmt": "150,000"},
                "regularMarketTime": 1_700_000_000
            }))
            .unwrap();
        let summary_detail: finance_query_base::models::quote::SummaryDetail =
            serde_json::from_value(serde_json::json!({
                "openInterest": {"raw": 42_000, "fmt": "42,000"}
            }))
            .unwrap();
        let quote = price_and_summary_to_futures_quote("ESZ26", Some(price), Some(summary_detail));
        assert_eq!(quote.symbol, "ESZ26");
        assert_eq!(quote.name.as_deref(), Some("E-mini S&P 500 Dec 26"));
        assert_eq!(quote.exchange.as_deref(), Some("CME"));
        assert_eq!(quote.underlying, None);
        assert_eq!(quote.expiration_date, None);
        assert_eq!(quote.price, Some(5678.9));
        assert_eq!(quote.change, Some(12.3));
        assert_eq!(quote.change_percent, Some(0.22));
        assert_eq!(quote.open_interest, Some(42_000.0));
        assert_eq!(quote.volume, Some(150_000.0));
        assert_eq!(quote.timestamp, Some(1_700_000_000));
    }
}
