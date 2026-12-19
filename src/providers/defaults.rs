//! The Yahoo-backed provider sets the handles build by default.

use std::sync::Arc;

use super::*;
use crate::error::Result;
use crate::models::discovery::reference::SymbolDetails;
use finance_query_base::support::config::ClientConfig;
use finance_query_yahoo::adapters::yahoo::session::LazySession;
use finance_query_yahoo::providers::yahoo::YahooProvider;

/// Fills the EDGAR-only fields of Yahoo's symbol details. A symbol EDGAR cannot
/// resolve, or EDGAR left uninitialized, keeps the Yahoo-only result.
fn edgar_details(
    symbol: String,
    mut details: SymbolDetails,
) -> futures::future::BoxFuture<'static, SymbolDetails> {
    Box::pin(async move {
        match finance_query_edgar::adapters::edgar::submissions_for_symbol(&symbol).await {
            Ok(subs) => {
                details.cik = subs.cik.map(|cik| format!("{cik:010}"));
                details.sic_code = subs.sic;
                details.sic_description = subs.sic_description;
            }
            Err(err) => {
                tracing::debug!(target: module_path!(), "no EDGAR submissions for {symbol}: {err}");
            }
        }
        details
    })
}

fn yahoo_provider(session: Arc<LazySession>) -> YahooProvider {
    YahooProvider::new(session).with_details_hook(edgar_details)
}

pub(crate) fn yahoo_factory(
    config: &ClientConfig,
    extensions: &mut Extensions,
) -> Result<Arc<dyn ProviderAdapter>> {
    let session = Arc::new(LazySession::new(config.clone()));
    extensions.insert(Arc::clone(&session));
    Ok(Arc::new(yahoo_provider(session)))
}

/// A set over an already-open Yahoo session, with the adapters
/// [`build_providers`] adds beside Yahoo: EDGAR for filings and the local
/// market calendar. FRED rides along uninitialized so `calendar()` can merge
/// release dates without requiring a key.
pub(crate) fn shared_yahoo_set(session: Arc<LazySession>) -> ProviderSet {
    #[allow(unused_mut)]
    let mut providers: Vec<Arc<dyn ProviderAdapter>> = vec![
        Arc::new(yahoo_provider(Arc::clone(&session))),
        Arc::new(finance_query_edgar::providers::edgar::EdgarProvider),
        Arc::new(market_calendar::LocalMarketCalendarProvider),
    ];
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

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn fetches_symbol_details_composed_with_live_edgar() {
        use finance_query_base::providers::DiscoveryProvider;

        let _ = finance_query_edgar::adapters::edgar::init("test@example.com");
        let provider = yahoo_provider(Arc::new(LazySession::new(ClientConfig::default())));
        let details = provider.fetch_symbol_details("AAPL").await.unwrap();
        assert_eq!(details.name.as_deref(), Some("Apple Inc."));
        assert_eq!(details.cik.as_deref(), Some("0000320193"));
        assert!(details.sic_description.is_some());
        assert!(details.list_date.is_none());
    }

    #[cfg(feature = "fred")]
    #[tokio::test]
    async fn default_registry_injects_fred() {
        let set = built(&[Provider::Yahoo]).await.unwrap();
        assert!(set.adapter(Provider::Fred).is_some());
    }

    #[test]
    fn shared_yahoo_set_carries_the_adapters_built_beside_yahoo() {
        let set = shared_yahoo_set(Arc::new(LazySession::new(ClientConfig::default())));
        assert!(set.adapter(Provider::Edgar).is_some());
        assert!(set.adapter(Provider::LocalMarketCalendar).is_some());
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
