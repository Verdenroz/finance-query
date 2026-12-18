//! Binance public market-data provider implementation (keyless).

use finance_query_base::error::Result;
use finance_query_base::providers::{ChartProvider, CryptoProvider, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct BinanceProvider;

impl ProviderCore for BinanceProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Binance
    }
}

#[async_trait::async_trait]
impl CryptoProvider for BinanceProvider {
    async fn fetch_crypto_quote(
        &self,
        id: &str,
        vs_currency: &str,
    ) -> Result<finance_query_base::models::crypto::CryptoQuote> {
        crate::adapters::binance::fetch_crypto_quote_response(id, vs_currency).await
    }
}

#[async_trait::async_trait]
impl ChartProvider for BinanceProvider {
    async fn fetch_chart(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        range: finance_query_base::TimeRange,
    ) -> Result<finance_query_base::models::chart::Chart> {
        crate::adapters::binance::fetch_chart_response(symbol, interval, range).await
    }

    async fn fetch_chart_range(
        &self,
        symbol: &str,
        interval: finance_query_base::Interval,
        start: i64,
        end: i64,
    ) -> Result<finance_query_base::models::chart::Chart> {
        crate::adapters::binance::fetch_chart_range_response(symbol, interval, start, end).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for BinanceProvider {
    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }

    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
}
