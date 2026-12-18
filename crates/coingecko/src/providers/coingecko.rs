//! CoinGecko provider implementation.

use finance_query_base::error::Result;
use finance_query_base::providers::{
    ChartProvider, CryptoProvider, DiscoveryProvider, ProviderAdapter, ProviderCore,
};

#[doc(hidden)]
pub struct CoinGeckoProvider;

impl ProviderCore for CoinGeckoProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::CoinGecko
    }
}

#[async_trait::async_trait]
impl CryptoProvider for CoinGeckoProvider {
    async fn fetch_crypto_quote(
        &self,
        id: &str,
        vs_currency: &str,
    ) -> Result<finance_query_base::models::crypto::CryptoQuote> {
        crate::adapters::coingecko::fetch_crypto_quote_response(id, vs_currency).await
    }

    async fn fetch_crypto_trending(
        &self,
    ) -> Result<Vec<finance_query_base::models::crypto::TrendingCoin>> {
        crate::adapters::coingecko::fetch_crypto_trending_response().await
    }

    async fn fetch_crypto_global(
        &self,
    ) -> Result<finance_query_base::models::crypto::GlobalCryptoStats> {
        crate::adapters::coingecko::fetch_crypto_global_response().await
    }
}

#[async_trait::async_trait]
impl DiscoveryProvider for CoinGeckoProvider {
    async fn fetch_symbol_search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
        crate::adapters::coingecko::fetch_symbol_search_response(query, limit).await
    }
}

#[async_trait::async_trait]
impl ChartProvider for CoinGeckoProvider {
    /// Chart symbols arrive as `"{ID}-{VS}"` from
    /// [`CryptoCoin::chart`](finance_query_base::CryptoCoin::chart); CoinGecko wants the
    /// coin id and quote currency separately, so the symbol is split back apart.
    async fn fetch_chart(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        range: finance_query_base::TimeRange,
    ) -> Result<finance_query_base::models::chart::Chart> {
        crate::adapters::coingecko::chart::fetch_chart_response(symbol, interval, range).await
    }

    async fn fetch_chart_range(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        start: i64,
        end: i64,
    ) -> Result<finance_query_base::models::chart::Chart> {
        crate::adapters::coingecko::chart::fetch_chart_range_response(symbol, interval, start, end)
            .await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for CoinGeckoProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
    fn as_discovery(&self) -> Option<&dyn DiscoveryProvider> {
        Some(self)
    }
}
