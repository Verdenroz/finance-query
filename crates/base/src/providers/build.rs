//! Construction of a [`ProviderSet`] from a list of [`Provider`] ids.

use std::sync::Arc;

use super::*;
use crate::adapters::yahoo::session::LazySession;
use crate::config::ClientConfig;
use crate::error::{FinanceError, Result};

/// Keyed on identity, not `capabilities().contains(FILINGS)`: a provider may
/// advertise FILINGS only to reach a secondary op (Alpha Vantage does, for
/// insider trades), which would otherwise suppress the real filings source.
#[doc(hidden)]
pub fn needs_edgar_injection(ids: &[Provider]) -> bool {
    !ids.contains(&Provider::Edgar)
}

pub type Factory = fn(&ClientConfig, &mut Extensions) -> Result<Arc<dyn ProviderAdapter>>;

#[macro_export]
#[doc(hidden)]
macro_rules! plain {
    ($id:expr, $provider:expr) => {
        ($id, |_, _| Ok(::std::sync::Arc::new($provider)))
    };
}
pub use crate::plain;

pub fn yahoo_factory(
    config: &ClientConfig,
    extensions: &mut Extensions,
) -> Result<Arc<dyn ProviderAdapter>> {
    let session = Arc::new(LazySession::new(config.clone()));
    extensions.insert(Arc::clone(&session));
    Ok(Arc::new(yahoo::YahooProvider::new(session)))
}

/// The providers the core crate ships. Yahoo shares its lazy session with the
/// set, so factories receive the extension slot.
pub const BUILTIN: &[(Provider, Factory)] = &[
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

fn find_factory(registry: &[(Provider, Factory)], id: Provider) -> Option<Factory> {
    registry
        .iter()
        .find_map(|(provider, factory)| (*provider == id).then_some(*factory))
}

#[doc(hidden)]
pub fn factory_for(registry: &[(Provider, Factory)], id: Provider) -> Result<Factory> {
    find_factory(registry, id).ok_or_else(|| FinanceError::InvalidParameter {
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
pub fn shared_yahoo_set(session: Arc<LazySession>) -> ProviderSet {
    #[allow(unused_mut)]
    let mut providers: Vec<Arc<dyn ProviderAdapter>> =
        vec![Arc::new(yahoo::YahooProvider::new(Arc::clone(&session)))];
    #[cfg(feature = "fred")]
    providers.push(Arc::new(fred::FredProvider));
    let mut extensions = Extensions::new();
    extensions.insert(session);
    ProviderSet::new(providers, Routes::new(Fetch::Sequential)).with_extensions(extensions)
}

#[cfg(feature = "fred")]
/// A set holding only `id`, routed for `cap`. The adapter is not initialized,
/// so a missing key surfaces from the call that needs it.
pub fn solo_set(
    registry: &[(Provider, Factory)],
    id: Provider,
    cap: Capability,
) -> Result<ProviderSet> {
    let adapter = factory_for(registry, id)?(&ClientConfig::default(), &mut Extensions::new())?;
    Ok(ProviderSet::new(
        vec![adapter],
        Routes::new(Fetch::Sequential).route(cap, [id]),
    ))
}

pub async fn build_providers(
    ids: &[Provider],
    extra: Vec<Arc<dyn ProviderAdapter>>,
    config: &ClientConfig,
    routes: Routes,
    registry: &[(Provider, Factory)],
) -> Result<ProviderSet> {
    let mut providers: Vec<Arc<dyn ProviderAdapter>> = Vec::new();
    let mut extensions = Extensions::new();
    for &id in ids {
        let adapter = factory_for(registry, id)?(config, &mut extensions)?;
        adapter.initialize().await?;
        providers.push(adapter);
    }
    for adapter in extra {
        adapter.initialize().await?;
        providers.push(adapter);
    }
    if needs_edgar_injection(ids)
        && let Some(factory) = find_factory(registry, Provider::Edgar)
    {
        providers.push(factory(config, &mut extensions)?);
    }
    // Uninitialized and unrouted: `calendar()` reaches it for release dates
    // whenever the ECONOMIC route cannot serve them, and a missing key only
    // skips those events.
    #[cfg(feature = "fred")]
    if !providers.iter().any(|p| p.id() == Provider::Fred)
        && let Some(factory) = find_factory(registry, Provider::Fred)
    {
        providers.push(factory(config, &mut extensions)?);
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
    Ok(ProviderSet::new(providers, routes).with_extensions(extensions))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edgar_is_injected_unless_configured_explicitly() {
        assert!(needs_edgar_injection(&[Provider::Yahoo]));
        assert!(!needs_edgar_injection(&[Provider::Yahoo, Provider::Edgar]));
    }

    async fn build(ids: &[Provider], registry: &[(Provider, Factory)]) -> Result<ProviderSet> {
        build_providers(
            ids,
            Vec::new(),
            &ClientConfig::default(),
            Routes::new(Fetch::Sequential),
            registry,
        )
        .await
    }

    #[tokio::test]
    async fn registry_without_edgar_or_fred_injects_neither() {
        let set = build(&[Provider::Yahoo], &BUILTIN[..1]).await.unwrap();
        assert!(set.adapter(Provider::Edgar).is_none());
        assert!(set.adapter(Provider::Fred).is_none());
    }

    #[tokio::test]
    async fn builtin_injects_edgar_once() {
        let injected = build(&[Provider::Yahoo], BUILTIN).await.unwrap();
        assert!(injected.adapter(Provider::Edgar).is_some());
        let explicit = build(&[Provider::Yahoo, Provider::Edgar], BUILTIN)
            .await
            .unwrap();
        assert!(explicit.adapter(Provider::Edgar).is_some());
    }

    #[cfg(feature = "fred")]
    #[tokio::test]
    async fn builtin_injects_fred_once() {
        let set = build(&[Provider::Yahoo], BUILTIN).await.unwrap();
        assert!(set.adapter(Provider::Fred).is_some());
    }
}
