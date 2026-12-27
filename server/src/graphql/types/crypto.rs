//! GraphQL types for CoinGecko cryptocurrency quotes.

use async_graphql::{ComplexObject, Context, Result, SimpleObject, Value};
use serde::Deserialize;

use crate::AppState;
use crate::graphql::budget::spend_coin_history;
use crate::graphql::error::{exec_gql, from_gql_json, to_gql_error};
use crate::graphql::pagination::{self, Page};
use crate::limits::SYMBOL_COMPLEXITY;

/// A cryptocurrency quote from CoinGecko, mirroring `finance_query::CoinQuote`.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase", complex)]
#[serde(rename_all = "camelCase", default)]
pub struct GqlCoinQuote {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub price: Option<f64>,
    pub market_cap: Option<f64>,
    #[graphql(name = "changePercent24h")]
    pub change_percent_24h: Option<f64>,
    #[graphql(name = "volume24h")]
    pub volume_24h: Option<f64>,
    pub circulating_supply: Option<f64>,
    pub image: Option<String>,
    pub market_cap_rank: Option<u32>,
}

/// Mirrors `finance_query::TrendingCoin`.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlTrendingCoin {
    pub id: Option<String>,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub market_cap_rank: Option<u32>,
    pub price_btc: Option<f64>,
    pub score: Option<u32>,
}

/// Mirrors `finance_query::SymbolMatch`, populated from CoinGecko's coin universe.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlSymbolMatch {
    pub symbol: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub exchange: Option<String>,
    pub asset_type: Option<String>,
    pub currency: Option<String>,
    pub active: Option<bool>,
    pub market_cap_rank: Option<u32>,
    pub thumbnail: Option<String>,
    pub image: Option<String>,
    pub ipo_date: Option<String>,
    pub delisted_date: Option<String>,
}

/// Mirrors `finance_query::GlobalCryptoStats`.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlGlobalCryptoStats {
    pub active_cryptocurrencies: Option<u32>,
    pub markets: Option<u32>,
    pub total_market_cap_usd: Option<f64>,
    pub total_volume_usd: Option<f64>,
    pub btc_dominance: Option<f64>,
    pub eth_dominance: Option<f64>,
    #[graphql(name = "marketCapChangePercent24hUsd")]
    pub market_cap_change_percent_24h_usd: Option<f64>,
}

/// One chain's share of a protocol's TVL.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlChainAllocation {
    pub chain: String,
    pub tvl: f64,
}

/// A DeFi protocol's total value locked, provider-routed (DefiLlama, keyless).
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlProtocolTvl {
    pub slug: String,
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub url: Option<String>,
    pub chains: Vec<String>,
    pub tvl: Option<f64>,
    pub tvl_by_chain: Vec<GqlChainAllocation>,
    #[graphql(name = "changePercent1d")]
    pub change_percent_1d: Option<f64>,
    #[graphql(name = "changePercent7d")]
    pub change_percent_7d: Option<f64>,
    pub market_cap: Option<f64>,
}

/// One point on a protocol's TVL history.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlTvlPoint {
    pub timestamp: i64,
    pub tvl: f64,
}

/// A protocol's current TVL by DefiLlama slug, shared by `protocolTvl` and
/// `cryptoCoin { tvl }`.
pub(crate) async fn protocol_tvl(ctx: &Context<'_>, id: &str) -> Result<GqlProtocolTvl> {
    let state = ctx.data::<AppState>()?;
    exec_gql(crate::services::crypto::get_protocol_tvl(
        &state.cache,
        &state.providers,
        id,
    ))
    .await
}

/// A protocol's TVL history by DefiLlama slug, shared by `protocolTvlHistory`
/// and `cryptoCoin { tvlHistory }`.
pub(crate) async fn protocol_tvl_history(
    ctx: &Context<'_>,
    id: &str,
    first: Option<i32>,
    after: Option<String>,
) -> Result<Page<GqlTvlPoint>> {
    let state = ctx.data::<AppState>()?;
    let json =
        crate::services::crypto::get_protocol_tvl_history(&state.cache, &state.providers, id)
            .await
            .map_err(to_gql_error)?;
    let points: Vec<GqlTvlPoint> = from_gql_json(json)?;
    pagination::paginate(&points, first, after).await
}

/// Resolves a per-coin TVL field so that its failure stays on that field.
/// A coin DefiLlama does not know is null without an error.
fn coin_field<T>(ctx: &Context<'_>, result: Result<T>) -> Option<T> {
    // A resolver's `Err` leaves the field out of the response instead of nulling it.
    result
        .map_err(|err| {
            let code = err.extensions.as_ref().and_then(|e| e.get("code"));
            if code != Some(&Value::from("NOT_FOUND")) {
                let err = err.into_server_error(ctx.item.pos);
                ctx.add_error(ctx.set_error_path(err));
            }
        })
        .ok()
}

#[ComplexObject(rename_fields = "camelCase")]
impl GqlCoinQuote {
    /// Total value locked for this coin's protocol, provider-routed
    /// (DefiLlama, keyless). Resolved only when selected. Null when DefiLlama
    /// has no protocol by the coin's id, or with a field error when the fetch
    /// fails.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn tvl(&self, ctx: &Context<'_>) -> Option<GqlProtocolTvl> {
        coin_field(ctx, protocol_tvl(ctx, &self.id).await)
    }

    /// TVL history for this coin's protocol, oldest first. Null when DefiLlama
    /// has no protocol by the coin's id, or with a field error when the fetch
    /// fails or the request has already fetched history for 200 coins.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn tvl_history(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Max points per page; omitted = every fetched point in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Option<Page<GqlTvlPoint>> {
        let history = match spend_coin_history(ctx) {
            Ok(()) => protocol_tvl_history(ctx, &self.id, first, after).await,
            Err(refused) => Err(refused),
        };
        coin_field(ctx, history)
    }
}
