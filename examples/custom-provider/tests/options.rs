use std::sync::Arc;

use custom_provider::{DESK_ID, DESK_ORIGIN, RateDesk};
use finance_query::{Capability, FinanceError, Provider, ProviderOptions, Providers};

fn desk_builder(desk: &Arc<RateDesk>) -> finance_query::ProvidersBuilder {
    Providers::builder()
        .with_adapter(desk.clone())
        .route(Capability::FOREX, [Provider::custom(DESK_ID)])
}

#[tokio::test]
async fn desk_reads_its_key_endpoint_and_budget() {
    let desk = Arc::new(RateDesk::default());
    let providers = desk_builder(&desk)
        .api_key(Provider::custom(DESK_ID), "secret")
        .endpoint(Provider::custom(DESK_ID), "https://eu.rates.example")
        .requests_per_minute(Provider::custom(DESK_ID), 30)
        .build()
        .await
        .unwrap();
    providers.forex("EUR", "USD").quote().await.unwrap();
    let requests = desk.requests();
    assert_eq!(requests[0].0, "https://eu.rates.example/EURUSD");
    assert_eq!(requests[0].1.api_key.as_deref(), Some("secret"));
    assert_eq!(requests[0].1.requests_per_minute, Some(30));
}

#[tokio::test]
async fn desk_falls_back_to_its_default_origin() {
    let desk = Arc::new(RateDesk::default());
    let providers = desk_builder(&desk)
        .api_key(Provider::custom(DESK_ID), "secret")
        .build()
        .await
        .unwrap();
    providers.forex("EUR", "USD").quote().await.unwrap();
    assert_eq!(desk.requests()[0].0, format!("{DESK_ORIGIN}/EURUSD"));
}

#[tokio::test]
async fn desk_without_a_key_fails_authentication() {
    let desk = Arc::new(RateDesk::default());
    let providers = desk_builder(&desk).build().await.unwrap();
    assert!(matches!(
        providers.forex("EUR", "USD").quote().await,
        Err(FinanceError::AuthenticationFailed { .. })
    ));
}

#[tokio::test]
async fn desk_takes_an_endpoint_without_a_key() {
    let desk = Arc::new(RateDesk::default());
    let built = desk_builder(&desk)
        .endpoint(Provider::custom(DESK_ID), "https://eu.rates.example")
        .requests_per_minute(Provider::custom(DESK_ID), 30)
        .build()
        .await;
    assert!(built.is_ok());
}

#[test]
fn options_are_empty_outside_a_fetch() {
    assert_eq!(
        ProviderOptions::current(Provider::custom(DESK_ID)),
        ProviderOptions::default()
    );
}
