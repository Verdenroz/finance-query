# finance-query-server

HTTP REST API, WebSocket, and GraphQL server for financial data. Built on the [finance-query](https://crates.io/crates/finance-query) library.

A hosted version is available at [finance-query.com](https://finance-query.com). For AI agent integration, see the [MCP server](../mcp/README.md).

## Running

```bash
# From repository root
make serve

# Or directly
cargo run -p finance-query-server
```

## Configuration

Copy `.env.template` to `.env`:

```bash
PORT=8000
RUST_LOG=info
REDIS_URL=redis://localhost:6379  # Optional
RATE_LIMIT_PER_MINUTE=60         # Optional, default 60
BACKTEST_MAX_CONCURRENT=4        # Optional, default half the CPU cores (min 1)
RATE_LIMIT_TRUST_FORWARDED_FOR=true  # Optional, default false; set behind a reverse proxy
EDGAR_EMAIL=you@example.com      # Required for EDGAR endpoints
```

## Endpoints

REST and WebSocket endpoints are prefixed with `/v2`. GraphQL is served at `/graphql`.

### Single symbol

| Route | Description |
|-------|-------------|
| `GET /v2/quote/{symbol}` | Current quote |
| `GET /v2/quote-type/{symbol}` | Quote type metadata |
| `GET /v2/chart/{symbol}` | Historical OHLCV data |
| `GET /v2/options/{symbol}` | Options chain |
| `GET /v2/recommendations/{symbol}` | Similar stocks + analyst ratings |
| `GET /v2/news/{symbol}` | Company news |
| `GET /v2/holders/{symbol}/{holder_type}` | Major/institutional/insider holders |
| `GET /v2/analysis/{symbol}/{analysis_type}` | Recommendations, earnings, or upgrades |
| `GET /v2/financials/{symbol}/{statement}` | Income/balance/cashflow statements |
| `GET /v2/dividends/{symbol}` | Dividend history |
| `GET /v2/splits/{symbol}` | Stock split history |
| `GET /v2/capital-gains/{symbol}` | Capital gains history |
| `GET /v2/indicators/{symbol}` | Technical indicators |
| `GET /v2/transcripts/{symbol}` | Latest earnings call transcript |
| `GET /v2/transcripts/{symbol}/all` | All earnings call transcripts |

### Batch (multiple symbols)

| Route | Description |
|-------|-------------|
| `GET /v2/quotes` | Quotes for multiple symbols |
| `GET /v2/charts` | OHLCV data for multiple symbols |
| `GET /v2/spark` | Sparkline data for multiple symbols |
| `GET /v2/dividends` | Dividend history for multiple symbols |
| `GET /v2/splits` | Stock split history for multiple symbols |
| `GET /v2/capital-gains` | Capital gains for multiple symbols |
| `GET /v2/financials` | Financial statements for multiple symbols |
| `GET /v2/recommendations` | Recommendations for multiple symbols |
| `GET /v2/options` | Options chains for multiple symbols |
| `GET /v2/indicators` | Technical indicators for multiple symbols |

### Market-wide

| Route | Description |
|-------|-------------|
| `GET /v2/search` | Search stocks, news, and research reports |
| `GET /v2/lookup` | Type-filtered ticker discovery |
| `GET /v2/screeners/{screener}` | Pre-built screeners (gainers, losers, etc.) |
| `GET /v2/screeners/fields` | Fields, operators and values the custom screener accepts |
| `POST /v2/screeners/custom` | Custom screener query with a boolean filter tree |
| `GET /v2/trending` | Trending tickers |
| `GET /v2/market-summary` | Market overview with sparklines |
| `GET /v2/news` | General financial news |
| `GET /v2/currencies` | Currency and commodity data |
| `GET /v2/exchanges` | Supported exchanges |
| `GET /v2/hours` | Market hours and status |
| `GET /v2/indices` | World market indices |
| `GET /v2/sectors/{sector}` | Sector data (11 GICS sectors) |
| `GET /v2/industries/{industry}` | Industry data by slug |

### EDGAR (SEC filings)

Requires `EDGAR_EMAIL` environment variable.

| Route | Description |
|-------|-------------|
| `GET /v2/edgar/cik/{symbol}` | Resolve ticker to CIK number |
| `GET /v2/edgar/submissions/{symbol}` | Filing history and company metadata |
| `GET /v2/edgar/facts/{symbol}` | Structured XBRL financial data |
| `GET /v2/edgar/search` | Full-text search of filings |

### WebSocket

| Route | Description |
|-------|-------------|
| `WS /v2/stream` | Real-time price streaming |

### GraphQL

| Route | Description |
|-------|-------------|
| `POST /graphql` | Execute queries and mutations |
| `GET /graphql` | GraphiQL interactive playground |
| `WS /graphql/ws` | Subscription endpoint (graphql-ws protocol) |

### Infrastructure

| Route | Description |
|-------|-------------|
| `GET /v2/health` | Health check |
| `GET /v2/ping` | Ping |
| `GET /v2/metrics` | Prometheus metrics (text format) |

## Features

- Redis caching with market-hours-aware TTLs. Support is compiled in by default and used when `REDIS_URL` is set. Build with `--no-default-features` to leave it out.
- Rate limiting with a token bucket per client IP: 60 requests/minute by default, configurable via `RATE_LIMIT_PER_MINUTE`. The client is the TCP peer, or the rightmost `X-Forwarded-For` entry when `RATE_LIMIT_TRUST_FORWARDED_FOR=true`.
- Graceful shutdown on SIGTERM/SIGINT, closing WebSockets cleanly.
- CORS configured for cross-origin requests.
- Response compression is left to the reverse proxy. The bundled Caddy configuration enables it.

## Docker

```bash
docker build -t finance-query-server -f server/Dockerfile .
docker run -p 8000:8000 finance-query-server
```

## License

MIT
