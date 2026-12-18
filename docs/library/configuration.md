# Configuration

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: TickerBuilder](https://docs.rs/finance-query/latest/finance_query/struct.TickerBuilder.html)

This guide covers configuring `Ticker` and `Tickers`: regions, languages, network settings, intervals and providers.

## Regional settings

Yahoo Finance returns different data depending on the language and region a request carries.

### Using regions (recommended)

The `Region` enum sets the language and region codes as a matching pair:

```rust no_run covers=finance_query::Region
use finance_query::{Ticker, Region};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // French stock with France locale
    let ticker = Ticker::builder("MC.PA")
        .region(Region::France)
        .build()
        .await?;

    // German stock with German locale
    let ticker = Ticker::builder("SAP.DE")
        .region(Region::Germany)
        .build()
        .await?;

    // UK stock with UK locale
    let ticker = Ticker::builder("HSBA.L")
        .region(Region::UnitedKingdom)
        .build()
        .await?;
    Ok(())
}
```

Supported regions:

<!-- soothfast:bind finance_query::Region -->

| Region | Language Code | Region Code |
|---------|---------------|-------------|
| `Argentina` | es-AR | AR |
| `Australia` | en-AU | AU |
| `Brazil` | pt-BR | BR |
| `Canada` | en-CA | CA |
| `China` | zh-CN | CN |
| `Denmark` | da-DK | DK |
| `Finland` | fi-FI | FI |
| `France` | fr-FR | FR |
| `Germany` | de-DE | DE |
| `Greece` | el-GR | GR |
| `HongKong` | zh-Hant-HK | HK |
| `India` | en-IN | IN |
| `Israel` | he-IL | IL |
| `Italy` | it-IT | IT |
| `Japan` | ja-JP | JP |
| `Korea` | ko-KR | KR |
| `Malaysia` | ms-MY | MY |
| `Mexico` | es-MX | MX |
| `NewZealand` | en-NZ | NZ |
| `Norway` | nb-NO | NO |
| `Portugal` | pt-PT | PT |
| `Qatar` | ar-QA | QA |
| `Russia` | ru-RU | RU |
| `Singapore` | en-SG | SG |
| `Spain` | es-ES | ES |
| `Sweden` | sv-SE | SE |
| `Taiwan` | zh-TW | TW |
| `Thailand` | th-TH | TH |
| `Turkey` | tr-TR | TR |
| `UnitedKingdom` | en-GB | GB |
| `UnitedStates` | en-US | US (default) |
| `Vietnam` | vi-VN | VN |

<!-- /soothfast:bind -->

### Manual language and region

For custom configurations, set language and region separately:

```rust no_run
use finance_query::Ticker;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::builder("AAPL")
        .lang("en-US")
        .region_code("US")
        .build()
        .await?;
    Ok(())
}
```

Language and region should match. A mismatched pair (e.g., `de-DE` with `US` region) may produce inconsistent results.

The language is a hint sent to the provider and never translates response text, with or without the `translation` feature. To translate text fields, call `.translate_to(Lang)` on the builder; see [Translations](translation.md).

## Network settings

### Timeout

Set the HTTP request timeout (default: 10 seconds):

```rust no_run
use finance_query::Ticker;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::builder("AAPL")
        .timeout(Duration::from_secs(60))  // 60 second timeout
        .build()
        .await?;
    Ok(())
}
```

### Proxy

Configure an HTTP proxy:

```rust no_run
use finance_query::Ticker;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::builder("AAPL")
        .proxy("http://proxy.example.com:8080")
        .build()
        .await?;

    // With authentication
    let ticker = Ticker::builder("AAPL")
        .proxy("http://user:pass@proxy.example.com:8080")
        .build()
        .await?;
    Ok(())
}
```

Proxy schemes:

- HTTP proxies: `http://proxy.example.com:8080`
- HTTPS proxies: `https://proxy.example.com:8080`
- SOCKS proxies are not supported: the HTTP client is built without SOCKS support

## Batch operations (`Tickers`)

Configure `Tickers` for batch operations:

```rust no_run
use finance_query::{Tickers, Region};
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::builder(vec!["2330.TW", "2317.TW", "2454.TW"])
        .region(Region::Taiwan)
        .timeout(Duration::from_secs(60))
        .build()
        .await?;
    Ok(())
}
```

`Tickers` supports the same builder methods as `Ticker`:

- `.region(Region)`
- `.lang(String)`
- `.region_code(String)`
- `.timeout(Duration)`
- `.proxy(String)`
- `.translate_to(Lang)` (`translation` feature)

## Intervals and time ranges

### Chart intervals

<!-- soothfast:bind finance_query::Interval -->
When fetching chart data, choose an interval. This block runs as a
real test, so every variant below exists on `Interval`:
<!-- /soothfast:bind -->

```rust capture-output covers=finance_query::Interval
use finance_query::Interval;

// Intraday trading
let _ = Interval::OneMinute; // 1m candles
let _ = Interval::FiveMinutes; // 5m candles
let _ = Interval::FifteenMinutes; // 15m candles
let _ = Interval::ThirtyMinutes; // 30m candles
let _ = Interval::OneHour; // 1h candles

// Daily and longer
let _ = Interval::OneDay; // Daily candles (most common)
let _ = Interval::OneWeek; // Weekly candles
let _ = Interval::OneMonth; // Monthly candles
let _ = Interval::ThreeMonths; // Quarterly candles

println!("OneMinute.as_str() = {:?}", Interval::OneMinute.as_str());
println!("OneDay.as_str()    = {:?}", Interval::OneDay.as_str());
```

```text soothfast-output
OneMinute.as_str() = "1m"
OneDay.as_str()    = "1d"
```

### Time ranges

<!-- soothfast:bind finance_query::TimeRange -->
Time ranges span from a single day to the full available history. This block
also runs as a real test against the `TimeRange` enum:
<!-- /soothfast:bind -->

```rust capture-output covers=finance_query::TimeRange
use finance_query::TimeRange;

// Short term
let _ = TimeRange::OneDay; // 1 day
let _ = TimeRange::FiveDays; // 5 days
let _ = TimeRange::OneMonth; // 1 month
let _ = TimeRange::ThreeMonths; // 3 months
let _ = TimeRange::SixMonths; // 6 months

// Long term
let _ = TimeRange::OneYear; // 1 year
let _ = TimeRange::TwoYears; // 2 years
let _ = TimeRange::FiveYears; // 5 years
let _ = TimeRange::TenYears; // 10 years
let _ = TimeRange::YearToDate; // From Jan 1 of current year
let _ = TimeRange::Max; // All available history

println!("OneMonth.as_str() = {:?}", TimeRange::OneMonth.as_str());
println!("Max.as_str()      = {:?}", TimeRange::Max.as_str());
```

```text soothfast-output
OneMonth.as_str() = "1mo"
Max.as_str()      = "max"
```

### Interval and range compatibility

Not all interval/range combinations are valid. Yahoo Finance enforces these restrictions:

| Interval | Valid ranges |
|----------|--------------|
| 1m, 5m | 1d, 5d (max 7 days of intraday data) |
| 15m, 30m | 1d, 5d, 1mo (max ~60 days) |
| 1h | 1d, 5d, 1mo, 3mo, 6mo, 1y, 2y (max ~2 years) |
| 1d, 1wk, 1mo, 3mo | All ranges |

Example:

```rust no_run
use finance_query::{Ticker, Interval, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    // Valid
    let daily = ticker.chart(Interval::OneDay, TimeRange::OneYear).await?;
    let intraday = ticker.chart(Interval::FiveMinutes, TimeRange::OneDay).await?;

    // Invalid - will return error
    // let invalid = ticker.chart(Interval::OneMinute, TimeRange::OneMonth).await?;
    Ok(())
}
```

## Financial statement frequencies

Financial statements take a frequency:

```rust no_run
use finance_query::{Frequency, StatementType, Ticker};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    // Annual statements (default)
    let income_annual = ticker.financials(
        StatementType::Income,
        Frequency::Annual
    ).await?;

    // Quarterly statements
    let income_quarterly = ticker.financials(
        StatementType::Income,
        Frequency::Quarterly
    ).await?;
    Ok(())
}
```

## Dates and timestamps

Dates are `YYYY-MM-DD` strings, such as the `from` and `to` bounds of a stock bar request. Instants are epoch integers: seconds for chart, stock bar and option expiration timestamps, and milliseconds on streaming ticks, as in `timestamp_ms`.

## Value formatting

`quote()` is generic over the output format, so you can choose the representation you want at call sites.

```rust no_run
use finance_query::Ticker;
use finance_query::format::{Both, Pretty, Raw};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    let raw = ticker.quote::<Raw>().await?;       // numeric fields (Option<f64>, Option<i64>)
    let pretty = ticker.quote::<Pretty>().await?; // formatted strings (Option<String>)
    let both = ticker.quote::<Both>().await?;     // raw + formatted pair
    Ok(())
}
```

For quote sub-modules (like `financial_data()` or `default_key_statistics()`), the return type is still the Both format, so use `.raw` to access the numeric values.

## Provider configuration

Configure which data providers to use and how they're initialized.

### Provider API keys

API keys for each provider are read from environment variables:

| Provider | Env var | Feature flag |
|----------|---------|-------------|
| Massive | `MASSIVE_API_KEY` (or `POLYGON_API_KEY`) | `massive` |
| FMP | `FMP_API_KEY` | `fmp` |
| Alpha Vantage | `ALPHAVANTAGE_API_KEY` | `alphavantage` |
| FRED | `FRED_API_KEY` | `fred` |
| BLS | `BLS_API_KEY` *(optional)* | `bls` |
| SEC EDGAR | `EDGAR_EMAIL` *(contact email)* | *(always available)* |
| CoinGecko | *(keyless)* | `coingecko` |
| Yahoo Finance | *(keyless, automatic)* | *(always available)* |

`TickerBuilder::build()` reads the keys itself, so no manual init call is needed.

```bash
export MASSIVE_API_KEY="your-massive-key"
export FMP_API_KEY="your-fmp-key"
```

### Provider selection

```rust no_run feature=massive
use finance_query::{Capability, Fetch, Provider, Providers, Ticker};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Default: Yahoo Finance only
    let ticker = Ticker::new("AAPL").await?;

    // Route specific capabilities to preferred providers (routing lives on Providers::builder)
    // (requires the `massive` and `fmp` features)
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
        .route(Capability::FUNDAMENTALS, [Provider::Fmp, Provider::Yahoo])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let ticker = providers.ticker("AAPL").build().await?;
    Ok(())
}
```

To skip the default Yahoo session, name the providers to initialize with `providers([...])`. Providers named in routes are added automatically.

See [Multi-Provider Architecture](providers/index.md) for the complete provider reference.

### Keyed provider options

`api_key(provider, key)` scopes a key to one `Providers` instance. Two options apply to that key:

- `requests_per_minute(provider, limit)` sets the key's request budget. Instances using the same key share one budget: the most recently built instance that sets it wins, and instances that leave it unset keep the current rate.
- `endpoint(provider, origin)` sends the provider's requests to a compatible HTTPS service or a local HTTP fixture without changing process-wide settings. Credentials, query strings, paths and non-loopback HTTP origins are rejected, and page continuations cannot leave the origin.

Both need an explicit key, and `build()` rejects them for a provider that is not configured or does not support them. Massive, FMP and Alpha Vantage support both. FRED supports `endpoint` and keeps the key requirement. The keyless FiscalData, DefiLlama, CoinGecko and Nasdaq support `endpoint` alone and need no key; Alpha Vantage's mock serves `/query` and Nasdaq's serves `/api/...`; DefiLlama's protocol and stablecoin requests both go to the one origin.

Yahoo is keyless too, and its one origin serves every Yahoo host, so a mock must also serve `/v1/test/getcrumb`. EDGAR is keyless as well, and its one origin serves `www.sec.gov`, `data.sec.gov` and `efts.sec.gov` (their paths do not overlap). It still needs the contact email from `edgar::init` or `EDGAR_EMAIL`. Under an endpoint EDGAR does not share its CIK cache, follows no redirects and refuses other SEC hosts such as `xbrl.sec.gov`. Requests to an unknown Yahoo host fail rather than reach live Yahoo, and a redirect is never followed. `finance::fear_and_greed` reads alternative.me, which `endpoint` does not cover.

`Providers::scope(future)` applies an instance's keys and endpoints to code that takes no `Providers`: the `finance::*` functions, `Ticker::new` and `builder`, and `Tickers::new` and `builder`. The scope does not cross `tokio::spawn`; a handle keeps the origin it captured when it was built.

```rust no_run
use finance_query::{Provider, Providers, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .endpoint(Provider::Yahoo, "http://127.0.0.1:8080")
        .build()
        .await?;
    let trending = providers.scope(finance::trending(None)).await?;
    Ok(())
}
```

```rust no_run feature=massive
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .providers([Provider::Massive])
        .api_key(Provider::Massive, std::env::var("MASSIVE_API_KEY")?)
        .requests_per_minute(Provider::Massive, 300)
        .route(Capability::CHART, [Provider::Massive])
        .build()
        .await?;
    Ok(())
}
```

## Best practices

!!! tip "Match symbols to regions"
    - Use the `Region` enum when possible. It pairs the lang and region codes correctly.
    - Match symbols to regions. Use the regional settings that fit each symbol:
        - US stocks (`AAPL`, `MSFT`): `Region::UnitedStates`
        - Taiwan stocks (`2330.TW`): `Region::Taiwan`
        - UK stocks (`HSBA.L`): `Region::UnitedKingdom`

    ```rust no_run
    use finance_query::{Region, Ticker, format::Raw};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        // US stock
        let apple = Ticker::builder("AAPL")
            .region(Region::UnitedStates)
            .logo()
            .build()
            .await?;

        // Taiwan stock
        let tsmc = Ticker::builder("2330.TW")
            .region(Region::Taiwan)
            .logo()
            .build()
            .await?;

        // German stock
        let sap = Ticker::builder("SAP.DE")
            .region(Region::Germany)
            .logo()
            .build()
            .await?;

        // Fetch quotes in parallel
        let (apple_quote, tsmc_quote, sap_quote) = tokio::join!(
            apple.quote::<Raw>(),
            tsmc.quote::<Raw>(),
            sap.quote::<Raw>()
        );
        println!("{:?} {:?} {:?}", apple_quote?.symbol, tsmc_quote?.symbol, sap_quote?.symbol);
        Ok(())
    }
    ```

!!! tip "Configure timeouts and proxies"
    - Set timeouts to fit the network. The default is 10s; increase it for slow connections.
    - Share configuration. Create one config and reuse it across tickers.
    - Choose an interval that fits the analysis:
        - Intraday analysis: 1m, 5m, 15m
        - Daily charts: 1d
        - Long-term trends: 1wk, 1mo

    ```rust no_run
    use finance_query::Ticker;
    use std::time::Duration;

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        // Configure for corporate network with proxy and longer timeout
        let ticker = Ticker::builder("AAPL")
            .proxy("http://corporate-proxy.company.com:8080")
            .timeout(Duration::from_secs(45))
            .build()
            .await?;
        Ok(())
    }
    ```

## Next steps

- [Getting started](getting-started.md): Feature flags and initial setup
- [Ticker API](ticker.md): Full single-symbol API reference
- [Batch Tickers](tickers.md): Batch operations with shared configuration
