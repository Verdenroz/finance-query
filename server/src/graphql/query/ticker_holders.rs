//! Per-symbol ownership fields: major/institutional/mutual-fund holders and
//! insider transaction/purchase/roster data.
//!
//! Backed by cache-aware per-type fns in `services::holders`, shared with the
//! REST `/v2/holders/{symbol}/{type}` handler.

use async_graphql::{Context, Object, Result};

use crate::AppState;
use crate::graphql::error::exec_gql;
use crate::graphql::types::holders::{
    GqlFundOwnership, GqlInsiderHolders, GqlInsiderTransactions, GqlInstitutionOwnership,
    GqlMajorHoldersBreakdown, GqlNetSharePurchaseActivity,
};
use crate::limits::SYMBOL_COMPLEXITY;

pub(super) struct TickerHoldersQuery {
    pub(super) symbol: String,
}

#[Object]
impl TickerHoldersQuery {
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn major_holders(&self, ctx: &Context<'_>) -> Result<GqlMajorHoldersBreakdown> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::holders::get_major_holders(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn institutional_holders(&self, ctx: &Context<'_>) -> Result<GqlInstitutionOwnership> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::holders::get_institutional_holders(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn mutual_fund_holders(&self, ctx: &Context<'_>) -> Result<GqlFundOwnership> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::holders::get_mutual_fund_holders(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn insider_transactions(&self, ctx: &Context<'_>) -> Result<GqlInsiderTransactions> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::holders::get_insider_transactions(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn insider_purchases(&self, ctx: &Context<'_>) -> Result<GqlNetSharePurchaseActivity> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::holders::get_insider_purchases(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn insider_roster(&self, ctx: &Context<'_>) -> Result<GqlInsiderHolders> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::holders::get_insider_roster(
            &state.cache,
            &self.symbol,
        ))
        .await
    }
}
