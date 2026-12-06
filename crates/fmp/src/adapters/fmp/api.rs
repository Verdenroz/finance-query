//! Provider-specific FMP operations, called as `finance::<name>`.

use crate::Frequency;
use crate::error::Result;
use crate::models::corporate::insider_trade::InsiderTransaction;
use crate::models::fundamentals::{AnalystEstimate, AnalystRecommendation};
use crate::providers::fmp::FmpProvider;
use crate::providers::{
    Capability, Fetch, Operation, Provider, ProviderAdapter, ProviderSet, Routes,
};
use std::sync::Arc;

/// Runs `f` against a set holding only FMP, routed for `cap`.
async fn via<T, F, Fut>(cap: Capability, f: F) -> Result<T>
where
    F: Fn(Arc<dyn ProviderAdapter>) -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let set = ProviderSet::new(
        vec![Arc::new(FmpProvider)],
        Routes::new(Fetch::Sequential).route(cap, [Provider::Fmp]),
    );
    set.fetch(cap, |p| f(Arc::clone(p))).await
}

/// Fetch insider trading transactions for a symbol.
pub async fn insider_trading(symbol: &str, limit: u32) -> Result<Vec<InsiderTransaction>> {
    via(Capability::FILINGS, |p| async move {
        p.as_filings()
            .ok_or_else(|| p.not_supported(Operation::InsiderTransactions))?
            .fetch_insider_transactions(symbol, limit)
            .await
    })
    .await
}

/// Fetch analyst estimates for a symbol.
pub async fn analyst_estimates(symbol: &str, frequency: Frequency) -> Result<Vec<AnalystEstimate>> {
    via(Capability::FUNDAMENTALS, |p| async move {
        p.as_fundamentals()
            .ok_or_else(|| p.not_supported(Operation::AnalystEstimates))?
            .fetch_analyst_estimates(symbol, frequency)
            .await
    })
    .await
}

/// Fetch analyst stock recommendations for a symbol.
pub async fn analyst_recommendations(symbol: &str) -> Result<Vec<AnalystRecommendation>> {
    via(Capability::FUNDAMENTALS, |p| async move {
        p.as_fundamentals()
            .ok_or_else(|| p.not_supported(Operation::AnalystRecommendations))?
            .fetch_analyst_recommendations(symbol)
            .await
    })
    .await
}
