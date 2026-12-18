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
        let phase = match symbol {
            "SOL-USD" | "ALT" => 1.0,
            _ => 0.0,
        };
        // Two years of daily bars: weekday sessions opening at 14:30 UTC, and
        // crypto every day at midnight (day 0 is a Thursday).
        let timestamps: Vec<i64> = match symbol {
            "OPEN" => (0..730)
                .filter(|day| (day + 3) % 7 < 5)
                .map(|day| day * 86_400 + 52_200)
                .collect(),
            "MIDNIGHT-USD" => (0..730).map(|day| day * 86_400).collect(),
            _ => (0..60).map(|hour| hour * 3600).collect(),
        };
        let candles: Vec<Candle> = timestamps
            .into_iter()
            .enumerate()
            .map(|(i, timestamp)| {
                let p = 100.0 + (i as f64 * 0.7 + phase).sin() * 5.0;
                serde_json::from_value(serde_json::json!({
                    "timestamp": timestamp,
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
            "BTC-USD" | "ETH-USD" | "SOL-USD" | "MIDNIGHT-USD" => Some(QuoteType::Cryptocurrency),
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
        .route(Capability::CORPORATE, [Provider::custom("bars")])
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

fn volatility_at(curve: &[finance_query::backtesting::EquityPoint], bars_per_year: f64) -> f64 {
    let returns: Vec<f64> = curve
        .windows(2)
        .map(|w| w[1].equity / w[0].equity - 1.0)
        .collect();
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0);
    (variance * bars_per_year).sqrt()
}

async fn portfolio_of(
    symbols: [&str; 2],
) -> finance_query::backtesting::portfolio::PortfolioResult {
    portfolio_at(symbols, Interval::OneHour).await
}

async fn portfolio_at(
    symbols: [&str; 2],
    interval: Interval,
) -> finance_query::backtesting::portfolio::PortfolioResult {
    providers()
        .await
        .tickers(symbols)
        .build()
        .await
        .expect("builds")
        .backtest(interval, TimeRange::TwoYears, None, |_| {
            SmaCrossover::new(3, 8)
        })
        .await
        .expect("runs")
        .result
}

#[tokio::test]
async fn a_mixed_portfolio_annualizes_each_symbol_on_its_calendar() {
    let result = portfolio_of(["ACME", "BTC-USD"]).await;

    assert_eq!(result.symbols["ACME"].config.bars_per_year, 1_638.0);
    assert_eq!(result.symbols["BTC-USD"].config.bars_per_year, 8_760.0);
    let volatility = result
        .portfolio_metrics
        .annualized_volatility
        .expect("moves");
    let expected = volatility_at(&result.portfolio_equity_curve, 8_760.0);
    assert!(
        (volatility - expected).abs() < 1e-12,
        "{volatility} vs {expected}"
    );
}

#[tokio::test]
async fn a_portfolio_whose_bars_interleave_annualizes_on_its_own_timeline() {
    let result = portfolio_at(["OPEN", "MIDNIGHT-USD"], Interval::OneDay).await;

    let curve = &result.portfolio_equity_curve;
    // 522 sessions and 730 crypto days on distinct timestamps, over 729.6 days.
    assert_eq!(curve.len(), 1_252);
    let years =
        (curve[curve.len() - 1].timestamp - curve[0].timestamp) as f64 / (365.25 * 86_400.0);
    let bars_per_year = 1_251.0 / years;
    assert!((626.0..627.0).contains(&bars_per_year), "{bars_per_year}");
    let volatility = result
        .portfolio_metrics
        .annualized_volatility
        .expect("moves");
    let expected = volatility_at(curve, bars_per_year);
    assert!(
        (volatility - expected).abs() < 1e-12,
        "{volatility} vs {expected}"
    );
}

#[tokio::test]
async fn a_portfolio_on_one_calendar_annualizes_on_it() {
    let result = portfolio_of(["BTC-USD", "ETH-USD"]).await;

    let volatility = result
        .portfolio_metrics
        .annualized_volatility
        .expect("moves");
    let expected = volatility_at(&result.portfolio_equity_curve, 8_760.0);
    assert!(
        (volatility - expected).abs() < 1e-12,
        "{volatility} vs {expected}"
    );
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

async fn tracking_error(symbol: &str, benchmark: &str, config: Option<BacktestConfig>) -> f64 {
    let ticker = providers()
        .await
        .ticker(symbol)
        .build()
        .await
        .expect("builds");
    let result = ticker
        .backtest_with_benchmark(
            SmaCrossover::new(3, 8),
            Interval::OneDay,
            TimeRange::OneYear,
            config,
            benchmark,
        )
        .await
        .expect("runs");
    result
        .benchmark
        .and_then(|b| b.tracking_error)
        .expect("paired")
}

fn on(bars_per_year: f64) -> Option<BacktestConfig> {
    Some(
        BacktestConfig::builder()
            .bars_per_year(bars_per_year)
            .build()
            .unwrap(),
    )
}

#[tokio::test]
async fn paired_metrics_annualize_on_the_sparser_calendar() {
    for (symbol, benchmark, paired) in [
        ("SOL-USD", "ACME", 252.0),
        ("ALT", "ACME", 252.0),
        ("SOL-USD", "ETH-USD", 365.0),
    ] {
        let default = tracking_error(symbol, benchmark, None).await;
        let expected = tracking_error(symbol, benchmark, on(paired)).await;
        assert_eq!(default, expected, "{symbol} against {benchmark}");
    }
}

#[cfg(feature = "risk")]
#[tokio::test]
async fn paired_risk_annualizes_on_the_sparser_calendar() {
    let providers = providers().await;
    let tracking_error = |symbol: &'static str, benchmark: &'static str| {
        let providers = &providers;
        async move {
            let ticker = providers.ticker(symbol).build().await.expect("builds");
            let summary = ticker
                .risk(Interval::OneDay, TimeRange::OneYear, Some(benchmark))
                .await
                .expect("computes");
            summary.tracking_error.expect("paired")
        }
    };

    let crypto_on_equity = tracking_error("SOL-USD", "ACME").await;
    assert_eq!(crypto_on_equity, tracking_error("ALT", "ACME").await);
    let ratio = tracking_error("SOL-USD", "ETH-USD").await / crypto_on_equity;
    assert!((ratio - (365.0_f64 / 252.0).sqrt()).abs() < 1e-9);
}
