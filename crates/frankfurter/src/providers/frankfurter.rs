//! Frankfurter (ECB reference rates) provider implementation (keyless).

use finance_query_base::error::Result;
use finance_query_base::providers::{ForexProvider, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct FrankfurterProvider;

impl ProviderCore for FrankfurterProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Frankfurter
    }
}

#[async_trait::async_trait]
impl ForexProvider for FrankfurterProvider {
    async fn fetch_forex_quote(
        &self,
        from: &str,
        to: &str,
    ) -> Result<finance_query_base::models::forex::ForexQuote> {
        crate::adapters::frankfurter::fetch_forex_quote_response(from, to).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FrankfurterProvider {
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }
}
