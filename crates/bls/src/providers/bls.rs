//! BLS (Bureau of Labor Statistics) provider implementation.
//!
//! Keyless by default; `BLS_API_KEY` upgrades every call to the v2 tier.

use finance_query_base::error::Result;
use finance_query_base::providers::{EconomicProvider, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct BlsProvider;

impl ProviderCore for BlsProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Bls
    }
}

#[async_trait::async_trait]
impl EconomicProvider for BlsProvider {
    async fn fetch_economic_series(
        &self,
        series_id: &str,
    ) -> Result<finance_query_base::models::economic::EconomicSeries> {
        crate::adapters::bls::fetch_economic_series_response(series_id).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for BlsProvider {
    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }
}
