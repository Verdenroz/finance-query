use custom_provider::{FixedRates, providers};
use finance_query::{Capability, ProviderAdapter};

#[tokio::test]
async fn forex_handle_reads_the_table() {
    let providers = providers(FixedRates::default().with_rate("eur", "usd", 1.08))
        .await
        .unwrap();
    let quote = providers.forex("EUR", "USD").quote().await.unwrap();
    assert_eq!(quote.symbol, "EURUSD");
    assert_eq!(quote.price, Some(1.08));
}

#[tokio::test]
async fn unknown_pair_is_an_error() {
    let providers = providers(FixedRates::default()).await.unwrap();
    assert!(providers.forex("EUR", "JPY").quote().await.is_err());
}

#[test]
fn capabilities_follow_the_accessors() {
    assert_eq!(FixedRates::default().capabilities(), Capability::FOREX);
}
