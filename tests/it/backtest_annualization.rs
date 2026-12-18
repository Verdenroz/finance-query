#![cfg(feature = "backtesting")]

use std::sync::Arc;

use finance_query::backtesting::{BacktestConfig, SmaCrossover};
use finance_query::{
    Candle, Capability, Chart, Interval, Provider, ProviderAdapter, ProviderCore, Providers,
    QuoteType, TimeRange,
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
        chart.meta.instrument_type = match symbol {
            "BTC-USD" => Some(QuoteType::Cryptocurrency),
            "EURUSD=X" => Some(QuoteType::Currency),
            _ => Some(QuoteType::Equity),
        };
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

    let result = tickers
        .backtest(Interval::OneHour, TimeRange::OneMonth, None, |_| {
            SmaCrossover::new(3, 8)
        })
        .await
        .expect("runs");

    assert!(!result.symbols.is_empty());
    for symbol in result.symbols.values() {
        assert_eq!(
            symbol.config.bars_per_year,
            Interval::OneHour.bars_per_year()
        );
    }
}

#[tokio::test]
async fn crypto_and_currency_backtests_annualize_on_their_own_calendars() {
    let providers = providers().await;
    for (symbol, bars_per_year) in [("BTC-USD", 8_760.0), ("EURUSD=X", 6_240.0)] {
        let ticker = providers.ticker(symbol).build().await.expect("builds");
        let result = ticker
            .backtest(
                SmaCrossover::new(3, 8),
                Interval::OneHour,
                TimeRange::OneMonth,
                None,
            )
            .await
            .expect("runs");

        assert_eq!(result.config.bars_per_year, bars_per_year, "{symbol}");
    }
}

#[tokio::test]
async fn a_portfolio_holding_crypto_annualizes_on_the_crypto_calendar() {
    let tickers = providers()
        .await
        .tickers(["ACME", "BTC-USD"])
        .build()
        .await
        .expect("builds");

    let result = tickers
        .backtest(Interval::OneHour, TimeRange::OneMonth, None, |_| {
            SmaCrossover::new(3, 8)
        })
        .await
        .expect("runs");

    for symbol in result.symbols.values() {
        assert_eq!(symbol.config.bars_per_year, 8_760.0);
    }
}

#[cfg(feature = "risk")]
#[tokio::test]
async fn crypto_risk_annualizes_on_the_crypto_calendar() {
    let providers = providers().await;
    let sharpe = |symbol: &'static str| {
        let providers = &providers;
        async move {
            let ticker = providers.ticker(symbol).build().await.expect("builds");
            let summary = ticker
                .risk(Interval::OneHour, TimeRange::OneMonth, None)
                .await
                .expect("computes");
            summary.sharpe_ratio.expect("defined")
        }
    };

    let ratio = sharpe("BTC-USD").await / sharpe("ACME").await;
    assert!((ratio - (8_760.0_f64 / 1_638.0).sqrt()).abs() < 1e-9);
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
    assert!(
        result.diagnostics.iter().all(|d| !d.contains("dividend")),
        "{:?}",
        result.diagnostics
    );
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
