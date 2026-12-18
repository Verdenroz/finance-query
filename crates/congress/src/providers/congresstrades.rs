//! Combined House + Senate PTR disclosures provider implementation.
//!
//! Keyless: available once either `housetrades` or `senatetrades` (or
//! both) is compiled in. Serves only
//! [`FilingsProvider::fetch_congressional_trades`]; every other
//! `FilingsProvider` method stays the trait's `NotSupported` default, since
//! neither adapter has general filing/insider/holdings data.
//!
//! When both features are compiled in, both sources are queried
//! concurrently and merged; either one failing (a network error, or the
//! Senate source getting blocked by Akamai. See
//! `src/adapters/senatetrades/client.rs`) just drops that source's rows
//! rather than failing the call. Only both failing (or the single compiled
//! source failing, when just one is enabled) surfaces an error.

use finance_query_base::error::Result;
use finance_query_base::models::filings::CongressionalTrade;
use finance_query_base::providers::{
    FilingsProvider, Operation, Provider, ProviderAdapter, ProviderCore,
};

#[doc(hidden)]
pub struct CongressTradesProvider;

impl ProviderCore for CongressTradesProvider {
    fn id(&self) -> Provider {
        Provider::CongressTrades
    }
}

#[cfg(all(feature = "house", feature = "senate"))]
fn merge_sources(
    house: Result<Vec<CongressionalTrade>>,
    senate: Result<Vec<CongressionalTrade>>,
) -> Result<Vec<CongressionalTrade>> {
    let mut trades = Vec::new();
    let mut succeeded = false;
    let mut last_err = None;
    for result in [house, senate] {
        match result {
            Ok(mut rows) => {
                succeeded = true;
                trades.append(&mut rows);
            }
            Err(e) => {
                tracing::warn!(target: log_target!(), "congressional trades source unavailable: {e}");
                last_err = Some(e);
            }
        }
    }
    if !succeeded && let Some(e) = last_err {
        return Err(e);
    }
    trades.sort_by_key(|t| std::cmp::Reverse(t.transaction_date));
    Ok(trades)
}

#[async_trait::async_trait]
impl FilingsProvider for CongressTradesProvider {
    async fn fetch_filings(
        &self,
        _symbol: &str,
    ) -> Result<finance_query_base::models::filings::ProviderFilings> {
        Err(self.not_supported(Operation::Filings))
    }

    async fn fetch_congressional_trades(&self, symbol: &str) -> Result<Vec<CongressionalTrade>> {
        #[cfg(all(feature = "house", feature = "senate"))]
        {
            let (house, senate) = tokio::join!(
                crate::adapters::housetrades::fetch_congressional_trades_response(symbol),
                crate::adapters::senatetrades::fetch_congressional_trades_response(symbol),
            );
            return merge_sources(house, senate);
        }
        #[cfg(all(feature = "house", not(feature = "senate")))]
        {
            return crate::adapters::housetrades::fetch_congressional_trades_response(symbol).await;
        }
        #[cfg(all(feature = "senate", not(feature = "house")))]
        {
            return crate::adapters::senatetrades::fetch_congressional_trades_response(symbol)
                .await;
        }
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for CongressTradesProvider {
    fn as_filings(&self) -> Option<&dyn FilingsProvider> {
        Some(self)
    }
}

#[cfg(all(test, feature = "house", feature = "senate"))]
mod tests {
    use super::*;
    use finance_query_base::error::FinanceError;

    fn down() -> Result<Vec<CongressionalTrade>> {
        Err(FinanceError::provider_error(
            Provider::CongressTrades,
            "down",
        ))
    }

    #[test]
    fn an_empty_house_with_a_failed_senate_is_empty() {
        assert!(merge_sources(Ok(Vec::new()), down()).unwrap().is_empty());
    }

    #[test]
    fn an_empty_senate_with_a_failed_house_is_empty() {
        assert!(merge_sources(down(), Ok(Vec::new())).unwrap().is_empty());
    }

    #[test]
    fn both_sources_failing_is_an_error() {
        assert!(merge_sources(down(), down()).is_err());
    }
}
