//! Shared per-symbol error type for batch GraphQL root fields (`quotes`,
//! `charts`, `dividendsBatch`, `indicatorsBatch`, `financialsBatch`, `calendar`,
//! `indices`).

use async_graphql::SimpleObject;

/// A single symbol's fetch failure within a batch root field.
#[derive(SimpleObject, Debug, Clone, serde::Serialize)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlBatchError {
    pub symbol: String,
    pub message: String,
}
