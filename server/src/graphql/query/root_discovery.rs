//! Discovery root query fields: search, lookup, and screeners.

use async_graphql::{Context, Object, Result};

use super::{exec_symbol_gql, require_symbol, resolve_gql_lang};
use crate::AppState;
use crate::graphql::error::{bad_request, exec_gql, from_gql_json, optional_region, to_gql_error};
use crate::graphql::types::crypto::GqlSymbolMatch as GqlListedSymbol;
use crate::graphql::types::search::GqlSymbolDetails;
use crate::graphql::types::{
    enums::{GqlLookupType, GqlScreener, GqlScreenerQuoteType, GqlValueFormat},
    screener::{
        GqlCustomScreenerInput, GqlCustomScreenerResults, GqlScreenerFields, GqlScreenerResults,
    },
    search::{GqlLookupResults, GqlSearchResults},
};
use crate::limits::{AtMost, MAX_SEARCH_RESULTS, MaxLength, SYMBOL_COMPLEXITY};

#[derive(Default)]
pub(super) struct RootDiscoveryQuery;

#[Object]
impl RootDiscoveryQuery {
    /// Search for quotes, news, and research reports matching a query string.
    #[allow(clippy::too_many_arguments)]
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn search(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] query: String,
        #[graphql(default = 10, validator(custom = "AtMost(MAX_SEARCH_RESULTS)"))] quotes: u32,
        #[graphql(default = 0, validator(custom = "AtMost(MAX_SEARCH_RESULTS)"))] news: u32,
        #[graphql(default)] fuzzy: bool,
        #[graphql(default = true)] logo: bool,
        #[graphql(default)] research: bool,
        #[graphql(default)] cultural: bool,
        #[graphql(desc = "Region code for localization (e.g. \"US\", \"JP\", \"GB\")")]
        region: Option<String>,
        #[graphql(
            desc = "Target language for translated text fields (BCP 47)",
            validator(custom = "MaxLength")
        )]
        lang: Option<String>,
    ) -> Result<GqlSearchResults> {
        if quotes == 0 && news == 0 && !research {
            return Err(bad_request(
                "`quotes` or `news` must be at least 1 unless `research` is true",
            ));
        }
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        let region = optional_region(region.as_deref())?;
        exec_gql(crate::services::search::search(
            &state.cache,
            &query,
            quotes,
            news,
            crate::services::search::SearchFlags {
                fuzzy,
                logo,
                research,
                cultural,
            },
            region,
            lang.as_deref(),
        ))
        .await
    }

    /// Type-filtered symbol lookup (equity/ETF/mutual fund/index/future/currency/crypto).
    #[allow(clippy::too_many_arguments)]
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn lookup(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] query: String,
        #[graphql(name = "type", default)] lookup_type: GqlLookupType,
        #[graphql(default = 25, validator(custom = "AtMost(MAX_SEARCH_RESULTS)"))] count: u32,
        #[graphql(default)] logo: bool,
        #[graphql(desc = "Region code for localization (e.g. \"US\", \"JP\", \"GB\")")]
        region: Option<String>,
        #[graphql(
            desc = "Target language for translated text fields (BCP 47)",
            validator(custom = "MaxLength")
        )]
        lang: Option<String>,
    ) -> Result<GqlLookupResults> {
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        let region = optional_region(region.as_deref())?;
        exec_gql(crate::services::search::lookup(
            &state.cache,
            &query,
            lookup_type.into(),
            count,
            logo,
            region,
            lang.as_deref(),
        ))
        .await
    }

    /// Reference detail for one symbol, provider-routed
    /// (Capability::DISCOVERY).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn symbol_details(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxLength"))] symbol: String,
    ) -> Result<GqlSymbolDetails> {
        let symbol = require_symbol(symbol)?;
        let state = ctx.data::<AppState>()?;
        exec_symbol_gql(
            &symbol,
            crate::services::keyless::get_symbol_details(&state.cache, &state.providers, &symbol),
        )
        .await
    }

    /// Listed or delisted symbols, provider-routed (Capability::DISCOVERY).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn listing_status(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "true = currently listed, false = delisted", default = true)] active: bool,
        #[graphql(desc = "Max entries per page; omitted = every entry in one page")] first: Option<
            i32,
        >,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<crate::graphql::pagination::Page<GqlListedSymbol>> {
        let state = ctx.data::<AppState>()?;
        let json =
            crate::services::keyless::get_listing_status(&state.cache, &state.providers, active)
                .await
                .map_err(to_gql_error)?;
        let symbols: Vec<GqlListedSymbol> = from_gql_json(json)?;
        crate::graphql::pagination::paginate(&symbols, first, after).await
    }

    /// Predefined stock screener results.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn screener(
        &self,
        ctx: &Context<'_>,
        screener: GqlScreener,
        #[graphql(default = 25)] count: u32,
        #[graphql(default = 0)] offset: u32,
        #[graphql(default)] format: GqlValueFormat,
    ) -> Result<GqlScreenerResults> {
        let state = ctx.data::<AppState>()?;
        let options = finance_query::ScreenerOptions::new()
            .count(count)
            .map_err(|e| to_gql_error(Box::new(e)))?
            .offset(offset);
        let json = crate::services::market::get_screener(&state.cache, screener.into(), options)
            .await
            .map_err(to_gql_error)?;
        let json = finance_query::ValueFormat::from(format).transform(json);
        from_gql_json(json)
    }

    /// Custom stock/fund screener with a boolean filter tree.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn custom_screener(
        &self,
        ctx: &Context<'_>,
        input: GqlCustomScreenerInput,
        #[graphql(default)] format: GqlValueFormat,
    ) -> Result<GqlCustomScreenerResults> {
        let state = ctx.data::<AppState>()?;
        let sort = input.sort.map(|sort| {
            serde_json::json!({
                "field": sort.field,
                "order": sort.order.map(|order| finance_query::SortOrder::from(order).as_str()),
            })
        });
        let spec = crate::services::screener::CustomScreenerSpec {
            quote_type: input.quote_type.map(|kind| {
                finance_query::ScreenerQuoteType::from(kind)
                    .as_str()
                    .to_string()
            }),
            size: input.size,
            offset: input.offset,
            sort,
            columns: input.columns,
            filter: input.filter.map(|f| f.0),
        };
        let json = crate::services::screener::custom_screener(&state.cache, spec)
            .await
            .map_err(to_gql_error)?;
        let json = finance_query::ValueFormat::from(format).transform(json);
        from_gql_json(json)
    }

    /// Fields, operators and allowed values a custom screener accepts.
    async fn screener_fields(
        &self,
        #[graphql(desc = "Default: equity")] quote_type: Option<GqlScreenerQuoteType>,
    ) -> Result<GqlScreenerFields> {
        let kind = quote_type.map(|kind| finance_query::ScreenerQuoteType::from(kind).as_str());
        exec_gql(async { crate::services::screener::screener_fields(kind) }).await
    }
}
