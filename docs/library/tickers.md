# Tickers API reference

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: Tickers](https://docs.rs/finance-query/latest/finance_query/struct.Tickers.html)

The `Tickers` struct runs batch operations over multiple symbols. It groups requests into one call where it can and fetches concurrently where it cannot.

!!! info "Single symbol"
    For detailed operations on a single symbol (financials, options, detailed analysis), see the [`Ticker`](ticker.md) struct.

## Creation

### Simple construction

```rust capture-output
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT", "GOOGL"]).await?;
    println!("{} tickers", tickers.len());
    Ok(())
}
```

```text soothfast-output
3 tickers
```

### Builder pattern

For advanced configuration (region, timeout, proxy), use the builder:

```rust capture-output covers=finance_query::TickersBuilder
use finance_query::{Region, Tickers};
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::builder(vec!["AAPL", "MSFT"])
        .region(Region::UnitedStates)
        .timeout(Duration::from_secs(30))
        .build()
        .await?;
    println!("{} tickers", tickers.len());
    Ok(())
}
```

```text soothfast-output
2 tickers
```

### Builder options

<!-- soothfast:bind finance_query::TickersBuilder -->

| Method | Description |
|--------|-------------|
| `.region(Region)` | Set region (automatically sets lang + region code) |
| `.lang(str)` | Set the language code sent to the provider (e.g., `"en-US"`, `"ja-JP"`); never translates text |
| `.region_code(str)` | Set region code directly (e.g., `"US"`, `"JP"`) |
| `.timeout(Duration)` | Set HTTP request timeout |
| `.proxy(str)` | Set proxy URL |
| `.max_concurrency(n)` | Max concurrent requests for per-symbol batch ops (default: 10); `build()` rejects 0 with `InvalidParameter` |
| `.logo()` | Include company logo URLs in quote responses |
| `.cache(Duration)` | Set how long a cached response is reused (default: 60 seconds) |
| `.cache_forever()` | Keep cached responses for the handle's lifetime |
| `.no_cache()` | Disable caching, so every call fetches fresh data |
| `.client(ClientHandle)` | Share an existing authenticated session instead of creating a new one |
| `.translate_to(Lang)` | Translate quote and news text fields into `Lang` (`translation` feature) |

<!-- /soothfast:bind -->

`.region()`, `.lang()`, `.region_code()`, `.timeout()` and `.proxy()` configure the session the builder opens. A builder from `providers.tickers()` or one given `.client()` opens none, so `.build()` returns `FinanceError::InvalidParameter` naming the setter. Set them on `ProvidersBuilder`, or on the handle the session came from.

#### `max_concurrency`

Controls parallelism for methods that fetch per-symbol (charts, financials, news, etc.). Lower values reduce the risk of rate limiting; higher values increase throughput for large symbol lists.

```rust capture-output
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Conservative: 3 concurrent requests (large lists or strict rate limits)
    let tickers = Tickers::builder(vec!["AAPL", "MSFT", "GOOGL", "TSLA"])
        .max_concurrency(3)
        .build()
        .await?;
    println!("{} tickers", tickers.len());
    Ok(())
}
```

```text soothfast-output
4 tickers
```

## Provider configuration

`Tickers` supports the same multi-provider configuration as [`Ticker`](ticker.md). Provider routing is configured through `Providers::builder()` (see [Multi-Provider Architecture](providers/index.md)), then passed to `Tickers` via `providers.tickers()`:

```rust capture-output
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Yahoo])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let tickers = providers.tickers(["AAPL", "NVDA"]).build().await?;
    let response = tickers.quotes().await?;
    println!("quotes fetched: {}", response.quotes.len());
    Ok(())
}
```

```text soothfast-output
quotes fetched: 2
```

With multiple providers enabled (e.g. `massive` feature), route capabilities to specific providers:

```rust no_run feature=massive
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let tickers = providers.tickers(["AAPL", "NVDA"]).build().await?;
    Ok(())
}
```

!!! note "Spark is Yahoo-only"
    `sparks()` is dispatched under the `CHART` capability, and Yahoo is the only built-in provider with a batch spark endpoint. Providers without one are skipped, so keep Yahoo in the `CHART` route if you call `sparks()`.

See [Multi-Provider Architecture](providers/index.md) for full details on providers and fetch strategies.

## Batch quotes

Fetch quotes for all symbols in a single API call. This is more efficient than fetching quotes one at a time.

```rust capture-output
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fetch quotes for all symbols, including their logos if available
    let tickers = Tickers::builder(vec!["AAPL", "MSFT"])
        .logo()
        .build()
        .await?;
    let response = tickers.quotes().await?;

    // Process successful quotes
    for (symbol, quote) in &response.quotes {
        let price = quote
            .regular_market_price
            .as_ref()
            .and_then(|v| v.raw)
            .unwrap_or(0.0);
        println!("{} Price: ${:.2}", symbol, price);
        if let Some(logo) = &quote.logo_url {
            println!("  Logo: {}", logo);
        }
    }

    // Handle errors
    for (symbol, error) in &response.errors {
        eprintln!("Failed to fetch {}: {}", symbol, error);
    }
    Ok(())
}
```

```text soothfast-output
AAPL Price: $333.74
  Logo: https://s.yimg.com/lb/brands/50x50_apple.png
MSFT Price: $393.82
  Logo: https://s.yimg.com/lb/brands/50x50_microsoft.png
```

### Response structure

`BatchQuotesResponse` contains:

- `quotes` (`SymbolMap<Quote>`): Successfully fetched quotes grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

Every batch response uses `finance_query::SymbolMap`, an insertion-ordered map ordered like the symbols passed to `Tickers`, with repeated symbols keeping their first position. The REST server serializes these maps as JSON objects, which are unordered; GraphQL batch fields return lists in input order.

## Batch charts

Fetch historical data for all symbols. Yahoo Finance doesn't support batch chart requests, so `Tickers` fetches each symbol's chart concurrently.

```rust capture-output
use finance_query::{Interval, Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch charts concurrently
    let response = tickers
        .charts(Interval::OneDay, TimeRange::OneMonth)
        .await?;

    // Process successful charts
    for (symbol, chart) in &response.charts {
        println!("{}: {} candles", symbol, chart.candles.len());
        if let Some(last) = chart.candles.last() {
            println!("  Last Close: ${:.2}", last.close);
        }
    }

    // Handle errors
    for (symbol, error) in &response.errors {
        eprintln!("Failed to fetch chart for {}: {}", symbol, error);
    }
    Ok(())
}
```

```text soothfast-output
MSFT: 20 candles
  Last Close: $393.82
AAPL: 20 candles
  Last Close: $333.74
```

### Response structure

`BatchChartsResponse` contains:

- `charts` (`SymbolMap<Chart>`): Successfully fetched charts grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Spark data

Fetch lightweight sparkline data for all symbols in batch requests of up to 20 symbols each, Yahoo's per-request limit, whichever chart provider is routed. Spark provides only timestamps and close prices, optimized for rendering sparklines in dashboards and watchlists.

```rust capture-output covers=finance_query::Spark
use finance_query::{Interval, Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch spark data for all symbols
    let response = tickers.sparks(Interval::OneDay, TimeRange::FiveDays).await?;

    // Process successful sparks
    for (symbol, spark) in &response.sparks {
        println!("{}: {} data points", symbol, spark.len());

        if let Some(change) = spark.percent_change() {
            println!("  Change: {:+.2}%", change);
        }

        if let Some(min) = spark.min_close() {
            println!("  Low: ${:.2}", min);
        }

        if let Some(max) = spark.max_close() {
            println!("  High: ${:.2}", max);
        }
    }

    // Handle errors
    for (symbol, error) in &response.errors {
        eprintln!("Failed to fetch spark for {}: {}", symbol, error);
    }
    Ok(())
}
```

```text soothfast-output
MSFT: 5 data points
  Change: +0.72%
  Low: $384.93
  High: $401.10
AAPL: 5 data points
  Change: +5.18%
  Low: $314.86
  High: $333.74
```

### Spark structure

<!-- soothfast:bind finance_query::Spark -->

Each `Spark` contains:

- `symbol`: Stock symbol
- `meta`: Chart metadata (currency, exchange, timezone)
- `timestamps`: Vec of Unix timestamps
- `closes`: Vec of close prices
- `interval`: `Option<Interval>`, the candle interval (e.g., `Interval::OneDay`)
- `range`: `Option<TimeRange>`, the requested range (e.g., `TimeRange::FiveDays`)

### Available methods

- `.len()` - Number of data points
- `.is_empty()` - Check if empty
- `.price_change()` - Absolute price change (last - first)
- `.percent_change()` - Percentage change
- `.min_close()` - Minimum close price
- `.max_close()` - Maximum close price

<!-- /soothfast:bind -->

### Response structure

`BatchSparksResponse` contains:

- `sparks` (`SymbolMap<Spark>`): Successfully fetched sparks grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch dividends

Fetch dividend history for all symbols. Dividends are filtered by the specified time range.

```rust capture-output
use finance_query::{Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch dividends for all symbols
    let response = tickers.dividends(TimeRange::OneYear).await?;

    // Process successful dividends
    for (symbol, dividends) in &response.dividends {
        println!("{}: {} dividends", symbol, dividends.len());
        for div in dividends {
            println!("  Timestamp: {}, Amount: ${:.2}", div.timestamp, div.amount);
        }
    }

    // Handle errors
    for (symbol, error) in &response.errors {
        eprintln!("Failed to fetch dividends for {}: {}", symbol, error);
    }
    Ok(())
}
```

```text soothfast-output
AAPL: 4 dividends
  Timestamp: 1754919000, Amount: $0.26
  Timestamp: 1762785000, Amount: $0.26
  Timestamp: 1770647400, Amount: $0.26
  Timestamp: 1778506200, Amount: $0.27
MSFT: 4 dividends
  Timestamp: 1755783000, Amount: $0.83
  Timestamp: 1763649000, Amount: $0.91
  Timestamp: 1771511400, Amount: $0.91
  Timestamp: 1779370200, Amount: $0.91
```

### Response structure

`BatchDividendsResponse` contains:

- `dividends` (`SymbolMap<Vec<Dividend>>`): Dividend history grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch splits

Fetch stock split history for all symbols. The example uses NVDA, TSLA and AAPL, which have had recent splits.

```rust capture-output
use finance_query::{Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fetch splits for symbols known to have splits
    let tickers = Tickers::new(vec!["NVDA", "TSLA", "AAPL"]).await?;
    let response = tickers.splits(TimeRange::FiveYears).await?;

    // Process splits
    for (symbol, splits) in &response.splits {
        if !splits.is_empty() {
            println!("{}: {} splits", symbol, splits.len());
            for split in splits {
                println!("  Timestamp: {}, Ratio: {}", split.timestamp, split.ratio);
            }
        }
    }
    Ok(())
}
```

```text soothfast-output
TSLA: 1 splits
  Timestamp: 1661434200, Ratio: 3:1
NVDA: 2 splits
  Timestamp: 1626787800, Ratio: 4:1
  Timestamp: 1718026200, Ratio: 10:1
```

### Response structure

`BatchSplitsResponse` contains:

- `splits` (`SymbolMap<Vec<Split>>`): Split history grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch capital gains

Fetch capital gains distribution history for all symbols. This is primarily used for mutual funds and ETFs.

```rust capture-output
use finance_query::{Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fetch capital gains for ETFs
    let etfs = Tickers::new(vec!["SPY", "VOO", "VTI"]).await?;
    let response = etfs.capital_gains(TimeRange::TwoYears).await?;

    // Process capital gains
    for (symbol, gains) in &response.capital_gains {
        if !gains.is_empty() {
            println!("{}: {} capital gains distributions", symbol, gains.len());
            for gain in gains {
                println!(
                    "  Timestamp: {}, Amount: ${:.2}",
                    gain.timestamp, gain.amount
                );
            }
        }
    }
    Ok(())
}
```

```text soothfast-output
```

### Response structure

`BatchCapitalGainsResponse` contains:

- `capital_gains` (`SymbolMap<Vec<CapitalGain>>`): Capital gains grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch financials

Fetch financial statements for all symbols concurrently.

```rust capture-output
use finance_query::{Frequency, StatementType, Tickers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch quarterly income statements
    let response = tickers
        .financials(StatementType::Income, Frequency::Quarterly)
        .await?;

    // Process financial statements
    for (symbol, statement) in &response.financials {
        println!("{}: {} metrics", symbol, statement.statement.len());

        // Access specific metrics
        if let Some(revenue_data) = statement.statement.get("total_revenue") {
            println!("  Revenue data points: {}", revenue_data.len());

            // Get most recent revenue
            if let Some((date, value)) = revenue_data.iter().next() {
                println!("  Latest Revenue ({}): ${}", date, value);
            }
        }

        if let Some(income_data) = statement.statement.get("net_income")
            && let Some((date, value)) = income_data.iter().next()
        {
            println!("  Latest Net Income ({}): ${}", date, value);
        }
    }
    Ok(())
}
```

```text soothfast-output
AAPL: 26 metrics
  Revenue data points: 5
  Latest Revenue (2025-06-30): $94036000000
  Latest Net Income (2025-03-31): $24780000000
MSFT: 30 metrics
  Revenue data points: 5
  Latest Revenue (2025-03-31): $70066000000
  Latest Net Income (2025-12-31): $38458000000
```

### Statement types

- `StatementType::Income`: Income statements (revenue, expenses, net income)
- `StatementType::Balance`: Balance sheets (assets, liabilities, equity)
- `StatementType::CashFlow`: Cash flow statements (operating, investing, financing)

### Response structure

`BatchFinancialsResponse` contains:

- `financials` (`SymbolMap<FinancialStatement>`): Financial statements grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch news

Fetch recent news articles for all symbols concurrently.

```rust capture-output
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch news for all symbols
    let response = tickers.news().await?;

    // Process news
    for (symbol, articles) in &response.news {
        println!("{}: {} news articles", symbol, articles.len());
        for article in articles.iter().take(3) {
            println!("  Title: {}", article.title);
            println!("  Source: {}", article.source.as_deref().unwrap_or("-"));
            println!("  Link: {}", article.link);
        }
    }
    Ok(())
}
```

```text soothfast-output
MSFT: 23 news articles
  Title: Microsoft Investigation Initiated: Kahn Swick & Foti, LLC Investigates the Officers and Directors of Microsoft Corporation - MSFT
  Source: PRNewsWire
  Link: https://www.prnewswire.com/news-releases/microsoft-investigation-initiated-kahn-swick--foti-llc-investigates-the-officers-and-directors-of-microsoft-corporation---msft-302828889.html
  Title: Microsoft stock falls, analysts trim price targets ahead of Q4 earnings
  Source: Invezz
  Link: https://invezz.com/news/2026/07/17/microsoft-stock-falls-analysts-trim-price-targets-ahead-of-q4-earnings/
  Title: Microsoft (MSFT) CEO Blasts Anthropic’s Fable 5, Says It “Doesn’t Make Sense”
  Source: TipRanks
  Link: https://www.tipranks.com/news/microsoft-msft-ceo-blasts-anthropics-fable-5-says-it-doesnt-make-sense
AAPL: 20 news articles
  Title: Apple briefly overtakes Nvidia as world's most valuable company amid AI investment doubts
  Source: Fox Business
  Link: https://www.foxbusiness.com/markets/apple-briefly-overtakes-nvidia-worlds-most-valuable-company-amid-ai-investment-doubts
  Title: Apple and Google ordered to purge ‘nudify' apps from App Stores
  Source: TechCrunch
  Link: https://techcrunch.com/2026/07/17/apple-and-google-ordered-to-purge-nudify-apps-from-app-stores/
  Title: Berkshire's Equity Portfolio Is Rallying, but the Apple Sales Still Sting
  Source: Barrons
  Link: https://www.barrons.com/articles/berkshire-hathaway-apple-stock-portfolio-240a36cc
```

### Response structure

`BatchNewsResponse` contains:

- `news` (`SymbolMap<Vec<News>>`): News articles grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch similar symbols

Fetch similar symbols for all symbols concurrently, the batch form of `Ticker::similar_symbols`.

```rust capture-output
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch recommendations with limit
    let response = tickers.similar_symbols(5).await?;

    // Process recommendations
    for (symbol, rec) in &response.recommendations {
        println!("{}: {} recommendations", symbol, rec.recommendations.len());
        for r in &rec.recommendations {
            println!("  {} ({:?})", r.symbol, r.score);
        }
    }
    Ok(())
}
```

```text soothfast-output
MSFT: 5 recommendations
  AAPL (0.147947)
  AMZN (0.141103)
  GOOG (0.12302)
  NVDA (0.122673)
  META (0.122301)
AAPL: 5 recommendations
  AMZN (0.190787)
  TSLA (0.17989)
  GOOG (0.167981)
  META (0.160631)
  MSFT (0.147947)
```

### Response structure

`BatchRecommendationsResponse` contains:

- `recommendations` (`SymbolMap<Recommendation>`): Recommendations grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch options

Fetch options chains for all symbols concurrently.

```rust capture-output
use finance_query::{Ticker, Tickers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch options for all symbols (nearest expiration)
    let response = tickers.options(None).await?;

    // Process options
    for (symbol, options) in &response.options {
        let exp_dates = options.expiration_dates();
        println!("{}: {} expirations", symbol, exp_dates.len());

        // Show calls and puts count for nearest expiration
        let calls = options.calls();
        let puts = options.puts();
        println!("  Calls: {} contracts", calls.len());
        println!("  Puts: {} contracts", puts.len());
    }

    // Fetch for a specific expiration date
    let later = response
        .options
        .get("AAPL")
        .and_then(|options| options.expiration_dates().get(1).copied());
    let response = tickers.options(later).await?;
    println!("Fetched options for {} symbols", response.options.len());
    Ok(())
}
```

```text soothfast-output
MSFT: 21 expirations
  Calls: 63 contracts
  Puts: 44 contracts
AAPL: 23 expirations
  Calls: 48 contracts
  Puts: 39 contracts
```

### Response structure

`BatchOptionsResponse` contains:

- `options` (`SymbolMap<Options>`): Options chains grouped by symbol, in input order. Each `Options` serializes as `underlyingSymbol`, `expirationDates`, `strikes` and `chains`
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Batch indicators

!!! note "Feature flag required"
    Batch indicators require the `indicators` feature:

    ```toml
    [dependencies]
    finance-query = { version = "4.0.0-rc.3", features = ["indicators"] }
    ```

Fetch technical indicators for all symbols concurrently.

```rust capture-output feature=indicators
use finance_query::{Interval, Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Fetch indicators for all symbols
    let response = tickers
        .indicators(Interval::OneDay, TimeRange::OneMonth)
        .await?;

    // Process indicators
    for (symbol, indicators) in &response.indicators {
        println!("{} Indicators:", symbol);

        if let Some(rsi) = indicators.rsi_14 {
            println!("  RSI(14): {:.2}", rsi);
        }

        if let Some(sma) = indicators.sma_20 {
            println!("  SMA(20): {:.2}", sma);
        }

        if let Some(macd) = &indicators.macd
            && let Some(line) = macd.line
        {
            println!("  MACD: {:.2}", line);
        }
    }
    Ok(())
}
```

```text soothfast-output
AAPL Indicators:
  RSI(14): 75.87
  SMA(20): 305.52
MSFT Indicators:
  RSI(14): 55.97
  SMA(20): 381.16
```

### Response structure

`BatchIndicatorsResponse` contains:

- `indicators` (`SymbolMap<IndicatorsSummary>`): Indicators grouped by symbol, in input order
- `errors` (`SymbolMap<SymbolError>`): Error messages grouped by symbol, in input order

## Event calendar

`calendar(until)` collects every symbol's upcoming events (earnings, dividends,
and standard monthly options expirations) from today through `until` inclusive,
fetched concurrently (bounded by `max_concurrency`). It returns a
`BatchCalendarResponse`: `events` maps each symbol to its events sorted
ascending by timestamp, and `errors` holds the symbols whose quote or options
fetch failed (such a symbol keeps the events that did load in `events`). When an `ECONOMIC` provider serves release dates, market-wide economic releases
in the same window are in `economic`, once. If that fetch fails with an error a retry may fix (rate limit, timeout, server or network), `economic` is empty and `economic_error` holds the failure. The window is the same as
`Ticker::calendar`'s, and a date more than a day before today's New York date
returns `FinanceError::InvalidParameter`. See the [Ticker event calendar](ticker.md#event-calendar)
section for the `CalendarEvent` / `EventKind` shapes.

```rust capture-output
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(["AAPL", "MSFT", "TSLA"]).await?;
    let until = chrono::Utc::now().date_naive() + chrono::Days::new(30);
    let calendar = tickers.calendar(until).await?;

    for events in calendar.events.values() {
        for event in events {
            println!("{} {:?} {:?}", event.date, event.symbol, event.event);
        }
    }
    Ok(())
}
```

```text soothfast-output
2026-07-30 Some("AAPL") Earnings { eps_estimate_low: Some(1.83), eps_estimate_avg: Some(1.89396), eps_estimate_high: Some(1.99), revenue_estimate_avg: Some(108881511420), is_estimate: Some(true) }
2026-07-29 Some("MSFT") Earnings { eps_estimate_low: Some(4.07), eps_estimate_avg: Some(4.23972), eps_estimate_high: Some(4.89), revenue_estimate_avg: Some(87672487440), is_estimate: Some(true) }
2026-07-22 Some("TSLA") Earnings { eps_estimate_low: Some(0.31), eps_estimate_avg: Some(0.53673), eps_estimate_high: Some(0.74), revenue_estimate_avg: Some(26364265520), is_estimate: Some(true) }
```

## Batch response utility methods

All batch response types expose three convenience methods:

```rust capture-output covers=finance_query::BatchQuotesResponse
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;
    let response = tickers.quotes().await?;

    println!("Successful: {}", response.success_count());
    println!("Failed:     {}", response.error_count());

    if !response.all_successful() {
        for (symbol, error) in &response.errors {
            eprintln!("Failed to fetch {}: {}", symbol, error);
        }
    }
    Ok(())
}
```

```text soothfast-output
Successful: 2
Failed:     0
```

<!-- soothfast:bind finance_query::BatchQuotesResponse -->

| Method | Description |
|--------|-------------|
| `success_count()` | Number of successfully fetched items |
| `error_count()` | Number of failed symbols |
| `all_successful()` | `true` if no errors occurred |

<!-- /soothfast:bind -->

## Dynamic symbol management

Add or remove symbols from a `Tickers` instance after creation. Use it to manage watchlists or portfolios.

```rust capture-output
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Start with initial symbols
    let mut tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;
    println!("Initial symbols: {:?}", tickers.symbols());

    // Add more symbols
    tickers.add_symbols(["GOOGL", "TSLA", "NVDA"]);
    println!("After adding: {:?}", tickers.symbols());

    // Remove symbols (also clears their cached data)
    tickers.remove_symbols(["MSFT", "TSLA"]);
    println!("After removing: {:?}", tickers.symbols());

    // Fetch quotes for current symbols
    let response = tickers.quotes().await?;
    // Response will only include AAPL, GOOGL, NVDA
    println!("Fetched {} quotes", response.success_count());
    Ok(())
}
```

```text soothfast-output
Initial symbols: ["AAPL", "MSFT"]
After adding: ["AAPL", "MSFT", "GOOGL", "TSLA", "NVDA"]
After removing: ["AAPL", "GOOGL", "NVDA"]
```

!!! warning "Cache clearing"
    When you remove symbols using `remove_symbols()`, all cached data for those symbols is also cleared.

## Individual access

You can also access individual symbols from the `Tickers` instance. If the data is already cached from a batch operation, it returns immediately. If not, `quote()` and `chart()` each run the matching batch fetch for every symbol and return the requested one.

```rust capture-output
use finance_query::format::Raw;
use finance_query::{Interval, Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT"]).await?;

    // Get single quote (uses cache if available)
    let aapl = tickers.quote::<Raw>("AAPL").await?;

    // Get single chart (uses cache if available)
    let msft_chart = tickers
        .chart("MSFT", Interval::OneDay, TimeRange::OneMonth)
        .await?;

    println!("{}: price={:?}", aapl.symbol, aapl.regular_market_price);
    println!(
        "{}: candles={}",
        msft_chart.symbol,
        msft_chart.candles.len()
    );
    Ok(())
}
```

```text soothfast-output
AAPL: price=Some(333.74)
MSFT: candles=20
```

## Caching

`Tickers` caching is on by default with a 60-second TTL. Use `.cache(Duration)` to change how long a response is reused, `.cache_forever()` to keep it for the handle's lifetime, or `.no_cache()` to fetch fresh on every call.

```rust capture-output
use finance_query::Tickers;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Bound reuse to a 30-second TTL
    let tickers = Tickers::builder(vec!["AAPL", "MSFT"])
        .cache(Duration::from_secs(30))
        .build()
        .await?;

    // First call: Network request, result cached for 30s
    let response1 = tickers.quotes().await?;

    // Second call within TTL: Returns cached data (no network request)
    let response2 = tickers.quotes().await?;

    // Clear all caches to force fresh data
    tickers.clear_cache().await;
    let response3 = tickers.quotes().await?; // Network request

    // Or clear selectively:
    tickers.clear_quote_cache().await; // Quotes only
    tickers.clear_chart_cache().await; // Charts, sparks, events and indicator summaries

    println!(
        "response1={} response2={} response3={}",
        response1.quotes.len(),
        response2.quotes.len(),
        response3.quotes.len(),
    );
    Ok(())
}
```

```text soothfast-output
response1=2 response2=2 response3=2
```

| Method | Clears |
|--------|--------|
| `clear_cache()` | All cached data (quotes, charts, financials, news, etc.) |
| `clear_quote_cache()` | Quote data only |
| `clear_chart_cache()` | Charts, spark data, events (dividends/splits/capital gains) and, with the `indicators` feature, indicator summaries |

## Best practices

!!! tip "Optimize batch operations"
    - Group symbols. Use `Tickers` whenever you need data for multiple symbols (e.g., a portfolio or watchlist).
    - Handle partial failures. Check the `errors` map in every response. An invalid symbol is reported there and does not fail the batch.
    - Reuse instances. Keep the `Tickers` instance alive to benefit from caching across multiple operations.

    ```rust no_run
    use finance_query::{Interval, Tickers, TimeRange};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        // Good: Reuse Tickers instance for multiple operations
        let tickers = Tickers::builder(vec!["AAPL", "GOOGL", "INVALID", "MSFT"]).logo().build().await?;

        // First operation - fetches data
        let quotes_response = tickers.quotes().await?;

        // Handle partial failures - check which symbols failed
        for (symbol, error) in &quotes_response.errors {
            println!("Failed to fetch {}: {}", symbol, error);
        }

        // Process successful results
        for (symbol, quote) in &quotes_response.quotes {
            let price = quote.regular_market_price.as_ref().and_then(|v| v.raw).unwrap_or(0.0);
            println!("{}: ${:.2}", symbol, price);
        }

        // Second operation: charts are cached separately from quotes, so this fetches
        let charts_response = tickers.charts(Interval::OneDay, TimeRange::OneMonth).await?;
        Ok(())
    }
    ```

## Next steps

- [Ticker API](ticker.md): Detailed operations for single symbols (financials, options, news)
- [Backtesting](backtesting.md): Portfolio backtesting across multiple symbols with `Tickers::backtest()`
- [DataFrame Support](dataframe.md): Convert batch responses to Polars DataFrames for analysis
- [Configuration](configuration.md): Customize regional settings and network options
