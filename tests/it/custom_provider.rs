//! Registers a provider this crate does not build, the way a downstream crate
//! would: only `finance_query::` paths, no `async-trait` dependency of its own,
//! and no capability trait beyond what the provider actually serves.

use std::sync::Arc;

use finance_query::{
    Capability, ErrorCategory, Fetch, FinanceError, Provider, ProviderAdapter, ProviderCore,
    ProviderSet, Providers, Routes, SentimentLabel,
};

struct Canned;

impl ProviderCore for Canned {
    fn id(&self) -> Provider {
        Provider::custom("canned")
    }
}

#[finance_query::async_trait]
impl finance_query::FilingsProvider for Canned {
    async fn fetch_filings(
        &self,
        symbol: &str,
    ) -> finance_query::Result<finance_query::ProviderFilings> {
        serde_json::from_value(serde_json::json!({
            "symbol": symbol,
            "filings": [],
        }))
        .map_err(|e| FinanceError::response_structure("filings", e.to_string()))
    }
}

impl ProviderAdapter for Canned {
    fn as_filings(&self) -> Option<&dyn finance_query::FilingsProvider> {
        Some(self)
    }
}

fn canned() -> Arc<dyn ProviderAdapter> {
    Arc::new(Canned)
}

#[tokio::test]
async fn a_registered_adapter_serves_its_routed_capability() {
    let providers = Providers::builder()
        .providers([])
        .with_adapter(canned())
        .route(Capability::FILINGS, [Provider::custom("canned")])
        .build()
        .await
        .expect("builds");

    let filings = providers
        .filings("AAPL")
        .get()
        .await
        .expect("the custom adapter serves FILINGS");
    assert!(filings.filings.is_empty());
}

#[tokio::test]
async fn health_reports_the_custom_identity() {
    let providers = Providers::builder()
        .providers([])
        .with_adapter(canned())
        .route(Capability::FILINGS, [Provider::custom("canned")])
        .build()
        .await
        .expect("builds");

    let ids: Vec<Provider> = providers.health().into_iter().map(|h| h.provider).collect();
    assert!(
        ids.contains(&Provider::custom("canned")),
        "custom provider should report under its own id, got {ids:?}"
    );
}

#[tokio::test]
async fn routing_to_an_unregistered_id_fails_at_build() {
    let err = Providers::builder()
        .providers([])
        .route(Capability::FILINGS, [Provider::custom("absent")])
        .build()
        .await
        .expect_err("an unregistered route is a build error");
    assert!(
        matches!(err, FinanceError::ProviderNotRegistered { provider, .. } if provider == Provider::custom("absent")),
        "got {err:?}"
    );
}

#[tokio::test]
async fn a_custom_id_may_not_shadow_a_built_in_alias() {
    struct Alias;
    impl ProviderCore for Alias {
        fn id(&self) -> Provider {
            Provider::custom("polygon")
        }
    }
    impl ProviderAdapter for Alias {}

    let err = Providers::builder()
        .providers([])
        .with_adapter(Arc::new(Alias))
        .build()
        .await
        .expect_err("an alias of a built-in id is rejected");
    assert!(
        matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "adapter"),
        "got {err:?}"
    );
}

#[tokio::test]
async fn a_custom_id_may_not_shadow_a_built_in() {
    struct Impostor;
    impl ProviderCore for Impostor {
        fn id(&self) -> Provider {
            Provider::custom("yahoo")
        }
    }
    impl ProviderAdapter for Impostor {}

    let err = Providers::builder()
        .providers([])
        .with_adapter(Arc::new(Impostor))
        .build()
        .await
        .expect_err("a colliding id is rejected");
    assert!(
        matches!(err, FinanceError::InvalidParameter { ref param, .. } if param == "adapter"),
        "got {err:?}"
    );
}

#[tokio::test]
async fn an_unserved_capability_names_the_custom_provider() {
    let providers = Providers::builder()
        .providers([])
        .with_adapter(canned())
        .route(Capability::CHART, [Provider::custom("canned")])
        .build()
        .await
        .expect("builds");

    let err = providers
        .ticker("AAPL")
        .build()
        .await
        .expect("ticker builds")
        .chart(
            finance_query::Interval::OneDay,
            finance_query::TimeRange::OneMonth,
        )
        .await
        .expect_err("the canned provider serves no chart");
    assert!(
        matches!(err, FinanceError::NotSupported { provider, .. } if provider == Provider::custom("canned")),
        "got {err:?}"
    );
}

#[tokio::test]
async fn a_hand_built_set_reaches_a_domain_handle() {
    let set = ProviderSet::new(
        vec![canned()],
        Routes::new(Fetch::Sequential).route(Capability::FILINGS, [Provider::custom("canned")]),
    );
    let providers = Providers::from_set(Arc::new(set));
    assert_eq!(providers.provider_set().health().len(), 1);

    let filings = providers.filings("MSFT").get().await.expect("serves");
    assert!(filings.filings.is_empty());
}

