//! Root query field for strategy backtesting.
//!
//! Its own `MergedObject` piece so the simulation's argument list does not
//! widen another piece's async-graphql dispatch fn (see the module doc on
//! `QueryRoot`).

use async_graphql::{Context, Json, Object, Result};

use super::relabel_symbol;
use crate::AppState;
use crate::graphql::error::{from_gql_json, internal_error, to_gql_error};
use crate::graphql::types::backtest::{
    BACKTEST_DEFAULT_INTERVAL, BACKTEST_DEFAULT_RANGE, GqlBacktestConfig, GqlBacktestResult,
    GqlStrategyChoice,
};
use crate::graphql::types::enums::{GqlInterval, GqlTimeRange};
use crate::limits::SYMBOL_COMPLEXITY;

#[derive(Default)]
pub(super) struct RootBacktestQuery;

#[Object]
impl RootBacktestQuery {
    /// Simulate a strategy over `symbol`'s bars and report the resulting
    /// trades, equity curve and performance metrics.
    ///
    /// Give exactly one of `strategy` (a prebuilt strategy and its params)
    /// or `spec` (a JSON strategy document, see the backtesting guide).
    /// `config` holds the execution settings both share.
    ///
    /// `equityCurve` and `trades` paginate independently; both are ordered
    /// oldest first.
    #[allow(clippy::too_many_arguments)]
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn backtest(
        &self,
        ctx: &Context<'_>,
        symbol: String,
        strategy: Option<GqlStrategyChoice>,
        spec: Option<Json<serde_json::Value>>,
        #[graphql(default_with = "BACKTEST_DEFAULT_INTERVAL")] interval: GqlInterval,
        #[graphql(default_with = "BACKTEST_DEFAULT_RANGE")] range: GqlTimeRange,
        #[graphql(default)] config: GqlBacktestConfig,
    ) -> Result<GqlBacktestResult> {
        let symbol = super::require_symbol(symbol)?;
        let state = ctx.data::<AppState>()?;
        let json = crate::services::backtest::run_backtest(
            &state.cache,
            &symbol,
            strategy,
            spec.map(|s| s.0),
            interval,
            range,
            config,
        )
        .await
        .map_err(to_gql_error)?;
        from_gql_json(relabel_symbol(json, &symbol))
            .map_err(|e| internal_error(format!("unsupported backtest result: {}", e.message)))
    }
}
