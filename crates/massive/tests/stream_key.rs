use finance_query_base::error::FinanceError;
use finance_query_massive::streaming::massive::TradeStream;

#[tokio::test]
async fn a_stream_without_a_key_reports_the_provider_unconfigured() {
    // SAFETY: this binary runs no other test, so nothing reads the environment concurrently.
    unsafe {
        std::env::remove_var("MASSIVE_API_KEY");
        std::env::remove_var("POLYGON_API_KEY");
    }

    let result = TradeStream::subscribe(["AAPL"]).await;

    assert!(
        matches!(result, Err(FinanceError::ProviderNotConfigured { .. })),
        "{:?}",
        result.err()
    );
}
