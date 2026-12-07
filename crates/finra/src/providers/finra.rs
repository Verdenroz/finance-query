//! FINRA provider implementation (keyless).
//!
//! Serves the short-volume slice of `FUNDAMENTALS` only. `fetch_financials`
//! is the trait's required primary operation but FINRA publishes no financial
//! statements, so it reports `NotSupported` and dispatch falls through to the
//! next routed provider.

use finance_query_base::error::Result;
use finance_query_base::providers::{
    FundamentalsProvider, Operation, ProviderAdapter, ProviderCore,
};

#[doc(hidden)]
pub struct FinraProvider;

impl ProviderCore for FinraProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Finra
    }
}

#[async_trait::async_trait]
impl FundamentalsProvider for FinraProvider {
    async fn fetch_financials(
        &self,
        _symbol: &str,
        _stmt_type: finance_query_base::StatementType,
        _frequency: finance_query_base::Frequency,
    ) -> Result<finance_query_base::models::fundamentals::FinancialStatement> {
        Err(self.not_supported(Operation::Financials))
    }

    async fn fetch_short_volume(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::fundamentals::ShortVolume>> {
        crate::adapters::finra::fetch_short_volume_response(symbol).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FinraProvider {
    fn as_fundamentals(&self) -> Option<&dyn FundamentalsProvider> {
        Some(self)
    }
}
