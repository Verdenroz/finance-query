//! The Yahoo-backed provider sets the handles build by default.

use std::sync::Arc;

use super::*;
use crate::error::Result;
use finance_query_base::support::config::ClientConfig;
use finance_query_yahoo::adapters::yahoo::session::LazySession;

pub(crate) fn yahoo_factory(
    config: &ClientConfig,
    extensions: &mut Extensions,
) -> Result<Arc<dyn ProviderAdapter>> {
    let session = Arc::new(LazySession::new(config.clone()));
    extensions.insert(Arc::clone(&session));
    Ok(Arc::new(
        finance_query_yahoo::providers::yahoo::YahooProvider::new(session),
    ))
}

/// A set over an already-open Yahoo session. FRED rides along uninitialized so
/// `calendar()` can merge release dates without requiring a key.
pub(crate) fn shared_yahoo_set(session: Arc<LazySession>) -> ProviderSet {
    #[allow(unused_mut)]
    let mut providers: Vec<Arc<dyn ProviderAdapter>> = vec![Arc::new(
        finance_query_yahoo::providers::yahoo::YahooProvider::new(Arc::clone(&session)),
    )];
    #[cfg(feature = "fred")]
    providers.push(Arc::new(finance_query_fred::providers::fred::FredProvider));
    let mut extensions = Extensions::new();
    extensions.insert(session);
    ProviderSet::new(providers, Routes::new(Fetch::Sequential)).with_extensions(extensions)
}

/// A set holding only `id`, routed for `cap`. The adapter is not initialized,
/// so a missing key surfaces from the call that needs it.
#[cfg(feature = "fred")]
pub(crate) fn solo_set(id: Provider, cap: Capability) -> Result<ProviderSet> {
    let adapter =
        build::factory_for(super::REGISTRY, id)?(&ClientConfig::default(), &mut Extensions::new())?;
    Ok(ProviderSet::new(
        vec![adapter],
        Routes::new(Fetch::Sequential).route(cap, [id]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn built(ids: &[Provider]) -> Result<ProviderSet> {
        build_providers(
            ids,
            Vec::new(),
            &ClientConfig::default(),
            Routes::new(Fetch::Sequential),
            super::super::REGISTRY,
        )
        .await
    }

    #[tokio::test]
    async fn default_registry_injects_edgar_once() {
        let injected = built(&[Provider::Yahoo]).await.unwrap();
        assert!(injected.adapter(Provider::Edgar).is_some());
        let explicit = built(&[Provider::Yahoo, Provider::Edgar]).await.unwrap();
        assert!(explicit.adapter(Provider::Edgar).is_some());
    }

    #[cfg(feature = "fred")]
    #[tokio::test]
    async fn default_registry_injects_fred() {
        let set = built(&[Provider::Yahoo]).await.unwrap();
        assert!(set.adapter(Provider::Fred).is_some());
    }

    #[cfg(feature = "fred")]
    #[tokio::test]
    async fn shared_yahoo_set_serves_release_dates_through_its_fred() {
        use finance_query_base::support::keys::ScopedKey;
        use std::time::Duration;

        let mut server = mockito::Server::new_async().await;
        let _releases = server
            .mock("GET", "/fred/releases/dates")
            .match_query(mockito::Matcher::Any)
            .with_body(
                r#"{"release_dates":[{"release_id":10,"release_name":"CPI","date":"2099-01-01"}]}"#,
            )
            .create_async()
            .await;
        let mut key = ScopedKey::new("k".into(), Duration::from_secs(5));
        key.base_url = Some(server.url());
        let set = shared_yahoo_set(Arc::new(LazySession::new(ClientConfig::default())))
            .with_api_keys([("fred", key)].into());

        let releases = set.economic_release_dates().await.unwrap();

        assert_eq!(releases[0].release_id, 10);
    }

    #[cfg(feature = "fred")]
    #[test]
    fn solo_set_holds_only_the_requested_provider() {
        let set = solo_set(Provider::Fred, Capability::ECONOMIC).unwrap();
        assert!(set.adapter(Provider::Fred).is_some());
        assert!(set.adapter(Provider::Yahoo).is_none());
    }
}
