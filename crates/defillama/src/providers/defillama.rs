//! DefiLlama provider implementation (keyless).
//!
//! Serves the DeFi slice of `CRYPTO`. `fetch_crypto_quote` is the trait's
//! required primary operation, but DefiLlama publishes TVL rather than prices,
//! so it reports `NotSupported` and dispatch falls through to an exchange or
//! aggregator route.

use finance_query_base::error::Result;
use finance_query_base::providers::{CryptoProvider, Operation, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct DefiLlamaProvider;

impl ProviderCore for DefiLlamaProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::DefiLlama
    }
}

#[async_trait::async_trait]
impl CryptoProvider for DefiLlamaProvider {
    async fn fetch_crypto_quote(
        &self,
        _id: &str,
        _vs_currency: &str,
    ) -> Result<finance_query_base::models::crypto::CryptoQuote> {
        Err(self.not_supported(Operation::CryptoQuote))
    }

    async fn fetch_protocol_tvl(
        &self,
        protocol: &str,
    ) -> Result<finance_query_base::models::crypto::defi::ProtocolTvl> {
        crate::adapters::defillama::fetch_protocol_tvl_response(protocol).await
    }

    async fn fetch_protocol_tvl_history(
        &self,
        protocol: &str,
    ) -> Result<Vec<finance_query_base::models::crypto::defi::TvlPoint>> {
        crate::adapters::defillama::fetch_protocol_tvl_history_response(protocol).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for DefiLlamaProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }
}
