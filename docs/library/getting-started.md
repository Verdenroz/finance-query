# Getting started

!!! abstract "Cargo Docs"
    [docs.rs/finance-query](https://docs.rs/finance-query/latest/finance_query/)

## Installation

Add `finance-query` to your `Cargo.toml`:

```toml
[dependencies]
finance-query = "3"
tokio = { version = "1", features = ["full"] }
```

### Optional features

```toml
[dependencies]
finance-query = { version = "3", features = ["dataframe", "backtesting"] }
```

| Feature | Description |
|---------|-------------|
| `massive` | Massive API (5 req/sec free) |
| `fmp` | Financial Modeling Prep API (250 req/day free) |
| `alphavantage` | Alpha Vantage API (25 req/day free) |
| `coingecko` | CoinGecko cryptocurrency data (keyless, 30 req/min) |
| `fred` | FRED macro-economic data and US Treasury yield curve (120 req/min, free API key) |
| `worldbank` | World Bank Open Data global macro indicators (keyless) |
| `fiscaldata` | US Treasury FiscalData federal debt and interest statistics (keyless) |
| `bls` | BLS labor and inflation statistics (keyless v1, `BLS_API_KEY` upgrades to v2) |
| `frankfurter` | ECB reference exchange rates via Frankfurter (keyless forex) |
| `binance` | Binance public market data (keyless crypto quotes and OHLCV) |
| `kraken` | Kraken public market data (keyless crypto, US-accessible) |
| `defillama` | DefiLlama DeFi TVL, chain rankings and stablecoin supplies (keyless) |
| `finra` | FINRA daily short-sale volume (free, non-commercial use) |
| `secftd` | SEC fails-to-deliver flat files on the EDGAR adapter (keyless) |
| `openfigi` | OpenFIGI CUSIP/ISIN/SEDOL to ticker mapping (keyless) |
| `gdelt` | GDELT DOC 2.0 global news search (keyless) |
| `cftc` | CFTC Commitments of Traders futures positioning (keyless) |
| `nasdaq` | Nasdaq market-wide earnings, IPO, dividend and split calendars (keyless) |
| `wikipedia` | Wikipedia S&P 500 index-constituent table scraping (keyless) |
| `housetrades` | House of Representatives Periodic Transaction Report disclosures (keyless) |
| `senatetrades` | Senate Periodic Transaction Report disclosures (keyless, needs headless Chromium) |
| `dataframe` | Polars DataFrame integration for data analysis |
| `backtesting` | Strategy backtesting engine (includes `indicators`) |
| `indicators` | 44 technical indicators (auto-enabled with `backtesting`) |
| `risk` | Risk analytics: VaR, Sharpe/Sortino/Calmar, beta, drawdown |
| `sentiment` | Offline VADER sentiment scoring for news titles and transcripts (keyless) |
| `translation` | Translate human-readable response fields (built-in dictionary + pluggable backend) |
| `translation-offline` | Local opus-mt machine-translation backend (needs `cmake` + a C++ toolchain) |
| `full` | Every feature above except `translation-offline` |

RSS/Atom feeds need no feature flag.

`fuzzing`, `bench-internals` and `bench-gate` exist for the repository's own fuzz and benchmark targets. They are internal, unstable and outside semver.

## Quick example

```rust no_run covers=finance_query::de_quote
use finance_query::{Ticker, Interval, TimeRange, format::Raw};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Default: Yahoo Finance (no API key required)
    let ticker = Ticker::builder("AAPL").logo().build().await?;

    // Get quote
    let quote = ticker.quote::<Raw>().await?;
    println!("{}: ${:.2}", quote.symbol,
        quote.regular_market_price.unwrap_or(0.0));

    // Get chart
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    println!("Candles: {}", chart.candles.len());

    Ok(())
}
```

<!-- soothfast:claim finance_query::de_quote.perfcnt.instructions < 11000000 -->
The network round trip dominates each call, and deserialization is far from the bottleneck.

## Multi-provider data sources

Finance Query supports multiple data providers through feature flags:

```bash
export MASSIVE_API_KEY="your-key"
export FMP_API_KEY="your-key"
```

```rust no_run feature=massive
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Route quote to Massive, fall back to Yahoo (routing lives on Providers::builder)
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let ticker = providers.ticker("AAPL").build().await?;
    Ok(())
}
```

See [Multi-Provider Architecture](providers/index.md) for all providers and strategies.

## Features

### Stock data & analysis

```rust no_run
use finance_query::{Ticker, format::Raw};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Quotes, financials, options, news
    let ticker = Ticker::builder("MSFT").logo().build().await?;
    let quote = ticker.quote::<Raw>().await?; // fetch quote with logo if available
    let financials = ticker.financial_data().await?;
    let options = ticker.options(None).await?;
    Ok(())
}
```

See [Ticker API](ticker.md) for complete reference.

### Batch operations

```rust no_run
use finance_query::{Interval, Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fetch multiple symbols efficiently
    let tickers = Tickers::builder(vec!["AAPL", "MSFT", "GOOGL"]).logo().build().await?;
    let quotes = tickers.quotes().await?; // fetch quotes with logos if available
    let sparks = tickers.sparks(Interval::OneDay, TimeRange::FiveDays).await?;
    Ok(())
}
```

See [Batch Tickers](tickers.md) for multi-symbol operations.

### Market discovery

```rust no_run covers=finance_query::de_search
use finance_query::{Screener, ScreenerOptions, SearchOptions, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Search, screeners, trending stocks
    let results = finance::search("Tesla", &SearchOptions::default()).await?;
    let actives = finance::screener(Screener::MostActives, &ScreenerOptions::new().count(25)?).await?;
    let trending = finance::trending(None).await?;
    Ok(())
}
```

<!-- soothfast:claim finance_query::de_search.perfcnt.instructions < 72000 -->

See [Finance Module](finance.md) for market-wide data.

### DataFrame support

```rust no_run feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Convert to Polars DataFrames
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    let df = chart.to_dataframe()?;
    println!("Rows: {}", df.height());
    Ok(())
}
```

See [DataFrame Support](dataframe.md) for data analysis.

### Technical indicators

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 56 indicator values: RSI, MACD, Bollinger Bands, etc.
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;

    if let Some(rsi) = indicators.rsi_14 {
        println!("RSI: {:.2}", rsi);
    }
    Ok(())
}
```

See [Technical Indicators](indicators.md) for all available indicators.

### Backtesting

```rust no_run feature=backtesting
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Test strategies against historical data
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        SmaCrossover::new(10, 20),
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;

    println!("Return: {:.2}%", result.metrics.total_return * 100.0);
    Ok(())
}
```

See [Backtesting](backtesting.md) for strategy building.

### Real-time streaming

```rust no_run
use finance_query::streaming::PriceStream;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Subscribe to real-time price updates via WebSocket
    let mut stream = PriceStream::subscribe(["AAPL", "NVDA", "TSLA"]).await?;

    while let Some(price) = stream.next().await {
        let price = price?;
        let Some(last) = price.price else { continue };
        match price.change_percent {
            Some(change) => println!("{}: ${last:.2} ({change:+.2}%)", price.symbol),
            None => println!("{}: ${last:.2}", price.symbol),
        }
    }
    Ok(())
}
```

See [Real-time Streaming](streaming.md) for WebSocket details.

### SEC EDGAR filings

```rust no_run
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Init once per process (SEC requires contact email)
    edgar::init("user@example.com")?;

    // Resolve ticker to CIK number
    let cik = edgar::resolve_cik("AAPL").await?;  // 320193

    // Fetch all SEC filings metadata
    let submissions = edgar::submissions(cik).await?;
    if let Some(recent) = submissions.filings.as_ref().and_then(|f| f.recent.as_ref()) {
        println!("Recent filings: {}", recent.form.len());
    }

    // Fetch structured XBRL financial data
    let facts = edgar::company_facts(cik).await?;
    Ok(())
}
```

See [EDGAR Module](providers/edgar.md) for SEC filing data.

### Risk analytics

```rust no_run feature=risk
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // VaR, Sharpe/Sortino/Calmar ratio, Beta, max drawdown
    let ticker = Ticker::new("AAPL").await?;
    let summary = ticker.risk(Interval::OneDay, TimeRange::OneYear, Some("SPY")).await?;

    if let Some(var_95) = summary.var_95 {
        println!("VaR 95%:      {:.2}%", var_95 * 100.0);
    }
    if let Some(sharpe) = summary.sharpe_ratio {
        println!("Sharpe:       {:.2}", sharpe);
    }
    println!("Max Drawdown: {:.2}%", summary.max_drawdown * 100.0);
    println!("Beta vs SPY:  {:.2}", summary.beta.unwrap_or(0.0));
    Ok(())
}
```

See [Risk Analytics](risk.md) for portfolio risk metrics.

## Next steps

Start here:

- [Ticker API](ticker.md): Single symbol operations
- [Multi-Provider Architecture](providers/index.md): Configure and combine data providers
- [Technical Indicators](indicators.md): RSI, MACD, Bollinger Bands, and more
- [Backtesting](backtesting.md): Test trading strategies

Advanced:

- [Batch Tickers](tickers.md): Multi-symbol efficiency
- [Finance Module](finance.md): Market-wide searches
- [DataFrame Support](dataframe.md): Data analysis with Polars
- [Configuration](configuration.md): Regional settings and customization
- [Real-time Streaming](streaming.md): WebSocket price feeds
- [SEC EDGAR](providers/edgar.md): SEC filings and XBRL data
- [Risk Analytics](risk.md): Portfolio risk metrics
