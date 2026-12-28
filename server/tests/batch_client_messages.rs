use std::sync::Arc;

use finance_query::{
    Capability, FinanceError, Provider, ProviderAdapter, ProviderCore, Providers,
    QuoteSummaryResponse,
};
use finance_query_server::graphql::error::client_message;
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};

fn refused() -> FinanceError {
    FinanceError::authentication_failed("FMP API key missing. Call fmp::init(key) first")
        .with_provider(Provider::Fmp)
}

struct RefusesBad;

impl ProviderCore for RefusesBad {
    fn id(&self) -> Provider {
        Provider::custom("refuses-bad")
    }
}

#[finance_query::async_trait]
impl finance_query::QuoteProvider for RefusesBad {
    async fn fetch_quote(&self, symbol: &str) -> finance_query::Result<QuoteSummaryResponse> {
        if symbol == "BAD" {
            return Err(refused());
        }
        Ok(finance_query::init!(QuoteSummaryResponse {
            symbol: symbol.into(),
            ..Default::default()
        }))
    }
}

impl ProviderAdapter for RefusesBad {
    fn as_quote(&self) -> Option<&dyn finance_query::QuoteProvider> {
        Some(self)
    }
}

#[tokio::test]
async fn batch_errors_carry_the_client_message() {
    let providers = Arc::new(
        Providers::builder()
            .providers([])
            .with_adapter(Arc::new(RefusesBad))
            .route(Capability::QUOTE, [Provider::custom("refuses-bad")])
            .build()
            .await
            .unwrap(),
    );
    graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::clone(&providers),
    });
    let tickers = providers.tickers(["AAPL", "BAD"]).build().await.unwrap();

    let response = tickers.quotes().await.unwrap();

    assert!(response.quotes.contains_key("AAPL"));
    assert_eq!(response.errors["BAD"].message, client_message(&refused()));
}
