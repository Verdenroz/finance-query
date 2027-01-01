# finance-query-mcp

MCP server for [finance-query](https://crates.io/crates/finance-query). It exposes real-time stock quotes, charts, technical indicators, financials, options, SEC filings, and more as MCP tools.

Works with any MCP-compatible agent: Claude Code, Claude Desktop, Cursor, Windsurf, Zed, Continue, VS Code Copilot, and others.

## Hosted (recommended)

A hosted instance runs at `https://finance-query.com/mcp`. No installation is required; add it to your client config.

> The hosted instance runs with `EDGAR_EMAIL` and `FRED_API_KEY` pre-configured, so all tools are available.

### Claude Code

Add to `.mcp.json` in your project root:

```json
{
  "mcpServers": {
    "finance-query": {
      "type": "http",
      "url": "https://finance-query.com/mcp"
    }
  }
}
```

### Claude Desktop

Add to `~/Library/Application Support/Claude/claude_desktop_config.json` (macOS) or `%APPDATA%\Claude\claude_desktop_config.json` (Windows):

```json
{
  "mcpServers": {
    "finance-query": {
      "type": "http",
      "url": "https://finance-query.com/mcp"
    }
  }
}
```

### Cursor

Add to `.cursor/mcp.json` in your project or `~/.cursor/mcp.json` globally:

```json
{
  "mcpServers": {
    "finance-query": {
      "type": "http",
      "url": "https://finance-query.com/mcp"
    }
  }
}
```

### Windsurf

Add to `~/.codeium/windsurf/mcp_config.json`:

```json
{
  "mcpServers": {
    "finance-query": {
      "type": "http",
      "url": "https://finance-query.com/mcp"
    }
  }
}
```

### VS Code (GitHub Copilot)

Add to `.vscode/mcp.json` in your project:

```json
{
  "servers": {
    "finance-query": {
      "type": "http",
      "url": "https://finance-query.com/mcp"
    }
  }
}
```

### Continue

Add to `.continue/config.yaml`:

```yaml
mcpServers:
  - name: finance-query
    type: http
    url: https://finance-query.com/mcp
```

### Zed

Add to `~/.config/zed/settings.json`:

```json
{
  "context_servers": {
    "finance-query": {
      "command": {
        "path": "cargo",
        "args": ["run", "-p", "finance-query-mcp", "--quiet"],
        "env": {
          "EDGAR_EMAIL": "your@email.com",
          "FRED_API_KEY": "your_fred_api_key"
        }
      }
    }
  }
}
```

> Zed runs MCP servers as local processes (stdio). Clone the repo and run from source, or build the binary with `cargo build -p finance-query-mcp --release` and point `"path"` at `target/release/fq-mcp`.

---

## Self-hosting

If you'd prefer to run your own instance, the server supports both HTTP and stdio transports.

### Docker (recommended)

```bash
# HTTP transport (remote/VPS)
docker run -p 3000:3000 \
  -e MCP_TRANSPORT=http \
  -e EDGAR_EMAIL=your@email.com \
  -e FRED_API_KEY=your_fred_api_key \
  ghcr.io/verdenroz/finance-query/mcp:latest
```

Point your client at `http://localhost:3000/mcp`.

### From source

```bash
# stdio (default, for local clients that launch the process)
cargo run -p finance-query-mcp --quiet

# HTTP
MCP_TRANSPORT=http cargo run -p finance-query-mcp --quiet
```

For stdio, point your client at the binary:

```json
{
  "mcpServers": {
    "finance-query": {
      "command": "cargo",
      "args": ["run", "-p", "finance-query-mcp", "--quiet"],
      "env": {
        "EDGAR_EMAIL": "your@email.com",
        "FRED_API_KEY": "your_fred_api_key"
      }
    }
  }
}
```

### Environment variables

| Variable | Required | Description |
|----------|----------|-------------|
| `EDGAR_EMAIL` | Optional | Enables `get_edgar_*` tools. SEC requires a contact email in the User-Agent. |
| `FRED_API_KEY` | Optional | Enables `get_fred_series`. Free key at [fred.stlouisfed.org](https://fred.stlouisfed.org/docs/api/api_key.html). `get_treasury_yields` is keyless and always available. |

---

## Available tools

Tools that take a symbol also accept a comma-separated list where noted, and then return a paginated batch with per-symbol errors.

### Quotes
| Tool | Description |
|------|-------------|
| `get_quote` | Current quote and company data for one or more symbols |
| `get_recommendations` | Similar stocks and analyst ratings |
| `get_splits` | Historical stock split history |
| `get_symbol_details` | Reference detail for one symbol |
| `get_company_profile` | Name, description, asset type, exchange, sector, industry and market cap |
| `get_etf_profile` | ETF profile and holdings |

### Charts and sparklines
| Tool | Description |
|------|-------------|
| `get_chart` | Historical OHLCV candlestick data for one or more symbols |
| `get_spark` | Lightweight close-price sparklines (faster than `get_chart`) |

### Fundamentals
| Tool | Description |
|------|-------------|
| `get_financials` | Income statement, balance sheet, or cash flow for one or more symbols |
| `get_holders` | Major, institutional, fund, or insider holders |
| `get_analysis` | Analyst recommendations, upgrades/downgrades, earnings estimates |
| `get_key_metrics_ttm` | Trailing-twelve-month key metrics |
| `get_ratios_ttm` | Trailing-twelve-month financial ratios |
| `get_executive_compensation` | Disclosed executive compensation by year |
| `get_earnings_surprises` | Actual vs. estimated EPS history |

### Analyst ratings
| Tool | Description |
|------|-------------|
| `get_rating_consensus` | Consensus rating rollup (strong buy to strong sell counts) |
| `get_price_target_consensus` | Consensus price target (high, low, mean, median) |
| `get_price_target_summary` | Price-target counts and averages per window |
| `get_grading_actions` | Analyst upgrades and downgrades |

### Technical indicators (56 values)
| Tool | Description |
|------|-------------|
| `get_indicators` | All 56 indicator values (SMA, EMA, RSI, MACD, Bollinger Bands, Ichimoku, etc.) for one or more symbols |

### Options
| Tool | Description |
|------|-------------|
| `get_options` | Options chain for a symbol (nearest or specific expiration) |

### Dividends
| Tool | Description |
|------|-------------|
| `get_dividends` | Dividend history and analytics (CAGR, average payment) for one or more symbols |

### Market data
| Tool | Description |
|------|-------------|
| `get_market_summary` | Major indices and currencies by region |
| `get_market_hours` | Market open/closed status by region |
| `get_trending` | Trending tickers by region |
| `get_indices` | World market indices (S&P 500, DAX, Nikkei, etc.) |
| `get_index_constituents` | Current constituent list of an index (S&P 500; Nasdaq 100 and Dow Jones with `FMP_API_KEY`) |
| `get_index_constituent_changes` | Additions and removals from an index |
| `get_fear_and_greed` | CNN Fear & Greed Index (0 to 100) |
| `get_sector` | Sector data for any of the 11 GICS sectors |
| `get_industry` | Industry data by slug |
| `get_sector_pe` | Price/earnings ratios by sector |
| `get_sector_performance` | Aggregate performance for every sector |
| `get_sector_performance_history` | Sector performance per session |
| `get_short_volume` | Daily FINRA short-sale volume for a symbol |

### Calendars
| Tool | Description |
|------|-------------|
| `get_calendar` | Time-sorted upcoming events for a symbol: earnings, dividends, options expirations |
| `get_market_calendar` | Market-wide events over a date range: earnings, IPOs, dividends, splits, economic releases, holidays |

### Search and discovery
| Tool | Description |
|------|-------------|
| `search` | Search stocks, ETFs, and companies by name or ticker |
| `lookup` | Type-filtered ticker discovery (equity, ETF, fund, index, etc.) |
| `screener` | Predefined screeners (most-actives, day-gainers, undervalued-growth, etc.) |
| `custom_screener` | Custom stock or fund screener with a boolean filter tree, sorting and extra columns |
| `screener_fields` | Fields, units, operators and allowed values `custom_screener` accepts |
| `get_news` | News for a symbol or general market news |
| `get_press_releases` | A company's own press releases |
| `get_feeds` | RSS/Atom feeds from Bloomberg, WSJ, FT, SEC, MarketWatch, and more |
| `get_transcripts` | Earnings call transcripts |
| `get_earnings_transcript` | One earnings call transcript, latest when quarter and year are omitted |

### Risk analytics
| Tool | Description |
|------|-------------|
| `get_risk` | VaR (95/99%), Sharpe/Sortino/Calmar ratios, beta, max drawdown |

### Crypto, forex, futures and commodities
| Tool | Description |
|------|-------------|
| `get_crypto` | Top coins by market cap from CoinGecko (no API key) |
| `get_crypto_news` | Market-wide crypto news (FMP only, requires `FMP_API_KEY`) |
| `get_forex` | Current exchange rate for a currency pair |
| `get_forex_news` | Market-wide forex news (FMP only, requires `FMP_API_KEY`) |
| `get_futures` | Current quote for a futures contract |
| `get_commodity` | Current quote for a commodity such as gold or crude oil |
| `get_protocol_tvl` | A DeFi protocol's total value locked and per-chain split |
| `get_protocol_tvl_history` | A DeFi protocol's TVL history |

### FRED and US Treasury
| Tool | Description |
|------|-------------|
| `get_fred_series` | Any FRED time series (FEDFUNDS, CPI, GDP, UNRATE, etc.) |
| `get_treasury_yields` | US Treasury yield curve (1m to 30y) for a given year |
| `get_treasury_auctions` | US Treasury auction results |

### SEC EDGAR and filings
| Tool | Description |
|------|-------------|
| `get_edgar_facts` | XBRL structured financial data for any public company |
| `get_edgar_submissions` | SEC filing history and company metadata |
| `get_edgar_search` | Full-text search across SEC filings |
| `get_filing_sections` | Sectioned text of one 10-K or 8-K by accession number |
| `get_risk_factors` | Risk factors extracted from a symbol's SEC filings |
| `get_congressional_trades` | Congressional trading disclosures for a symbol |
| `get_fails_to_deliver` | Fails-to-deliver records for a symbol |

### Backtesting (requires `backtesting` build feature)
| Tool | Description |
|------|-------------|
| `run_backtest` | Run a prebuilt strategy (SMA crossover, RSI reversal, MACD signal, Bollinger mean-reversion, SuperTrend follow, Donchian breakout) or a custom JSON `spec` (see [Strategies from JSON](../docs/library/backtesting.md#strategies-from-json)) against a symbol's history. Returns summary metrics, a paginated equity curve, and a paginated trade list. |
