//! SEC EDGAR provider implementation.
//!
//! Provides free, keyless SEC filing access via the EDGAR adapter.
//! Always available: no API key required (needs `EDGAR_EMAIL` env var
//! or an `edgar::init()` call before use).

use finance_query_base::error::Result;
use finance_query_base::models::filings::ProviderFilings;
use finance_query_base::providers::{
    CorporateProvider, DiscoveryProvider, FilingsProvider, Operation, ProviderAdapter, ProviderCore,
};

#[doc(hidden)]
pub struct EdgarProvider;

impl ProviderCore for EdgarProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Edgar
    }
}

#[async_trait::async_trait]
impl FilingsProvider for EdgarProvider {
    async fn fetch_filings(&self, symbol: &str) -> Result<ProviderFilings> {
        crate::adapters::edgar::fetch_filings_response(symbol).await
    }

    async fn fetch_filing_search(
        &self,
        symbol: Option<&str>,
        query: &str,
        filters: &finance_query_base::models::filings::FilingSearchFilters,
    ) -> Result<Vec<finance_query_base::models::filings::FilingSearchHit>> {
        crate::adapters::edgar::filings::full_text::fetch_filing_search_response(
            symbol, query, filters,
        )
        .await
    }

    async fn fetch_insider_trades(
        &self,
        symbol: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::filings::InsiderTrade>> {
        crate::adapters::edgar::filings::insider::fetch_insider_trades_response(symbol, limit).await
    }

    async fn fetch_institutional_holdings(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::filings::InstitutionalHolding>> {
        crate::adapters::edgar::filings::thirteen_f::fetch_institutional_holdings_response(symbol)
            .await
    }

    #[cfg(feature = "secftd")]
    async fn fetch_fails_to_deliver(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::filings::FailToDeliver>> {
        crate::adapters::edgar::filings::fails_to_deliver::fetch_fails_to_deliver_response(symbol)
            .await
    }

    async fn fetch_filing_sections(
        &self,
        accession_number: &str,
        form: finance_query_base::models::filings::FilingSectionForm,
    ) -> Result<Vec<finance_query_base::models::filings::FilingSection>> {
        crate::adapters::edgar::filings::sections::fetch_filing_sections_response(
            None,
            accession_number,
            form,
        )
        .await
    }

    async fn fetch_filing_sections_for(
        &self,
        symbol: &str,
        accession_number: &str,
        form: finance_query_base::models::filings::FilingSectionForm,
    ) -> Result<Vec<finance_query_base::models::filings::FilingSection>> {
        crate::adapters::edgar::filings::sections::fetch_filing_sections_response(
            Some(symbol),
            accession_number,
            form,
        )
        .await
    }

    async fn fetch_risk_factors(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::filings::RiskFactor>> {
        crate::adapters::edgar::filings::sections::fetch_risk_factors_response(symbol).await
    }
}

/// EDGAR has no general news feed, only 8-K exhibit press releases.
#[async_trait::async_trait]
impl CorporateProvider for EdgarProvider {
    async fn fetch_news(
        &self,
        _symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::news::News>> {
        Err(self.not_supported(Operation::News))
    }

    async fn fetch_events(
        &self,
        _symbol: &str,
    ) -> Result<finance_query_base::models::chart::events::ChartEvents> {
        Err(self.not_supported(Operation::Events))
    }

    async fn fetch_press_releases(
        &self,
        symbol: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::corporate::press_release::PressRelease>> {
        crate::adapters::edgar::filings::press_releases::fetch_press_releases_response(
            symbol, limit,
        )
        .await
    }

    async fn fetch_employee_count(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::governance::EmployeeCount>> {
        crate::adapters::edgar::filings::employee_count::fetch_employee_count_response(symbol).await
    }

    async fn fetch_executive_compensation(
        &self,
        symbol: &str,
    ) -> Result<Vec<finance_query_base::models::corporate::governance::ExecutiveCompensation>> {
        crate::adapters::edgar::filings::executive_compensation::fetch_executive_compensation_response(
            symbol,
        )
        .await
    }
}

/// EDGAR has no free-text symbol search, only the bulk ticker listing.
#[async_trait::async_trait]
impl DiscoveryProvider for EdgarProvider {
    async fn fetch_symbol_search(
        &self,
        _query: &str,
        _limit: u32,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        Err(self.not_supported(Operation::SymbolSearch))
    }

    async fn fetch_listing_status(
        &self,
        status: finance_query_base::ListingStatus,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        crate::adapters::edgar::discovery::fetch_listing_status_response(
            status == finance_query_base::ListingStatus::Active,
        )
        .await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for EdgarProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn as_filings(&self) -> Option<&dyn FilingsProvider> {
        Some(self)
    }

    fn as_corporate(&self) -> Option<&dyn CorporateProvider> {
        Some(self)
    }

    fn as_discovery(&self) -> Option<&dyn DiscoveryProvider> {
        Some(self)
    }
}
