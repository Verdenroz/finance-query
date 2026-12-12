//! A provider for `finance-query` written the way a third-party crate would
//! write one: it depends on `finance-query` alone, with no features.
//!
//! [`FixedRates`] serves foreign-exchange quotes from a table held in memory.
//! A real provider would call its data source inside
//! [`ForexProvider::fetch_forex_quote`]; the contract is the same.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use finance_query::{
    Capability, FinanceError, ForexProvider, ForexQuote, Provider, ProviderAdapter, ProviderCore,
    ProviderOptions, Providers, Result, async_trait, init,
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

/// The id [`RateDesk`] registers under.
pub const DESK_ID: &str = "rate-desk";

/// Origin used when the builder sets no endpoint.
pub const DESK_ORIGIN: &str = "https://rates.example";

/// Stands in for a keyed forex service: it reads its key, endpoint and budget
/// from [`ProviderOptions`] and records what each fetch would have sent.
#[derive(Debug, Default)]
pub struct RateDesk {
    requests: Mutex<Vec<(String, ProviderOptions)>>,
}

impl RateDesk {
    /// The URL and options of every fetch so far.
    pub fn requests(&self) -> Vec<(String, ProviderOptions)> {
        self.requests.lock().expect("not poisoned").clone()
    }
}

impl ProviderCore for RateDesk {
    fn id(&self) -> Provider {
        Provider::custom(DESK_ID)
    }
}

impl ProviderAdapter for RateDesk {
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }

    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn accepts_request_budget(&self) -> bool {
        true
    }
}

#[async_trait]
impl ForexProvider for RateDesk {
    async fn fetch_forex_quote(&self, from: &str, to: &str) -> Result<ForexQuote> {
        let options = ProviderOptions::current(self.id());
        if options.api_key.is_none() {
            return Err(FinanceError::AuthenticationFailed {
                provider: Some(self.id()),
                context: "the rate desk needs an API key".to_string(),
            });
        }
        let origin = options.endpoint.as_deref().unwrap_or(DESK_ORIGIN);
        let url = format!("{origin}/{from}{to}");
        self.requests
            .lock()
            .expect("not poisoned")
            .push((url, options));
        Ok(init!(ForexQuote {
            symbol: format!("{from}{to}"),
            price: Some(1.0),
            ..ForexQuote::default()
        }))
    }
}
