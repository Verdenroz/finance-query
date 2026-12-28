use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use finance_query::{
    Capability, Chart, ErrorCategory, FinanceError, Interval, Provider, ProviderAdapter,
    ProviderCore, Providers, Quote, QuoteSummaryResponse, Tickers, TimeRange, format::Raw,
};

struct Flaky {
    failures: usize,
    error: fn() -> FinanceError,
    calls: AtomicUsize,
}

impl Flaky {
    fn failing(failures: usize, error: fn() -> FinanceError) -> Arc<Self> {
        Arc::new(Self {
            failures,
            error,
            calls: AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn answer(&self) -> finance_query::Result<()> {
        if self.calls.fetch_add(1, Ordering::SeqCst) < self.failures {
            return Err((self.error)());
        }
        Ok(())
    }
}

impl ProviderCore for Flaky {
    fn id(&self) -> Provider {
        Provider::custom("flaky")
    }
}

#[finance_query::async_trait]
impl finance_query::QuoteProvider for Flaky {
    async fn fetch_quote(&self, symbol: &str) -> finance_query::Result<QuoteSummaryResponse> {
        self.answer()?;
        Ok(finance_query::init!(QuoteSummaryResponse {
            symbol: symbol.into(),
            ..Default::default()
        }))
    }
}

#[finance_query::async_trait]
impl finance_query::ChartProvider for Flaky {
    async fn fetch_chart(
        &self,
        symbol: &str,
        _: Interval,
        _: TimeRange,
    ) -> finance_query::Result<Chart> {
        self.answer()?;
        Ok(finance_query::init!(Chart {
            symbol: symbol.into(),
            ..Default::default()
        }))
    }
}

impl ProviderAdapter for Flaky {
    fn as_quote(&self) -> Option<&dyn finance_query::QuoteProvider> {
        Some(self)
    }

    fn as_chart(&self) -> Option<&dyn finance_query::ChartProvider> {
        Some(self)
    }
}

async fn tickers(provider: &Arc<Flaky>) -> Tickers {
    Providers::builder()
        .providers([])
        .with_adapter(Arc::clone(provider) as _)
        .route(Capability::QUOTE, [Provider::custom("flaky")])
        .route(Capability::CHART, [Provider::custom("flaky")])
        .build()
        .await
        .expect("builds")
        .tickers(["AAPL"])
        .build()
        .await
        .expect("builds")
}

async fn quote(tickers: &Tickers, symbol: &str) -> finance_query::Result<Quote<Raw>> {
    tickers.quote(symbol).await
}

async fn chart(tickers: &Tickers, symbol: &str) -> finance_query::Result<Chart> {
    tickers
        .chart(symbol, Interval::OneDay, TimeRange::OneMonth)
        .await
}

fn rate_limited() -> FinanceError {
    FinanceError::rate_limited(None)
}

fn server_error() -> FinanceError {
    FinanceError::server(503, "unavailable")
}

fn not_found() -> FinanceError {
    FinanceError::symbol_not_found("AAPL", "no such symbol")
}

#[tokio::test]
async fn quote_keeps_the_category_of_a_failed_symbol() {
    for (error, category) in [
        (
            rate_limited as fn() -> FinanceError,
            ErrorCategory::RateLimit,
        ),
        (server_error, ErrorCategory::Server),
    ] {
        let tickers = tickers(&Flaky::failing(usize::MAX, error)).await;
        let err = quote(&tickers, "AAPL").await.expect_err("always fails");
        assert_eq!(err.category(), category, "got {err:?}");
    }
}

#[tokio::test]
async fn chart_keeps_the_category_of_a_failed_symbol() {
    for (error, category) in [
        (
            rate_limited as fn() -> FinanceError,
            ErrorCategory::RateLimit,
        ),
        (server_error, ErrorCategory::Server),
    ] {
        let tickers = tickers(&Flaky::failing(usize::MAX, error)).await;
        let err = chart(&tickers, "AAPL").await.expect_err("always fails");
        assert_eq!(err.category(), category, "got {err:?}");
    }
}

#[tokio::test]
async fn quote_caches_a_symbol_that_recovers_on_its_own() {
    let provider = Flaky::failing(1, server_error);
    let tickers = tickers(&provider).await;

    assert_eq!(quote(&tickers, "aapl").await.unwrap().symbol, "AAPL");
    assert_eq!(quote(&tickers, "AAPL").await.unwrap().symbol, "AAPL");
    assert_eq!(provider.calls(), 2);
}

#[tokio::test]
async fn chart_caches_a_symbol_that_recovers_on_its_own() {
    let provider = Flaky::failing(1, server_error);
    let tickers = tickers(&provider).await;

    let first = chart(&tickers, "aapl").await.unwrap();
    assert_eq!(first.symbol, "AAPL");
    assert_eq!(first.interval, Some(Interval::OneDay));
    assert_eq!(chart(&tickers, "AAPL").await.unwrap().symbol, "AAPL");
    assert_eq!(provider.calls(), 2);
}

#[tokio::test]
async fn quote_asks_once_for_a_symbol_that_is_not_found() {
    let provider = Flaky::failing(usize::MAX, not_found);
    let tickers = tickers(&provider).await;

    let err = quote(&tickers, "AAPL").await.expect_err("not found");
    assert!(
        matches!(err, FinanceError::SymbolNotFound { .. }),
        "got {err:?}"
    );
    assert_eq!(provider.calls(), 1);

    let err = quote(&tickers, "MSFT").await.expect_err("not requested");
    assert!(
        matches!(err, FinanceError::SymbolNotFound { .. }),
        "got {err:?}"
    );
    assert_eq!(provider.calls(), 2);
}

#[tokio::test]
async fn chart_asks_once_for_a_symbol_that_is_not_found() {
    let provider = Flaky::failing(usize::MAX, not_found);
    let tickers = tickers(&provider).await;

    let err = chart(&tickers, "AAPL").await.expect_err("not found");
    assert!(
        matches!(err, FinanceError::SymbolNotFound { .. }),
        "got {err:?}"
    );
    assert_eq!(provider.calls(), 1);

    let err = chart(&tickers, "MSFT").await.expect_err("not requested");
    assert!(
        matches!(err, FinanceError::SymbolNotFound { .. }),
        "got {err:?}"
    );
    assert_eq!(provider.calls(), 2);
}

async fn logo_tickers(server: &mockito::ServerGuard, provider: &Arc<Flaky>) -> Tickers {
    Providers::builder()
        .endpoint(Provider::Yahoo, server.url())
        .with_adapter(Arc::clone(provider) as _)
        .route(Capability::QUOTE, [Provider::custom("flaky")])
        .build()
        .await
        .expect("builds")
        .tickers(["aapl"])
        .logo()
        .build()
        .await
        .expect("builds")
}

async fn mock_logos(server: &mut mockito::ServerGuard) {
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    server
        .mock("GET", "/v7/finance/quote")
        .match_query(mockito::Matcher::Any)
        .with_body(
            serde_json::json!({"quoteResponse": {"result": [
                {"symbol": "AAPL", "logoUrl": "https://logo.test/aapl.png"}
            ], "error": null}})
            .to_string(),
        )
        .create_async()
        .await;
}

#[tokio::test]
async fn per_symbol_quotes_keep_the_logo_of_another_spelling() {
    let mut server = mockito::Server::new_async().await;
    mock_logos(&mut server).await;
    let tickers = logo_tickers(&server, &Flaky::failing(0, server_error)).await;

    let response = tickers.quotes().await.expect("quotes");

    assert_eq!(
        response.quotes["aapl"].logo_url.as_deref(),
        Some("https://logo.test/aapl.png"),
        "{:?}",
        response.errors
    );
}

#[tokio::test]
async fn a_refetched_quote_keeps_the_logo_of_another_spelling() {
    let mut server = mockito::Server::new_async().await;
    mock_logos(&mut server).await;
    let provider = Flaky::failing(1, server_error);
    let tickers = logo_tickers(&server, &provider).await;

    let quote = quote(&tickers, "aapl").await.expect("refetch succeeds");

    assert_eq!(provider.calls(), 2);
    assert_eq!(
        quote.logo_url.as_deref(),
        Some("https://logo.test/aapl.png")
    );
}

async fn case_folding_yahoo(server: &mut mockito::ServerGuard) -> Tickers {
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    server
        .mock("GET", "/v7/finance/quote")
        .match_query(mockito::Matcher::UrlEncoded(
            "symbols".into(),
            "AApL,TpC,TPC".into(),
        ))
        .with_body(
            serde_json::json!({"quoteResponse": {
                "result": [{"symbol": "AAPL"}, {"symbol": "TPC"}],
                "error": null
            }})
            .to_string(),
        )
        .create_async()
        .await;
    let spark = |symbol: &str| {
        serde_json::json!({"symbol": symbol, "response": [{
            "meta": {"symbol": symbol},
            "timestamp": [1705276800],
            "indicators": {"quote": [{"close": [1.5]}]}
        }]})
    };
    server
        .mock("GET", "/v7/finance/spark")
        .match_query(mockito::Matcher::UrlEncoded(
            "symbols".into(),
            "AApL,TpC,TPC".into(),
        ))
        .with_body(
            serde_json::json!({"spark": {"result": [spark("AAPL"), spark("TPC")], "error": null}})
                .to_string(),
        )
        .create_async()
        .await;
    Providers::builder()
        .providers([Provider::Yahoo])
        .endpoint(Provider::Yahoo, server.url())
        .build()
        .await
        .expect("builds")
        .tickers(["AApL", "TpC", "TPC"])
        .build()
        .await
        .expect("builds")
}

#[tokio::test]
async fn a_case_folded_quote_echo_answers_the_spelling_asked() {
    let mut server = mockito::Server::new_async().await;
    let tickers = case_folding_yahoo(&mut server).await;

    let response = tickers.quotes().await.expect("quotes");

    let quotes: Vec<_> = response.quotes.keys().collect();
    let errors: Vec<_> = response.errors.keys().collect();
    assert_eq!(quotes, ["AApL", "TPC"], "{:?}", response.errors);
    assert_eq!(errors, ["TpC"]);
}

#[tokio::test]
async fn a_case_folded_spark_echo_answers_the_spelling_asked() {
    let mut server = mockito::Server::new_async().await;
    let tickers = case_folding_yahoo(&mut server).await;

    let response = tickers
        .sparks(Interval::FiveMinutes, TimeRange::OneDay)
        .await
        .expect("sparks");

    let sparks: Vec<_> = response.sparks.keys().collect();
    let errors: Vec<_> = response.errors.keys().collect();
    assert_eq!(sparks, ["AApL", "TPC"], "{:?}", response.errors);
    assert_eq!(errors, ["TpC"]);
}
