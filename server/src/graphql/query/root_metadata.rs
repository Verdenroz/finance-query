//! Misc market-metadata root query fields: crypto, EDGAR lookups, market
//! hours/quote-type/currencies/exchanges, calendar, and FRED/Treasury data.

use async_graphql::{Context, Object, Result};

use super::{
    exec_labelled_gql, exec_symbol_gql, extract_batch_errors, relabel_items_by_input,
    require_symbol, require_symbols,
};
use crate::AppState;
use crate::graphql::error::{
    bad_request, exec_gql, from_gql_json, optional_date, optional_region, security_types,
    to_gql_error,
};
use crate::graphql::pagination::{self, Page};
use crate::graphql::types::{
    auctions::{GqlTreasuryAuction, GqlUpcomingAuction},
    calendar::{GqlCalendarBatch, GqlCalendarEconomicError, GqlCalendarEvent},
    crypto::{
        GqlCoinQuote, GqlGlobalCryptoStats, GqlProtocolTvl, GqlSymbolMatch, GqlTrendingCoin,
        GqlTvlPoint,
    },
    edgar::{GqlEdgarCik, GqlEdgarSearchHit, GqlEdgarSearchResults},
    enums::GqlTimeRange,
    forex::GqlForexQuote,
    fred::{GqlMacroSeries, GqlTreasuryYield},
    keyless::GqlCommitmentsOfTraders,
    metadata::{GqlCurrency, GqlExchange, GqlMarketHours, GqlQuoteTypeData},
    news::GqlNews,
};
use crate::limits::{
    AtMost, MAX_CRYPTO_RESULTS, MAX_FULL_TEXT_QUERY, MAX_TREASURY_AUCTIONS, MaxBatch, MaxChars,
    MaxLength, SYMBOL_COMPLEXITY,
};

#[derive(Default)]
pub(super) struct RootMetadataQuery;

