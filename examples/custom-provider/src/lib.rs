//! A provider for `finance-query` written the way a third-party crate would
//! write one: it depends on `finance-query` alone, with no features.
//!
//! [`FixedRates`] serves foreign-exchange quotes from a table held in memory.
//! A real provider would call its data source inside
//! [`ForexProvider::fetch_forex_quote`]; the contract is the same.

use std::collections::HashMap;
use std::sync::Arc;

use finance_query::{
    Capability, FinanceError, ForexProvider, ForexQuote, Provider, ProviderAdapter, ProviderCore,
    Providers, Result, async_trait, init,
};

/// The id routes and health reports use for this provider.
pub const ID: &str = "fixed-rates";

/// Serves forex quotes from a fixed table of `(from, to) -> rate`.
#[derive(Debug, Default)]
pub struct FixedRates {
    rates: HashMap<(String, String), f64>,
}

impl FixedRates {
    /// Add the rate for converting one unit of `from` into `to`.
    pub fn with_rate(mut self, from: &str, to: &str, rate: f64) -> Self {
        self.rates
            .insert((from.to_uppercase(), to.to_uppercase()), rate);
        self
    }
}

impl ProviderCore for FixedRates {
    fn id(&self) -> Provider {
        Provider::custom(ID)
    }
}

impl ProviderAdapter for FixedRates {
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }
}

#[async_trait]
impl ForexProvider for FixedRates {
    async fn fetch_forex_quote(&self, from: &str, to: &str) -> Result<ForexQuote> {
        let (from, to) = (from.to_uppercase(), to.to_uppercase());
        let rate = self
            .rates
            .get(&(from.clone(), to.clone()))
            .copied()
            .ok_or_else(|| FinanceError::SymbolNotFound {
                symbol: Some(format!("{from}{to}")),
                context: "no rate in the table".to_string(),
            })?;
        Ok(init!(ForexQuote {
            symbol: format!("{from}{to}"),
            base_currency: Some(from),
            quote_currency: Some(to),
            price: Some(rate),
            ..ForexQuote::default()
        }))
    }
}

/// Build a [`Providers`] set that sends every forex request to `rates`.
pub async fn providers(rates: FixedRates) -> Result<Providers> {
    Providers::builder()
        .with_adapter(Arc::new(rates))
        .route(Capability::FOREX, [Provider::custom(ID)])
        .build()
        .await
}
