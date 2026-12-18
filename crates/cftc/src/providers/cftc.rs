//! CFTC Commitments of Traders provider implementation (keyless).
//!
//! CFTC publishes no price quotes, so `fetch_futures_quote`, `FuturesProvider`'s
//! required primary operation, reports `NotSupported` and dispatch falls
//! through to a quoting provider (e.g. Massive); `fetch_commitments_of_traders`
//! is the operation this provider actually serves.

use finance_query_base::error::Result;
use finance_query_base::providers::{FuturesProvider, Operation, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct CftcProvider;

impl ProviderCore for CftcProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Cftc
    }
}

#[async_trait::async_trait]
impl FuturesProvider for CftcProvider {
    async fn fetch_futures_quote(
        &self,
        _symbol: &str,
    ) -> Result<finance_query_base::models::futures::FuturesQuote> {
        Err(self.not_supported(Operation::FuturesQuote))
    }

    async fn fetch_commitments_of_traders(
        &self,
        symbol: &str,
        range: Option<(finance_query_base::NaiveDate, finance_query_base::NaiveDate)>,
    ) -> Result<finance_query_base::models::futures::cot::CommitmentsOfTraders> {
        crate::adapters::cftc::fetch_commitments_of_traders_response(symbol, range).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for CftcProvider {
    fn as_futures(&self) -> Option<&dyn FuturesProvider> {
        Some(self)
    }
}
