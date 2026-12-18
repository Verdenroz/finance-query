#![cfg(feature = "backtesting")]

use std::sync::Arc;

use finance_query::backtesting::{BacktestConfig, SmaCrossover};
use finance_query::{
    Candle, Capability, Chart, Interval, Provider, ProviderAdapter, ProviderCore, Providers,
    TimeRange,
};

struct Bars;

impl ProviderCore for Bars {
    fn id(&self) -> Provider {
        Provider::custom("bars")
    }
}

#[finance_query::async_trait]
impl finance_query::ChartProvider for Bars {
    async fn fetch_chart(
        &self,
        symbol: &str,
        interval: Interval,
        range: TimeRange,
    ) -> finance_query::Result<Chart> {
        if symbol == "MISSING" {
            return Err(finance_query::FinanceError::server(502, "no bars"));
        }
        let candles: Vec<Candle> = (0..60)
            .map(|i| {
                let p = 100.0 + (i as f64 * 0.7).sin() * 5.0;
                serde_json::from_value(serde_json::json!({
                    "timestamp": i * 3600,
                    "open": p,
                    "high": p,
                    "low": p,
                    "close": p,
                    "volume": 1000,
                }))
                .unwrap()
            })
            .collect();
        let mut chart = Chart::default();
        chart.symbol = symbol.to_string();
        chart.candles = candles;
        chart.interval = Some(interval);
        chart.range = Some(range);
        Ok(chart)
    }
}

impl ProviderAdapter for Bars {
    fn as_chart(&self) -> Option<&dyn finance_query::ChartProvider> {
        Some(self)
    }
}

async fn providers() -> Providers {
    Providers::builder()
        .providers([])
        .with_adapter(Arc::new(Bars))
        .route(Capability::CHART, [Provider::custom("bars")])
        .build()
        .await
        .expect("builds")
}

#[tokio::test]
async fn an_hourly_backtest_without_config_annualizes_on_hourly_bars() {
    let ticker = providers()
        .await
        .ticker("ACME")
        .build()
        .await
        .expect("builds");

    let result = ticker
        .backtest(
            SmaCrossover::new(3, 8),
            Interval::OneHour,
            TimeRange::OneMonth,
            None,
        )
        .await
        .expect("runs");

    assert_eq!(
        result.config.bars_per_year,
        Interval::OneHour.bars_per_year()
    );
}

#[tokio::test]
async fn an_explicit_config_keeps_its_bars_per_year() {
    let ticker = providers()
        .await
        .ticker("ACME")
        .build()
        .await
        .expect("builds");
    let config = BacktestConfig::builder()
        .bars_per_year(252.0)
        .build()
        .unwrap();

    let result = ticker
        .backtest(
            SmaCrossover::new(3, 8),
            Interval::OneHour,
            TimeRange::OneMonth,
            Some(config),
        )
        .await
        .expect("runs");

    assert_eq!(result.config.bars_per_year, 252.0);
}

#[tokio::test]
async fn an_hourly_portfolio_backtest_without_config_annualizes_on_hourly_bars() {
    let tickers = providers()
        .await
        .tickers(["ACME", "WIDG"])
        .build()
        .await
        .expect("builds");

    let response = tickers
        .backtest(Interval::OneHour, TimeRange::OneMonth, None, |_| {
            SmaCrossover::new(3, 8)
        })
        .await
        .expect("runs");

    assert!(response.errors.is_empty());
    assert!(!response.result.symbols.is_empty());
    for symbol in response.result.symbols.values() {
        assert_eq!(
            symbol.config.bars_per_year,
            Interval::OneHour.bars_per_year()
        );
    }
}

#[tokio::test]
async fn a_benchmark_chart_comes_from_the_same_provider_set() {
    let ticker = providers()
        .await
        .ticker("ACME")
        .build()
        .await
        .expect("builds");

    let result = ticker
        .backtest_with_benchmark(
            SmaCrossover::new(3, 8),
            Interval::OneHour,
            TimeRange::OneMonth,
            None,
            "WIDG",
        )
        .await
        .expect("runs");

    assert!(result.benchmark.is_some());
}

#[tokio::test]
async fn a_failed_benchmark_fetch_names_the_benchmark() {
    let ticker = providers()
        .await
        .ticker("ACME")
        .build()
        .await
        .expect("builds");

    let err = ticker
        .backtest_with_benchmark(
            SmaCrossover::new(3, 8),
            Interval::OneHour,
            TimeRange::OneMonth,
            None,
            "MISSING",
        )
        .await
        .unwrap_err();

    assert!(err.to_string().contains("MISSING"), "{err}");
}
