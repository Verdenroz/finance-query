<h1 align="center">Finance Query</h1>

<p align="center">
  <img src="https://raw.githubusercontent.com/Verdenroz/finance-query/master/.github/assets/logo.png" alt="FinanceQuery" width="187" style="background:white; border-radius:8px; padding:8px;">
</p>

[![Crates.io](https://img.shields.io/crates/v/finance-query.svg)](https://crates.io/crates/finance-query)
[![Documentation](https://docs.rs/finance-query/badge.svg)](https://docs.rs/finance-query)
[![CI](https://github.com/Verdenroz/finance-query/actions/workflows/ci.yml/badge.svg)](https://github.com/Verdenroz/finance-query/actions/workflows/ci.yml)
[![Docs coverage](https://verdenroz.github.io/finance-query/perf/badges/coverage.svg)](https://verdenroz.github.io/finance-query/coverage/)
[![Soothfast gate](https://verdenroz.github.io/finance-query/perf/badges/gate.svg)](https://verdenroz.github.io/finance-query/perf/summary/)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

Rust library, CLI, and HTTP server for querying financial data.

## Hosted API

A free hosted version runs at [finance-query.com](https://finance-query.com):

```bash
# Get a quote
curl "https://finance-query.com/v2/quote/AAPL"

# Real-time streaming
wscat -c "wss://finance-query.com/v2/stream"

# GraphQL: interactive playground
open "https://finance-query.com/graphql"

# MCP: for AI agents (Claude, Cursor, Windsurf, etc.)
# Add to your MCP client config:
# { "url": "https://finance-query.com/mcp" }
```

## What's in this repository

- Library (`finance-query`): the core logic
- Server (`finance-query-server`): HTTP REST API, WebSocket, and GraphQL server
- MCP server (`finance-query-mcp`): 67 MCP tools for AI agents (Claude, Cursor, Windsurf, etc.)
- Derive macros (`finance-query-derive`): procedural macros for Polars DataFrame integration

## Quick start

### Library

Add to your `Cargo.toml`:

```toml
[dependencies]
finance-query = "4.0.0-rc.2"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }

# With features: finance-query = { version = "4.0.0-rc.2", features = ["dataframe", "indicators", "fred", "coingecko", "risk", "translation"] }
```

Single symbol:

```rust
use finance_query::Ticker;
use finance_query::format::Both;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::builder("AAPL").logo().build().await?;
    let quote = ticker.quote::<Both>().await?;

    if let Some(price) = quote.regular_market_price.as_ref().and_then(|v| v.raw) {
        println!("AAPL: ${:.2}", price);
    }
    Ok(())
}
```

Batch operations:

```rust
use finance_query::{Tickers, Interval, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fetch quotes for multiple symbols in one request
    let tickers = Tickers::builder(vec!["AAPL", "MSFT", "GOOGL"]).logo().build().await?;
    let response = tickers.quotes().await?;

    for (symbol, quote) in &response.quotes {
        if let Some(price) = quote.regular_market_price.as_ref().and_then(|v| v.raw) {
            println!("{}: ${:.2}", symbol, price);
        }
    }
    Ok(())
}
```

SEC EDGAR filings:

```rust
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("your.email@example.com")?;

    // Resolve ticker to CIK
    let cik = edgar::resolve_cik("AAPL").await?;

    // Get filing history
    let submissions = edgar::submissions(cik).await?;
    if let Some(name) = &submissions.name {
        println!("Company: {}", name);
    }

    // Get XBRL financial data
    let facts = edgar::company_facts(cik).await?;
    if let Some(us_gaap) = facts.facts.get("us-gaap")
        && let Some(revenue) = us_gaap.0.get("Revenues")
        && let Some(usd) = revenue.units.get("USD")
    {
        for point in usd.iter().take(3) {
            if let (Some(fy), Some(val)) = (point.fy, point.val) {
                println!("FY {}: ${}", fy, val);
            }
        }
    }
    Ok(())
}
```

### CLI

`fq` (the command-line tool) lives in its own repository: [Verdenroz/fq-cli](https://github.com/Verdenroz/fq-cli).

```bash
# Linux/macOS
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/Verdenroz/fq-cli/releases/latest/download/fq-cli-installer.sh | sh

# Windows
powershell -c "irm https://github.com/Verdenroz/fq-cli/releases/latest/download/fq-cli-installer.ps1 | iex"
```

Quick examples:

```bash
fq quote AAPL MSFT GOOGL          # Get quotes
fq stream AAPL TSLA NVDA          # Live prices
fq chart AAPL -r 6mo              # Interactive price chart
fq indicator AAPL --indicator rsi:14  # Technical indicators
fq backtest AAPL --preset swing   # Strategy backtesting
fq dashboard                      # Market dashboard
fq alerts add AAPL price-above:200  # Price alerts with notifications
```

See [Verdenroz/fq-cli](https://github.com/Verdenroz/fq-cli) for full documentation.

### Server

Run the server locally (requires [Rust](https://rustup.rs/)):

```bash
git clone https://github.com/Verdenroz/finance-query.git
cd finance-query
make serve  # Compiles and runs v2 server
```

Or run the full stack with Docker Compose:

```bash
docker compose up -d  # Starts v1 (port 8002), v2 (port 8001), Redis, Caddy, and the full monitoring stack
```

The v2 server provides REST endpoints at `/v2/*` and WebSocket streaming at `/v2/stream`.

## Documentation

Package guides:

- [CLI](https://github.com/Verdenroz/fq-cli): command-line tool with examples, installation, and features
- [Server](https://github.com/Verdenroz/finance-query/blob/master/server/README.md): REST API, WebSocket, and GraphQL server setup and endpoints
- [MCP Server](https://github.com/Verdenroz/finance-query/blob/master/mcp/README.md): AI agent integration (67 tools, hosted at `finance-query.com/mcp`)
- [Derive Macros](https://github.com/Verdenroz/finance-query/blob/master/crates/derive/README.md): procedural macros for Polars DataFrame support

Full documentation is at [verdenroz.github.io/finance-query](https://verdenroz.github.io/finance-query):

- [Library Getting Started](https://verdenroz.github.io/finance-query/library/getting-started/)
- [Ticker API](https://verdenroz.github.io/finance-query/library/ticker/): single symbol operations
- [Tickers API](https://verdenroz.github.io/finance-query/library/tickers/): batch operations
- [EDGAR API](https://verdenroz.github.io/finance-query/library/providers/edgar/): SEC filings
- [Finance Module](https://verdenroz.github.io/finance-query/library/finance/): market-wide data
- [REST API Reference](https://verdenroz.github.io/finance-query/server/api/openapi/)
- [WebSocket API](https://verdenroz.github.io/finance-query/server/api/asyncapi/)
- [GraphQL API Reference](https://finance-query.com/graphql)
- [MCP Tools Reference](https://verdenroz.github.io/finance-query/server/api/mcp-tools/)
- [Contributing](https://verdenroz.github.io/finance-query/development/contributing/)

API documentation:

- [Rust Docs](https://docs.rs/finance-query): library API on docs.rs
- [Crates.io](https://crates.io/crates/finance-query): published library

## Legacy Python version (v1)

The original Python implementation is available in the [`v1/`](https://github.com/Verdenroz/finance-query/tree/master/v1) directory. It is no longer actively maintained but remains available for reference.

## Contributing

Contributions are welcome. See the [Contributing Guide](https://verdenroz.github.io/finance-query/development/contributing/) for setup instructions and development workflow.

```bash
make install-dev  # Set up development environment
make test         # Test what changed, skipping cached passes
make fix          # Auto-fix formatting and linting
```

## Acknowledgements

This project relies on Yahoo Finance's publicly available data. We are grateful to Yahoo for providing this data.

Thanks to [yfinance](https://github.com/ranaroussi/yfinance), the Python library that inspired this project. Many of the API patterns and data structures are adapted from it.

## License

MIT License. See [LICENSE](https://github.com/Verdenroz/finance-query/blob/master/LICENSE) for details.
