//! US Treasury FiscalData provider implementation (keyless).

use finance_query_base::error::Result;
use finance_query_base::providers::{EconomicProvider, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct FiscalDataProvider;

impl ProviderCore for FiscalDataProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::FiscalData
    }
}

#[async_trait::async_trait]
impl EconomicProvider for FiscalDataProvider {
    async fn fetch_economic_series(
        &self,
        series_id: &str,
    ) -> Result<finance_query_base::models::economic::EconomicSeries> {
        crate::adapters::fiscaldata::fetch_economic_series_response(series_id).await
    }

    async fn fetch_treasury_auctions(
        &self,
        query: &finance_query_base::models::economic::TreasuryAuctionQuery,
    ) -> Result<Vec<finance_query_base::models::economic::TreasuryAuction>> {
        crate::adapters::fiscaldata::fetch_treasury_auctions_response(query).await
    }

    async fn fetch_upcoming_auctions(
        &self,
    ) -> Result<Vec<finance_query_base::models::economic::UpcomingAuction>> {
        crate::adapters::fiscaldata::fetch_upcoming_auctions_response().await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FiscalDataProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }
}
