//! Wikipedia provider (keyless): S&P 500 index constituents and constituent changes only.

use finance_query_base::error::Result;
use finance_query_base::providers::{IndicesProvider, Operation, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct WikipediaProvider;

impl ProviderCore for WikipediaProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Wikipedia
    }
}

#[async_trait::async_trait]
impl IndicesProvider for WikipediaProvider {
    async fn fetch_index_quote(
        &self,
        _symbol: &str,
    ) -> Result<finance_query_base::models::indices::IndexQuote> {
        Err(self.not_supported(Operation::IndexQuote))
    }

    async fn fetch_index_constituents(
        &self,
        index: finance_query_base::models::indices::MajorIndex,
    ) -> Result<Vec<finance_query_base::models::indices::IndexConstituent>> {
        crate::adapters::wikipedia::fetch_index_constituents_response(index).await
    }

    async fn fetch_index_constituent_changes(
        &self,
        index: finance_query_base::models::indices::MajorIndex,
    ) -> Result<Vec<finance_query_base::models::indices::IndexConstituentChange>> {
        crate::adapters::wikipedia::fetch_index_constituent_changes_response(index).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for WikipediaProvider {
    fn as_indices(&self) -> Option<&dyn IndicesProvider> {
        Some(self)
    }
}
