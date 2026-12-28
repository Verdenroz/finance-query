# Futures

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: domains::FuturesContract](https://docs.rs/finance-query/latest/finance_query/struct.FuturesContract.html)

The `FuturesContract` handle fetches quote, chart, and history data for futures contracts. Yahoo Finance serves quotes on the default route, the same way it resolves equity quotes, and needs no feature flag or API key. Massive is available as an alternate quote source, and CFTC serves Commitments of Traders positioning data (see [Commitments of Traders](#commitments-of-traders) below).

## Getting a handle

`Providers::builder().build()` with no `.route()` call already serves futures quotes, because Yahoo is the default for unrouted capabilities. Yahoo resolves futures symbols the same way it resolves equities (e.g. `"ES=F"` for the E-mini S&P 500):

```rust no_run
use finance_query::{Interval, Providers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder().build().await?;
    let contract = providers.futures("ES=F");
    let quote = contract.quote().await?;
    let chart = contract.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    let history = contract.history(TimeRange::OneMonth).await?;
    println!("{}: {:?} ({} candles)", quote.symbol, quote.price, chart.candles.len() + history.candles.len());
    Ok(())
}
```

### Alternative: Massive

Route `Capability::FUTURES` to `Provider::Massive` for an alternate quote source. Massive takes a specific contract ticker: the product code, a month code and the last digit of the year (e.g. `"ESZ6"` for the December 2026 E-mini S&P 500). A bare product code such as `"ES"` is not found. Every provider on the route receives the same symbol, and Yahoo names futures with `=F` (`"ES=F"`), so a Yahoo fallback behind Massive would receive `"ESZ6"` rather than a Yahoo futures symbol. Fetch `"ES=F"` through a separate handle on a Yahoo route instead. Set `MASSIVE_API_KEY` in your environment before calling `build()`:

```rust no_run feature=massive
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::FUTURES, [Provider::Massive])
        .build()
        .await?;
    let contract = providers.futures("ESZ6");
    let quote = contract.quote().await?;
    println!("{}: {:?}", quote.symbol, quote.price);
    Ok(())
}
```

## Quote

`quote()` returns a [`FuturesQuote`](https://docs.rs/finance-query/latest/finance_query/struct.FuturesQuote.html) with the current contract price and metadata.

`FuturesQuote` fields:

<!-- soothfast:bind finance_query::FuturesQuote -->

| Field | Type | Description |
|-------|------|-------------|
| `symbol` | `String` | Contract ticker symbol (e.g., `"ESM26"`) |
| `name` | `Option<String>` | Human-readable contract name |
| `underlying` | `Option<String>` | Product code of the underlying (e.g., `"ES"`) from Massive; `None` from Yahoo |
| `exchange` | `Option<String>` | Exchange where the contract trades |
| `expiration_date` | `Option<NaiveDate>` | Contract expiry date |
| `price` | `Option<f64>` | Current contract price |
| `change` | `Option<f64>` | Price change |
| `change_percent` | `Option<f64>` | Price change as a percentage (e.g. `9.62` for 9.62%) |
| `open_interest` | `Option<f64>` | Number of outstanding contracts |
| `volume` | `Option<f64>` | Session volume in contracts |
| `timestamp` | `Option<i64>` | Unix timestamp of the last update, in seconds |

<!-- /soothfast:bind -->

This field-verification helper compiles as a real test, so the table above
cannot drift from the type:

```rust capture-output covers=finance_query::FuturesQuote
use finance_query::{FuturesQuote, NaiveDate, init};

// `FuturesQuote` is #[non_exhaustive] outside the crate, so build it with `init!`.
// With live data: `providers.futures("ES=F").quote().await?`.
let quote = init!(FuturesQuote {
    symbol: "ESM26".to_string(),
    name: Some("E-mini S&P 500 Jun 2026".to_string()),
    underlying: Some("ES".to_string()),
    exchange: Some("CME".to_string()),
    expiration_date: NaiveDate::from_ymd_opt(2026, 6, 19),
    price: Some(5432.25),
    change: Some(12.50),
    change_percent: Some(0.23),
    open_interest: Some(1_850_000.0),
    volume: Some(920_000.0),
    timestamp: Some(1_718_000_000),
});

fn verify_futures_quote_fields(q: FuturesQuote) {
    let _: String = q.symbol;
    let _: Option<String> = q.name;
    let _: Option<String> = q.underlying;
    let _: Option<String> = q.exchange;
    let _: Option<NaiveDate> = q.expiration_date;
    let _: Option<f64> = q.price;
    let _: Option<f64> = q.change;
    let _: Option<f64> = q.change_percent;
    let _: Option<f64> = q.open_interest;
    let _: Option<f64> = q.volume;
    let _: Option<i64> = q.timestamp;
}
verify_futures_quote_fields(quote.clone());

println!("symbol = {}", quote.symbol);
println!("price = {:?}", quote.price);
println!("open_interest = {:?}", quote.open_interest);
```

```text soothfast-output
symbol = ESM26
price = Some(5432.25)
open_interest = Some(1850000.0)
```

## Chart

`chart(interval, range)` returns OHLCV candles for the requested interval and time range.

## History

`history(range)` is a convenience wrapper around `chart` that picks the default interval for the given range via [`TimeRange::default_interval`](https://docs.rs/finance-query/latest/finance_query/enum.TimeRange.html#method.default_interval).

## Indicators & risk

`indicators(interval, range)` / `indicator(kind, interval, range)` (requires
the `indicators` feature) and `risk(interval, range)` (requires the `risk`
feature) compute from this handle's own chart data:

```rust no_run feature=risk
use finance_query::indicators::Indicator;
use finance_query::{Interval, Providers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder().build().await?;
    let contract = providers.futures("ES=F");

    let summary = contract
        .indicators(Interval::OneDay, TimeRange::ThreeMonths)
        .await?;
    if let Some(rsi) = summary.rsi_14 {
        println!("RSI(14): {:.2}", rsi);
    }

    let rsi_21 = contract
        .indicator(Indicator::rsi(21), Interval::OneDay, TimeRange::ThreeMonths)
        .await?;

    let risk = contract.risk(Interval::OneDay, TimeRange::OneYear).await?;
    if let Some(var_95) = risk.var_95 {
        println!("VaR 95%:      {:.2}%", var_95 * 100.0);
    }
    println!("Max Drawdown: {:.2}%", risk.max_drawdown * 100.0);
    Ok(())
}
```

`risk` takes no benchmark parameter. `beta` is always `None`, since futures
contracts have no natural benchmark to compare against.

## Commitments of traders

`commitments_of_traders(range)` fetches weekly CFTC positioning data for this contract, either for a `(start, end)` date range or, with `None`, the latest two years. See the [CFTC provider page](providers/cftc.md) for symbol resolution, field meanings, and a full example. It is a separate operation from `quote()`: CFTC has no price data, so route `FUTURES` to `[Provider::Cftc, Provider::Yahoo]` (or `Provider::Massive`) to get both quotes and positioning from one handle.

## Provider reference

- [Yahoo Finance](getting-started.md): default keyless quote source, no feature flag required.
- [Massive](providers/massive.md): alternate quote source (`massive` feature).
- [CFTC](providers/cftc.md): Commitments of Traders positioning only, not quotes (`cftc` feature).
