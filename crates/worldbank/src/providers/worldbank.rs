//! World Bank Open Data provider implementation (keyless).

use finance_query_base::error::Result;
use finance_query_base::providers::{EconomicProvider, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct WorldBankProvider;

impl ProviderCore for WorldBankProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::WorldBank
    }
}

#[async_trait::async_trait]
impl EconomicProvider for WorldBankProvider {
    async fn fetch_economic_series(
        &self,
        series_id: &str,
    ) -> Result<finance_query_base::models::economic::EconomicSeries> {
        crate::adapters::worldbank::fetch_economic_series_response(series_id).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for WorldBankProvider {
    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }
}