#[Object]
impl RootMetadataQuery {
    /// Top N cryptocurrency quotes by market cap (CoinGecko).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn crypto_coins(
        &self,
        ctx: &Context<'_>,
        #[graphql(default_with = "\"usd\".to_string()", validator(custom = "MaxLength"))]
        vs_currency: String,
        #[graphql(
            default = 50,
            desc = "Coins to fetch by market cap, 1 to 250",
            validator(custom = "AtMost(MAX_CRYPTO_RESULTS)")
        )]
        count: u32,
        #[graphql(
            desc = "Max coins per page; omitted = every fetched coin (up to `count`) in one page"
        )]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlCoinQuote>> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::crypto::get_coins(&state.cache, &vs_currency, count)
            .await
            .map_err(to_gql_error)?;
        let coins: Vec<GqlCoinQuote> = from_gql_json(json)?;
        pagination::paginate(&coins, first, after).await
    }

    /// A single cryptocurrency quote by CoinGecko ID (e.g. "bitcoin").
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn crypto_coin(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] id: String,
        #[graphql(default_with = "\"usd\".to_string()", validator(custom = "MaxLength"))]
        vs_currency: String,
    ) -> Result<GqlCoinQuote> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::crypto::get_coin(
            &state.cache,
            &id,
            &vs_currency,
        ))
        .await
    }

    /// A DeFi protocol's current total value locked by DefiLlama slug (e.g.
    /// "aave"), provider-routed (DefiLlama, keyless). Unlike `cryptoCoin { tvl }`
    /// it needs no CoinGecko coin by the same id.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn protocol_tvl(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] id: String,
    ) -> Result<GqlProtocolTvl> {
        crate::graphql::types::crypto::protocol_tvl(ctx, &id).await
    }

    /// A DeFi protocol's TVL history by DefiLlama slug, oldest first.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn protocol_tvl_history(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] id: String,
        #[graphql(desc = "Max points per page; omitted = every fetched point in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlTvlPoint>> {
        crate::graphql::types::crypto::protocol_tvl_history(ctx, &id, first, after).await
    }

    /// Worldwide news mentioning `symbol`, from GDELT DOC 2.0 (keyless).
    ///
    /// Distinct from the Yahoo-sourced `ticker { news }`: GDELT indexes news
    /// across 65 languages, matched on the ticker as an exact phrase.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn gdelt_news(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] symbol: String,
        #[graphql(desc = "Max articles per page; omitted = every article in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlNews>> {
        let symbol = require_symbol(symbol)?;
        let state = ctx.data::<AppState>()?;
        let json = crate::services::keyless::get_gdelt_news(&state.cache, &symbol)
            .await
            .map_err(to_gql_error)?;
        let entries: Vec<GqlNews> = from_gql_json(json)?;
        pagination::paginate(&entries, first, after).await
    }

    /// Weekly CFTC Commitments of Traders positioning for a futures contract
    /// (keyless). Accepts a Yahoo-style continuous futures root (`"GC=F"`,
    /// `"CL=F"`, …) or a raw CFTC contract market code.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn commitments_of_traders(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] symbol: String,
        #[graphql(desc = "First report date to include (YYYY-MM-DD); requires `to`")] from: Option<
            String,
        >,
        #[graphql(
            desc = "Last report date to include (YYYY-MM-DD); requires `from`. Both omitted = the latest 104 weekly reports"
        )]
        to: Option<String>,
    ) -> Result<GqlCommitmentsOfTraders> {
        let symbol = require_symbol(symbol)?;
        let state = ctx.data::<AppState>()?;
        let range = match (
            optional_date("from", from.as_deref())?,
            optional_date("to", to.as_deref())?,
        ) {
            (Some(from), Some(to)) => Some((from, to)),
            (None, None) => None,
            _ => return Err(bad_request("`from` and `to` must be given together")),
        };
        exec_gql(crate::services::keyless::get_commitments_of_traders(
            &state.cache,
            &symbol,
            range,
        ))
        .await
    }

    /// Coins trending on CoinGecko over the last 24h, most trending first.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn crypto_trending(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Max coins per page; omitted = every trending coin in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlTrendingCoin>> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::crypto::get_trending(&state.cache, &state.providers)
            .await
            .map_err(to_gql_error)?;
        let coins: Vec<GqlTrendingCoin> = from_gql_json(json)?;
        pagination::paginate(&coins, first, after).await
    }

    /// Search CoinGecko's coin universe by free-text query.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn crypto_search(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] query: String,
        #[graphql(default = 25, validator(custom = "AtMost(MAX_CRYPTO_RESULTS)"))] limit: u32,
        #[graphql(desc = "Max matches per page; omitted = every match in one page")] first: Option<
            i32,
        >,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlSymbolMatch>> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::crypto::search(&state.cache, &query, limit)
            .await
            .map_err(to_gql_error)?;
        let matches: Vec<GqlSymbolMatch> = from_gql_json(json)?;
        pagination::paginate(&matches, first, after).await
    }

    /// Aggregate global cryptocurrency market statistics (CoinGecko).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn crypto_global(&self, ctx: &Context<'_>) -> Result<GqlGlobalCryptoStats> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::crypto::get_global(
            &state.cache,
            &state.providers,
        ))
        .await
    }

    /// Market-wide crypto news (FMP when `FMP_API_KEY` is set, otherwise GDELT).
    /// Distinct from [`gdelt_news`](Self::gdelt_news)'s per-symbol shape.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn crypto_news(
        &self,
        ctx: &Context<'_>,
        #[graphql(
            default = 20,
            desc = "Overall cap on articles fetched",
            validator(custom = "AtMost(MAX_CRYPTO_RESULTS)")
        )]
        limit: u32,
        #[graphql(
            desc = "Max entries per page; omitted = every fetched article (up to `limit`) in one page"
        )]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlNews>> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::crypto::get_news(&state.cache, &state.providers, limit)
            .await
            .map_err(to_gql_error)?;
        let entries: Vec<GqlNews> = from_gql_json(json)?;
        pagination::paginate(&entries, first, after).await
    }

    /// A currency pair's current exchange rate, provider-routed via
    /// `Providers::forex()`.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn forex(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] from: String,
        #[graphql(validator(custom = "MaxLength"))] to: String,
    ) -> Result<GqlForexQuote> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::forex::get_quote(&state.cache, &state.providers, &from, &to)
            .await
            .map_err(to_gql_error)?;
        from_gql_json(json)
    }

    /// Market-wide forex news (FMP when `FMP_API_KEY` is set, otherwise GDELT).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn forex_news(
        &self,
        ctx: &Context<'_>,
        #[graphql(
            default = 20,
            desc = "Overall cap on articles fetched",
            validator(custom = "AtMost(MAX_CRYPTO_RESULTS)")
        )]
        limit: u32,
        #[graphql(
            desc = "Max entries per page; omitted = every fetched article (up to `limit`) in one page"
        )]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlNews>> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::forex::get_news(&state.cache, &state.providers, limit)
            .await
            .map_err(to_gql_error)?;
        let entries: Vec<GqlNews> = from_gql_json(json)?;
        pagination::paginate(&entries, first, after).await
    }

    /// Resolve a ticker symbol to its SEC CIK number. Requires `EDGAR_EMAIL`.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn edgar_cik(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] symbol: String,
    ) -> Result<GqlEdgarCik> {
        let symbol = require_symbol(symbol)?;
        let state = ctx.data::<AppState>()?;
        exec_symbol_gql(
            &symbol,
            crate::services::edgar::get_cik(&state.cache, &symbol),
        )
        .await
    }

    /// Market open/close hours, optionally for a specific region.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn market_hours(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Region code (e.g. \"US\", \"JP\", \"GB\")")] region: Option<String>,
    ) -> Result<GqlMarketHours> {
        let state = ctx.data::<AppState>()?;
        let region = optional_region(region.as_deref())?;
        exec_gql(crate::services::metadata::get_hours(&state.cache, region)).await
    }

    /// Quote type metadata (exchange, timezone, identifiers) for a symbol.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn quote_type(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] symbol: String,
    ) -> Result<Option<GqlQuoteTypeData>> {
        let symbol = require_symbol(symbol)?;
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::metadata::get_quote_type(
            &state.cache,
            &symbol,
        ))
        .await
    }

    /// Currency pairs available from Yahoo Finance.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn currencies(&self, ctx: &Context<'_>) -> Result<Vec<GqlCurrency>> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::metadata::get_currencies(&state.cache)).await
    }

    /// Supported stock exchanges with their symbol suffixes and data providers.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn exchanges(&self, ctx: &Context<'_>) -> Result<Vec<GqlExchange>> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::metadata::get_exchanges(&state.cache)).await
    }

    /// Upcoming financial events (earnings, dividends, options expirations,
    /// and major economic releases) across multiple symbols, merged and
    /// sorted ascending by timestamp.
    #[graphql(complexity = "symbols.len() * SYMBOL_COMPLEXITY + child_complexity")]
    async fn calendar(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxBatch"))] symbols: Vec<String>,
        #[graphql(default_with = "GqlTimeRange::OneMonth")] range: GqlTimeRange,
    ) -> Result<GqlCalendarBatch> {
        let symbols = require_symbols(symbols)?;
        let state = ctx.data::<AppState>()?;
        let refs: Vec<&str> = symbols.iter().map(|s| s.as_str()).collect();
        let mut json = crate::services::calendar::get_calendar(
            &state.cache,
            refs,
            range.into(),
            range.as_str(),
        )
        .await
        .map_err(to_gql_error)?;
        let errors = extract_batch_errors(&json, &symbols);
        let events = relabel_items_by_input(json["events"].take(), &symbols);
        let events: Vec<finance_query::CalendarEvent> = from_gql_json(events)?;
        let economic_error: Option<finance_query::SymbolError> =
            from_gql_json(json["economicError"].take())?;
        let economic_error = economic_error.map(|e| GqlCalendarEconomicError {
            message: crate::graphql::error::client_symbol_message(&e),
        });
        Ok(GqlCalendarBatch {
            events: events.into_iter().map(GqlCalendarEvent::from).collect(),
            errors,
            economic_error,
        })
    }

    /// A FRED economic data series (e.g. "FEDFUNDS", "CPIAUCSL"). Requires `FRED_API_KEY`.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn fred_series(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] id: String,
        #[graphql(desc = "Vintage date (YYYY-MM-DD): the series as it stood then, \
                          before later revisions. Omitted = latest values.")]
        as_of: Option<String>,
    ) -> Result<GqlMacroSeries> {
        let state = ctx.data::<AppState>()?;
        // The vintage view is provider-routed; the latest-values path is a
        // keyed FRED shortcut, so they are different services rather than one
        // taking a nullable date.
        match optional_date("asOf", as_of.as_deref())? {
            Some(date) => {
                let series = crate::services::fred::get_series_as_of(
                    &state.cache,
                    &state.providers,
                    &id,
                    date,
                );
                exec_labelled_gql("id", &id, series).await
            }
            None => {
                let series = crate::services::fred::get_series(&state.cache, &id);
                exec_labelled_gql("id", &id, series).await
            }
        }
    }

    /// US Treasury yield curve rates for a calendar year, most recent day first (keyless).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn treasury_yields(
        &self,
        ctx: &Context<'_>,
        #[graphql(
            desc = "Calendar year (default: the current New York year, or the previous year until Treasury publishes the current one)"
        )]
        year: Option<i32>,
        #[graphql(desc = "Max rows to return; omitted = every matching row in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlTreasuryYield>> {
        let state = ctx.data::<AppState>()?;
        let year = year
            .map(u32::try_from)
            .transpose()
            .map_err(|_| bad_request("`year` must not be negative"))?;
        let json = crate::services::fred::get_treasury_yields(&state.cache, year)
            .await
            .map_err(to_gql_error)?;
        let rows: Vec<GqlTreasuryYield> = from_gql_json(json)?;
        let newest_first: Vec<GqlTreasuryYield> = rows.into_iter().rev().collect();
        pagination::paginate(&newest_first, first, after).await
    }

    /// US Treasury securities auctions, most recent auction date first
    /// (keyless).
    #[allow(clippy::too_many_arguments)]
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn treasury_auctions(
        &self,
        ctx: &Context<'_>,
        #[graphql(
            desc = "Comma-separated security classes (Bill, Note, Bond, CMB, TIPS, FRN)",
            validator(custom = "MaxLength")
        )]
        security_type: Option<String>,
        #[graphql(
            desc = "Security term filter, e.g. 13-Week",
            validator(custom = "MaxLength")
        )]
        security_term: Option<String>,
        #[graphql(
            desc = "Earliest auction date to include (YYYY-MM-DD)",
            validator(custom = "MaxLength")
        )]
        from: Option<String>,
        #[graphql(
            desc = "Latest auction date to include (YYYY-MM-DD)",
            validator(custom = "MaxLength")
        )]
        to: Option<String>,
        #[graphql(
            desc = "Total auctions fetched from Treasury (1 to 1,000, default 100); `first`/`after` page through them",
            validator(custom = "AtMost(MAX_TREASURY_AUCTIONS)")
        )]
        count: Option<u32>,
        #[graphql(desc = "Max auctions per page; omitted = every fetched auction in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlTreasuryAuction>> {
        let state = ctx.data::<AppState>()?;
        let from = optional_date("from", from.as_deref())?;
        let to = optional_date("to", to.as_deref())?;
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Err(bad_request("`from` must not be after `to`"));
        }
        let mut query = finance_query::TreasuryAuctionQuery::new();
        if let Some(from) = from {
            query = query.from(from);
        }
        if let Some(to) = to {
            query = query.to(to);
        }
        if let Some(security_type) = security_type {
            query = query.security_types(security_types(&security_type)?);
        }
        if let Some(security_term) = security_term {
            query = query.security_term(security_term);
        }
        if let Some(count) = count {
            query = query.limit(count);
        }
        let json =
            crate::services::treasury::get_treasury_auctions(&state.cache, &state.providers, query)
                .await
                .map_err(to_gql_error)?;
        let rows: Vec<GqlTreasuryAuction> = from_gql_json(json)?;
        pagination::paginate(&rows, first, after).await
    }

    /// US Treasury auctions scheduled but not yet held, soonest first
    /// (keyless).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn upcoming_auctions(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Max auctions per page; omitted = every scheduled auction in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlUpcomingAuction>> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::treasury::get_upcoming_auctions(&state.cache, &state.providers)
            .await
            .map_err(to_gql_error)?;
        let rows: Vec<GqlUpcomingAuction> = from_gql_json(json)?;
        pagination::paginate(&rows, first, after).await
    }

    /// SEC EDGAR full-text search.
    #[allow(clippy::too_many_arguments)]
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn edgar_search(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxChars(MAX_FULL_TEXT_QUERY)"))] query: String,
        #[graphql(default, validator(custom = "MaxLength"))] forms: Option<String>,
        #[graphql(default)] start_date: Option<String>,
        #[graphql(default)] end_date: Option<String>,
        #[graphql(desc = "Pagination offset (default: 0)")] from: Option<i32>,
        #[graphql(desc = "Page size (default: 100, max: 100)")] size: Option<i32>,
    ) -> Result<GqlEdgarSearchResults> {
        let state = ctx.data::<AppState>()?;
        let start_date = optional_date("startDate", start_date.as_deref())?;
        let end_date = optional_date("endDate", end_date.as_deref())?;
        if start_date
            .zip(end_date)
            .is_some_and(|(start, end)| start > end)
        {
            return Err(bad_request("`startDate` must not be after `endDate`"));
        }
        let from = from
            .map(usize::try_from)
            .transpose()
            .map_err(|_| bad_request("`from` must not be negative"))?;
        let size = size.unwrap_or(100);
        if !(1..=100).contains(&size) {
            return Err(bad_request("`size` must be between 1 and 100"));
        }
        let json = crate::services::edgar::search_edgar(
            &state.cache,
            &query,
            forms.as_deref().filter(|f| !f.trim().is_empty()),
            start_date,
            end_date,
            from,
            Some(size as usize),
        )
        .await
        .map_err(to_gql_error)?;
        let results: finance_query::FilingSearchResults = from_gql_json(json)?;
        let hits: Vec<GqlEdgarSearchHit> = results
            .hits
            .into_iter()
            .map(|hit| GqlEdgarSearchHit {
                file_date: hit.filed_date.map(|d| d.to_string()),
                form: hit.form,
                adsh: hit.accession_number,
                display_names: hit.company_names,
                ciks: hit.ciks,
            })
            .collect();
        let total_hits = results.total.map(|v| v as i64);
        let effective_from = from.unwrap_or(0);
        let effective_size = hits.len();
        Ok(GqlEdgarSearchResults {
            total_hits,
            hits,
            page_info: Some(crate::graphql::pagination::offset_page_info(
                effective_from,
                effective_size,
                total_hits,
            )),
        })
    }
}
