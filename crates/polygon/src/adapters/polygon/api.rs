//! Provider-specific Polygon operations, re-exported as `finance_query::polygon::<name>`.

use crate::error::Result;
use crate::providers::polygon::PolygonProvider;
use crate::providers::{
    Capability, Fetch, Operation, Provider, ProviderAdapter, ProviderSet, Routes,
};
use std::sync::Arc;

/// Runs `f` against a set holding only Polygon, routed for `cap`.
async fn via<T, F, Fut>(cap: Capability, f: F) -> Result<T>
where
    F: Fn(Arc<dyn ProviderAdapter>) -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let set = ProviderSet::new(
        vec![Arc::new(PolygonProvider)],
        Routes::new(Fetch::Sequential).route(cap, [Provider::Polygon]),
    );
    set.fetch(cap, |p| f(Arc::clone(p))).await
}

/// Fetch sentiment analysis for a symbol based on recent Polygon.io news.
pub async fn symbol_sentiment(symbol: &str) -> Result<crate::models::sentiment::SymbolSentiment> {
    via(Capability::CORPORATE, |p| async move {
        p.as_corporate()
            .ok_or_else(|| p.not_supported(Operation::SymbolSentiment))?
            .fetch_symbol_sentiment(symbol)
            .await
    })
    .await
}
