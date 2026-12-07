//! Construction of a [`ProviderSet`] from a list of [`Provider`] ids.

use std::sync::Arc;

use super::*;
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

    use crate::providers::mock::CountingProvider;

    const YAHOO_ONLY: &[(Provider, Factory)] =
        &[(Provider::Yahoo, |_, _| Ok(CountingProvider::new()))];

    #[tokio::test]
    async fn registry_without_edgar_or_fred_injects_neither() {
        let set = build(&[Provider::Yahoo], YAHOO_ONLY).await.unwrap();
        assert!(set.adapter(Provider::Edgar).is_none());
        assert!(set.adapter(Provider::Fred).is_none());
    }
}
