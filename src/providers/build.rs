//! Construction of a [`ProviderSet`] from a list of [`Provider`] ids.

use std::sync::Arc;

use super::*;
use crate::adapters::yahoo::client::ClientConfig;
use crate::adapters::yahoo::session::LazySession;
use crate::error::{FinanceError, Result};

/// Keyed on identity, not `capabilities().contains(FILINGS)`: a provider may
/// advertise FILINGS only to reach a secondary op (Alpha Vantage does, for
/// insider trades), which would otherwise suppress the real filings source.
pub(super) fn needs_edgar_injection(ids: &[Provider]) -> bool {
    !ids.contains(&Provider::Edgar)
}

pub(crate) type Factory =
    fn(&ClientConfig, &mut Option<Arc<LazySession>>) -> Result<Arc<dyn ProviderAdapter>>;

macro_rules! plain {
    ($id:expr, $provider:expr) => {
        ($id, |_, _| Ok(Arc::new($provider)))
    };
}
pub(super) use plain;

pub(super) fn yahoo_factory(
    config: &ClientConfig,
    yahoo_session: &mut Option<Arc<LazySession>>,
) -> Result<Arc<dyn ProviderAdapter>> {
    let session = Arc::new(LazySession::new(config.clone()));
    *yahoo_session = Some(Arc::clone(&session));
    Ok(Arc::new(yahoo::YahooProvider::new(session)))
}

/// The providers the core crate ships. Yahoo shares its lazy session with the
/// set, so factories receive the slot.
pub(crate) const BUILTIN: &[(Provider, Factory)] = &[
    (Provider::Yahoo, yahoo_factory),
    #[cfg(feature = "fred")]
    plain!(Provider::Fred, fred::FredProvider),
    plain!(Provider::Edgar, edgar::EdgarProvider),
    plain!(
        Provider::LocalMarketCalendar,
        market_calendar::LocalMarketCalendarProvider
    ),
    plain!(
        Provider::LocalExchange,
        local_exchanges::LocalExchangeProvider
    ),
];

pub(super) fn factory_for(registry: &[(Provider, Factory)], id: Provider) -> Result<Factory> {
    registry
        .iter()
        .find_map(|(provider, factory)| (*provider == id).then_some(*factory))
        .ok_or_else(|| FinanceError::InvalidParameter {
            param: "provider".to_string(),
            reason: match id {
                Provider::Custom(id) => {
                    format!(
                        "no adapter registered for custom provider `{}`",
                        id.as_str()
                    )
                }
                other => format!("no adapter registered for provider `{other}`"),
            },
        })
}

/// A set over an already-open Yahoo session. FRED rides along uninitialized so
/// `calendar()` can merge release dates without requiring a key.
pub(crate) fn shared_yahoo_set(session: Arc<LazySession>) -> ProviderSet {
    #[allow(unused_mut)]
    let mut providers: Vec<Arc<dyn ProviderAdapter>> =
        vec![Arc::new(yahoo::YahooProvider::new(Arc::clone(&session)))];
    #[cfg(feature = "fred")]
    providers.push(Arc::new(fred::FredProvider));
    ProviderSet::new(providers, Routes::new(Fetch::Sequential)).with_yahoo_session(Some(session))
}

#[cfg(any(
    feature = "fmp",
    feature = "polygon",
    feature = "alphavantage",
    feature = "fred"
))]
/// A set holding only `id`, routed for `cap`. The adapter is not initialized,
/// so a missing key surfaces from the call that needs it.
pub(crate) fn solo_set(
    registry: &[(Provider, Factory)],
    id: Provider,
    cap: Capability,
) -> Result<ProviderSet> {
    let adapter = factory_for(registry, id)?(&ClientConfig::default(), &mut None)?;
    Ok(ProviderSet::new(
        vec![adapter],
        Routes::new(Fetch::Sequential).route(cap, [id]),
    ))
}

pub(crate) async fn build_providers(
    ids: &[Provider],
    extra: Vec<Arc<dyn ProviderAdapter>>,
    config: &ClientConfig,
    routes: Routes,
    registry: &[(Provider, Factory)],
) -> Result<ProviderSet> {
    let mut providers: Vec<Arc<dyn ProviderAdapter>> = Vec::new();
    let mut yahoo_session: Option<Arc<LazySession>> = None;
    for &id in ids {
        let adapter = factory_for(registry, id)?(config, &mut yahoo_session)?;
        adapter.initialize().await?;
        providers.push(adapter);
    }
    for adapter in extra {
        adapter.initialize().await?;
        providers.push(adapter);
    }
    if needs_edgar_injection(ids) {
        providers.push(Arc::new(edgar::EdgarProvider));
    }
    // Uninitialized and unrouted: `calendar()` reaches it for release dates
    // whenever the ECONOMIC route cannot serve them, and a missing key only
    // skips those events.
    #[cfg(feature = "fred")]
    if !providers.iter().any(|p| p.id() == Provider::Fred) {
        providers.push(Arc::new(fred::FredProvider));
    }
    for routed in routes.map.values() {
        for provider in &routed.providers {
            if !providers.iter().any(|p| p.id() == *provider) {
                return Err(FinanceError::ProviderNotRegistered {
                    provider: *provider,
                });
            }
        }
    }
    Ok(ProviderSet::new(providers, routes).with_yahoo_session(yahoo_session))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edgar_is_injected_unless_configured_explicitly() {
        assert!(needs_edgar_injection(&[Provider::Yahoo]));
        assert!(!needs_edgar_injection(&[Provider::Yahoo, Provider::Edgar]));
    }
}
