//! Market-wide root query fields: trending, indices, sector/industry data,
//! market summary, Fear & Greed, general news, and RSS/Atom feeds.

use async_graphql::{Context, Object, Result};

use super::{extract_batch_errors, resolve_gql_lang};
use crate::AppState;
use crate::graphql::error::{bad_request, exec_gql, from_gql_json, optional_region, to_gql_error};
use crate::graphql::pagination::{self, Page};
use crate::graphql::types::{
    enums::{GqlIndicesRegion, GqlValueFormat},
    feeds::GqlFeedEntry,
    industry::GqlIndustryData,
    market::{GqlFearAndGreed, GqlMarketSummaryQuote, GqlTrendingQuote},
    news::GqlNews,
    quote::{GqlIndicesBatch, GqlQuote},
    sector::GqlSectorData,
};
use crate::limits::{MaxBatch, SYMBOL_COMPLEXITY};
use crate::services::feeds::DEFAULT_FEED_SOURCES;

#[derive(Default)]
pub(super) struct RootMarketQuery;

#[Object]
impl RootMarketQuery {
    /// List currently trending tickers.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn trending(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Region code for localization (e.g. \"US\", \"JP\", \"GB\")")]
        region: Option<String>,
        #[graphql(default)] format: GqlValueFormat,
    ) -> Result<Vec<GqlTrendingQuote>> {
        let state = ctx.data::<AppState>()?;
        let region = optional_region(region.as_deref())?;
        let json = crate::services::market::get_trending(&state.cache, region)
            .await
            .map_err(to_gql_error)?;
        let json = finance_query::ValueFormat::from(format).transform(json);
        from_gql_json(json)
    }

    /// Current Fear & Greed Index from alternative.me.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn fear_and_greed(&self, ctx: &Context<'_>) -> Result<GqlFearAndGreed> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::market::get_fear_and_greed(&state.cache)).await
    }

    /// Market summary: major indices, currencies, and commodities.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn market_summary(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Region code for localization (e.g. \"US\", \"JP\", \"GB\")")]
        region: Option<String>,
        #[graphql(default)] format: GqlValueFormat,
        #[graphql(desc = "Target language for translated text fields (BCP 47)")] lang: Option<
            String,
        >,
    ) -> Result<Vec<GqlMarketSummaryQuote>> {
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        let region = optional_region(region.as_deref())?;
        let json =
            crate::services::market::get_market_summary(&state.cache, region, lang.as_deref())
                .await
                .map_err(to_gql_error)?;
        let json = finance_query::ValueFormat::from(format).transform(json);
        from_gql_json(json)
    }

    /// General market news.
    #[allow(clippy::too_many_arguments)]
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn news(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = 10, desc = "Overall cap on articles fetched")] count: u32,
        #[graphql(desc = "Target language for translated text fields (BCP 47)")] lang: Option<
            String,
        >,
        #[graphql(
            desc = "Max entries per page; omitted = every fetched article (up to `count`) in one page"
        )]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlNews>> {
        if count == 0 {
            return Err(bad_request("`count` must be at least 1"));
        }
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        let json =
            crate::services::news::get_general_news(&state.cache, count as usize, lang.as_deref())
                .await
                .map_err(to_gql_error)?;
        let entries: Vec<GqlNews> = from_gql_json(json)?;
        pagination::paginate(&entries, first, after).await
    }

    /// RSS/Atom feed entries aggregated from one or more named financial
    /// publishers (see `finance_query::feeds::FeedSource` for the full list).
    #[graphql(
        complexity = "sources.as_ref().map_or(DEFAULT_FEED_SOURCES, Vec::len) * SYMBOL_COMPLEXITY + child_complexity"
    )]
    async fn feeds(
        &self,
        ctx: &Context<'_>,
        #[graphql(
            desc = "Source slugs, e.g. [\"bloomberg\", \"marketwatch\"] (default: federal-reserve, sec, marketwatch, bloomberg)",
            validator(custom = "MaxBatch")
        )]
        sources: Option<Vec<String>>,
        #[graphql(desc = "SEC form type for the sec-filings source (default: \"10-K\")")]
        form_type: Option<String>,
        #[graphql(desc = "Max entries to return; omitted = every matching entry in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlFeedEntry>> {
        let state = ctx.data::<AppState>()?;
        let parsed =
            crate::services::feeds::parse_sources(sources.as_deref(), form_type.as_deref())
                .map_err(async_graphql::Error::new)?;
        let json = crate::services::feeds::get_feeds(&state.cache, &parsed)
            .await
            .map_err(to_gql_error)?;
        let entries: Vec<GqlFeedEntry> = from_gql_json(json)?;
        pagination::paginate(&entries, first, after).await
    }

    /// World market indices, optionally filtered by region.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn indices(
        &self,
        ctx: &Context<'_>,
        region: Option<GqlIndicesRegion>,
        #[graphql(default)] format: GqlValueFormat,
    ) -> Result<GqlIndicesBatch> {
        let state = ctx.data::<AppState>()?;
        let lib_region = region.map(|r| r.into());
        let json = crate::services::market::get_indices(&state.cache, lib_region)
            .await
            .map_err(to_gql_error)?;

        let errors = extract_batch_errors(&json, &[]);
        // BatchQuotesResponse has a "quotes" field that is an object keyed by symbol.
        // Flatten it to a Vec<GqlQuote>.
        let quotes_map = json
            .get("quotes")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();

        let lib_format = finance_query::ValueFormat::from(format);
        let mut result = Vec::with_capacity(quotes_map.len());
        for (_, v) in quotes_map {
            let v = lib_format.transform(v);
            let q: GqlQuote = from_gql_json(v)?;
            result.push(q);
        }
        Ok(GqlIndicesBatch {
            quotes: result,
            errors,
        })
    }

    /// Fetch sector-level market data.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn sector(
        &self,
        ctx: &Context<'_>,
        sector: String,
        #[graphql(default)] format: GqlValueFormat,
        #[graphql(desc = "Target language for translated text fields (BCP 47)")] lang: Option<
            String,
        >,
    ) -> Result<GqlSectorData> {
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        let st: finance_query::Sector = sector.parse().map_err(|_| {
            bad_request(format!(
                "Invalid sector: '{sector}'. Valid types: {}",
                finance_query::Sector::valid_types()
            ))
        })?;
        let json = crate::services::market::get_sector(&state.cache, st, &sector, lang.as_deref())
            .await
            .map_err(to_gql_error)?;
        let json = finance_query::ValueFormat::from(format).transform(json);
        from_gql_json(json)
    }

    /// Fetch industry-level market data.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn industry(
        &self,
        ctx: &Context<'_>,
        industry: String,
        #[graphql(default)] format: GqlValueFormat,
        #[graphql(desc = "Target language for translated text fields (BCP 47)")] lang: Option<
            String,
        >,
    ) -> Result<GqlIndustryData> {
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        let parsed: finance_query::Industry = industry
            .parse()
            .map_err(|_| bad_request(format!("Invalid industry: '{industry}'")))?;
        let json = crate::services::market::get_industry(&state.cache, parsed, lang.as_deref())
            .await
            .map_err(to_gql_error)?;
        let json = finance_query::ValueFormat::from(format).transform(json);
        from_gql_json(json)
    }
}
