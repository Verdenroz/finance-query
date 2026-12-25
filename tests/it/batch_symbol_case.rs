//! Batch handles key results by the symbol as the caller spelled it.

use std::sync::Arc;

use finance_query::{Capability, Interval, Provider, ProviderAdapter, ProviderCore, Providers};

struct UpperCaseSparks;

impl ProviderCore for UpperCaseSparks {
    fn id(&self) -> Provider {
        Provider::custom("upper-sparks")
    }
}

#[finance_query::async_trait]
impl finance_query::ChartProvider for UpperCaseSparks {
    async fn fetch_chart(
        &self,
        _: &str,
        _: Interval,
        _: finance_query::TimeRange,
    ) -> finance_query::Result<finance_query::Chart> {
        Err(self.not_supported(finance_query::Operation::Chart))
    }

    async fn fetch_spark(
        &self,
        symbols: &[&str],
        _: Interval,
        _: finance_query::TimeRange,
    ) -> finance_query::Result<Vec<(String, finance_query::Spark)>> {
        Ok(symbols
            .iter()
            .map(|s| {
                let symbol = s.to_uppercase();
                let spark = finance_query::init!(finance_query::Spark {
                    symbol: symbol.clone(),
                    closes: vec![1.0],
                    ..Default::default()
                });
                (symbol, spark)
            })
            .collect())
    }
}

impl ProviderAdapter for UpperCaseSparks {
    fn as_chart(&self) -> Option<&dyn finance_query::ChartProvider> {
        Some(self)
    }
}

#[tokio::test]
async fn sparks_come_back_under_the_requested_spelling() {
    let providers = Providers::builder()
        .providers([])
        .with_adapter(Arc::new(UpperCaseSparks))
        .route(Capability::CHART, [Provider::custom("upper-sparks")])
        .build()
        .await
        .expect("builds");
    let tickers = providers.tickers(["aapl"]).build().await.expect("builds");

    let sparks = tickers
        .sparks(Interval::OneDay, finance_query::TimeRange::FiveDays)
        .await
        .unwrap();

    assert!(
        sparks.sparks.contains_key("aapl"),
        "{:?}",
        sparks.sparks.keys().collect::<Vec<_>>()
    );
    assert!(sparks.errors.is_empty());
}