#[test]
fn routes_report_what_they_carry() {
    let routes =
        Routes::new(Fetch::Parallel).route(Capability::FILINGS, [Provider::custom("canned")]);
    assert_eq!(routes.fetch_mode(), Fetch::Parallel);
    assert_eq!(
        routes.providers_for(Capability::FILINGS),
        Some(&[Provider::custom("canned")][..])
    );
    assert_eq!(routes.providers_for(Capability::QUOTE), None);
}

struct CannedForex;

impl ProviderCore for CannedForex {
    fn id(&self) -> Provider {
        Provider::custom("canned-forex")
    }
}

#[finance_query::async_trait]
impl finance_query::ForexProvider for CannedForex {
    async fn fetch_forex_quote(
        &self,
        from: &str,
        to: &str,
    ) -> finance_query::Result<finance_query::ForexQuote> {
        serde_json::from_value(serde_json::json!({
            "symbol": format!("{from}{to}=X"),
            "price": 1.25,
        }))
        .map_err(|e| FinanceError::response_structure("forex", e.to_string()))
    }
}

impl ProviderAdapter for CannedForex {
    fn as_forex(&self) -> Option<&dyn finance_query::ForexProvider> {
        Some(self)
    }
}

#[tokio::test]
async fn forex_handle_reachable_with_no_builtin_forex_feature() {
    let providers = Providers::builder()
        .providers([])
        .with_adapter(Arc::new(CannedForex))
        .route(Capability::FOREX, [Provider::custom("canned-forex")])
        .build()
        .await
        .expect("builds");

    let quote = providers
        .forex("EUR", "USD")
        .quote()
        .await
        .expect("the custom adapter serves FOREX");
    assert_eq!(quote.price, Some(1.25));
    assert_eq!(quote.symbol, "EURUSD=X");
}

struct Scorer;

impl ProviderCore for Scorer {
    fn id(&self) -> Provider {
        Provider::custom("scorer")
    }
}

#[finance_query::async_trait]
impl finance_query::CorporateProvider for Scorer {
    async fn fetch_news(&self, _symbol: &str) -> finance_query::Result<Vec<finance_query::News>> {
        serde_json::from_value(serde_json::json!([{
            "title": "Record profits lift shares",
            "link": "https://example.com/a",
        }]))
        .map_err(|e| FinanceError::response_structure("news", e.to_string()))
    }

    async fn fetch_events(
        &self,
        _symbol: &str,
    ) -> finance_query::Result<finance_query::ChartEvents> {
        Ok(finance_query::ChartEvents::default())
    }

    async fn fetch_symbol_sentiment(
        &self,
        symbol: &str,
    ) -> finance_query::Result<finance_query::SymbolSentiment> {
        Ok(finance_query::init!(finance_query::SymbolSentiment {
            score: Some(0.25),
            label: (symbol == "AAPL").then_some(SentimentLabel::Bullish),
        }))
    }
}

impl ProviderAdapter for Scorer {
    fn as_corporate(&self) -> Option<&dyn finance_query::CorporateProvider> {
        Some(self)
    }
}

#[tokio::test]
async fn a_custom_provider_answers_the_symbol_sentiment_handle() {
    let providers = Providers::builder()
        .providers([])
        .with_adapter(Arc::new(Scorer))
        .route(Capability::CORPORATE, [Provider::custom("scorer")])
        .build()
        .await
        .expect("builds");

    let sentiment = providers
        .ticker("AAPL")
        .build()
        .await
        .expect("builds")
        .symbol_sentiment()
        .await
        .expect("the custom adapter serves CORPORATE");
    assert_eq!(sentiment.score, Some(0.25));
    assert_eq!(sentiment.label, Some(SentimentLabel::Bullish));
}

#[cfg(feature = "sentiment")]
#[tokio::test]
async fn batch_news_scores_headlines_like_a_single_ticker() {
    let providers = Providers::builder()
        .providers([])
        .with_adapter(Arc::new(Scorer))
        .route(Capability::CORPORATE, [Provider::custom("scorer")])
        .build()
        .await
        .expect("builds");

    let single = providers
        .ticker("AAPL")
        .build()
        .await
        .expect("builds")
        .news()
        .await
        .unwrap();
    let batch = providers
        .tickers(["AAPL"])
        .build()
        .await
        .expect("builds")
        .news()
        .await
        .unwrap();

    assert!(single[0].sentiment.is_some());
    assert_eq!(batch.news["AAPL"][0].sentiment, single[0].sentiment);
}

#[test]
fn an_adapter_with_its_own_client_builds_transport_and_parse_errors() {
    let transport = FinanceError::http(std::io::Error::other("connection reset"));
    assert_eq!(transport.provider(), None);
    assert_eq!(transport.category(), ErrorCategory::Network);
    assert!(transport.is_retriable());
    assert_eq!(transport.retry_after(), None);

    let parse = FinanceError::json(std::io::Error::other("expected value at line 1"))
        .with_provider(Provider::custom("fixed-rates"));
    assert_eq!(parse.provider(), Some(Provider::custom("fixed-rates")));
    assert_eq!(parse.category(), ErrorCategory::Parsing);
    assert!(!parse.is_retriable());
    assert_eq!(parse.retry_after(), None);
}
