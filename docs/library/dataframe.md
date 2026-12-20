# DataFrame support

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: ToDataFrame](https://docs.rs/finance-query/latest/finance_query/derive.ToDataFrame.html)

Finance Query provides optional Polars DataFrame conversion for data analysis workflows.

!!! warning "Feature flag required"
    DataFrame support requires the `dataframe` feature flag. Add it to your `Cargo.toml`:

    ```toml
    [dependencies]
    finance-query = { version = "4.0.0-rc.2", features = ["dataframe"] }
    polars = { version = "0.55", default-features = false, features = ["lazy", "csv", "parquet", "json", "rolling_window", "temporal"] }
    ```

    The `finance_query::polars` re-export exists so type names in public
    signatures resolve to the same version. It enables `lazy`, `polars-ops`,
    `fmt`, `dtype-struct`, `dtype-datetime`, `dtype-date`, `dtype-categorical`,
    `dtype-u8`, `timezones` and `streaming`, so add `polars` yourself for the
    other features your code needs. Cargo unifies the two into one build. Drop
    `csv`, `parquet`, `json` and `rolling_window` from the line above if you
    don't use them.

## Overview

The `dataframe` feature enables `.to_dataframe()` methods on many response types, which convert them into Polars DataFrames for data manipulation and analysis.

Supported types:

- Charts: `Chart`, `Candle`
- Quotes: `Quote`, market summary quotes, trending quotes
- Corporate events: `Dividend`, `Split`, `CapitalGain`
- Screeners: Screener results
- Search and lookup: Search results, lookup results
- Options: Options contracts, options chains
- Recommendations: Recommended symbols
- Sector and industry: Company lists, ETFs, performance data
- News: News articles
- Indicators: Technical indicators summary
- Market data: Exchanges, currencies, market hours

The Polars conversion path is deliberately outside the measured performance
gate, because Polars itself accounts for most of the cost of building a
DataFrame.

## Basic usage

### Chart data

Convert historical OHLCV data to DataFrame:

```rust capture-output feature=dataframe covers=finance_query::Candle
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;

    // Convert to DataFrame
    let df = chart.to_dataframe()?;

    println!("{}", df);
    Ok(())
}
```

```text soothfast-output
shape: (21, 8)
┌────────────┬────────────┬────────────┬────────────┬───────────┬──────────┬───────────┬───────────┐
│ timestamp  ┆ open       ┆ high       ┆ low        ┆ close     ┆ volume   ┆ adj_close ┆ provider_ │
│ ---        ┆ ---        ┆ ---        ┆ ---        ┆ ---       ┆ ---      ┆ ---       ┆ id        │
│ datetime[μ ┆ f64        ┆ f64        ┆ f64        ┆ f64       ┆ i64      ┆ f64       ┆ ---       │
│ s, UTC]    ┆            ┆            ┆            ┆           ┆          ┆           ┆ str       │
╞════════════╪════════════╪════════════╪════════════╪═══════════╪══════════╪═══════════╪═══════════╡
│ 2026-10-28 ┆ 346.920013 ┆ 347.179993 ┆ 343.519989 ┆ 343.82998 ┆ 35714300 ┆ 343.56893 ┆ yahoo     │
│ 13:30:00   ┆            ┆            ┆            ┆ 7         ┆          ┆ 9         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-10-29 ┆ 348.0      ┆ 351.429993 ┆ 347.299988 ┆ 348.91000 ┆ 42582100 ┆ 348.64511 ┆ yahoo     │
│ 13:30:00   ┆            ┆            ┆            ┆ 4         ┆          ┆ 1         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-10-30 ┆ 346.720001 ┆ 349.190002 ┆ 334.350006 ┆ 344.63000 ┆ 67841600 ┆ 344.36834 ┆ yahoo     │
│ 13:30:00   ┆            ┆            ┆            ┆ 5         ┆          ┆ 7         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-11-02 ┆ 342.670013 ┆ 343.799988 ┆ 335.820007 ┆ 338.32000 ┆ 64757700 ┆ 338.06314 ┆ yahoo     │
│ 14:30:00   ┆            ┆            ┆            ┆ 7         ┆          ┆ 1         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-11-03 ┆ 325.579987 ┆ 334.5      ┆ 325.329987 ┆ 331.89999 ┆ 63160000 ┆ 331.64801 ┆ yahoo     │
│ 14:30:00   ┆            ┆            ┆            ┆ 4         ┆          ┆           ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ …          ┆ …          ┆ …          ┆ …          ┆ …         ┆ …        ┆ …         ┆ …         │
│ 2026-11-19 ┆ 352.910004 ┆ 355.279999 ┆ 346.470001 ┆ 349.20999 ┆ 40906900 ┆ 349.20999 ┆ yahoo     │
│ 14:30:00   ┆            ┆            ┆            ┆ 1         ┆          ┆ 1         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-11-20 ┆ 352.869995 ┆ 354.339996 ┆ 340.559998 ┆ 342.55999 ┆ 80692500 ┆ 342.55999 ┆ yahoo     │
│ 14:30:00   ┆            ┆            ┆            ┆ 8         ┆          ┆ 8         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-11-23 ┆ 347.869995 ┆ 352.600006 ┆ 345.440002 ┆ 349.07998 ┆ 58588700 ┆ 349.07998 ┆ yahoo     │
│ 14:30:00   ┆            ┆            ┆            ┆ 7         ┆          ┆ 7         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-11-24 ┆ 348.059998 ┆ 354.399994 ┆ 345.880005 ┆ 354.07000 ┆ 41270400 ┆ 354.07000 ┆ yahoo     │
│ 14:30:00   ┆            ┆            ┆            ┆ 7         ┆          ┆ 7         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
│ 2026-11-25 ┆ 353.480011 ┆ 356.75     ┆ 345.130005 ┆ 355.57998 ┆ 54285300 ┆ 355.57998 ┆ yahoo     │
│ 14:30:00   ┆            ┆            ┆            ┆ 7         ┆          ┆ 7         ┆           │
│ UTC        ┆            ┆            ┆            ┆           ┆          ┆           ┆           │
└────────────┴────────────┴────────────┴────────────┴───────────┴──────────┴───────────┴───────────┘
```

Chart DataFrame columns:

<!-- soothfast:bind finance_query::Candle -->

- `timestamp` (Datetime, UTC) - Bar time
- `open` (f64) - Opening price
- `high` (f64) - High price
- `low` (f64) - Low price
- `close` (f64) - Closing price
- `volume` (f64) - Trading volume
- `adj_close` (Option<f64>) - Adjusted close price (accounts for splits/dividends)

<!-- /soothfast:bind -->

`Chart::to_dataframe()` leads with a `symbol` column, so frames of several charts stack and stay distinguishable. For daily-or-longer intervals (`1d`, `5d`, `1wk`, `1mo`, `3mo`) it also adds a `date` (Date) column after `timestamp`: the trading date in the exchange's own time zone (`exchange_timezone_name`, UTC when the provider gives none or the name is not recognised). The `timestamp` stays in UTC, so a Tokyo bar that opens at 09:00 JST has a `timestamp` on the previous UTC day and a `date` of the trading day. Intraday charts have no `date` column, so the schema depends on the interval, and a frame with no charts has the intraday columns.

### Quote data

Single quote to DataFrame:

```rust capture-output feature=dataframe
use finance_query::{Ticker, format::Both};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("NVDA").await?;
    let quote = ticker.quote::<Both>().await?;

    // Convert to single-row DataFrame
    let df = quote.to_dataframe()?;
    println!("{}", df);
    Ok(())
}
```

```text soothfast-output
shape: (1, 154)
┌────────┬──────────┬────────────┬────────────┬───┬────────────┬───────────┬───────────┬───────────┐
│ symbol ┆ logo_url ┆ company_lo ┆ short_name ┆ … ┆ most_recen ┆ price_hin ┆ tradeable ┆ financial │
│ ---    ┆ ---      ┆ go_url     ┆ ---        ┆   ┆ t_quarter  ┆ t         ┆ ---       ┆ _currency │
│ str    ┆ str      ┆ ---        ┆ str        ┆   ┆ ---        ┆ ---       ┆ bool      ┆ ---       │
│        ┆          ┆ str        ┆            ┆   ┆ date       ┆ i64       ┆           ┆ str       │
╞════════╪══════════╪════════════╪════════════╪═══╪════════════╪═══════════╪═══════════╪═══════════╡
│ NVDA   ┆ null     ┆ null       ┆ NVIDIA Cor ┆ … ┆ 2026-10-25 ┆ 2         ┆ false     ┆ USD       │
│        ┆          ┆            ┆ poration   ┆   ┆            ┆           ┆           ┆           │
└────────┴──────────┴────────────┴────────────┴───┴────────────┴───────────┴───────────┴───────────┘
```

A quote DataFrame has more than 150 columns, including:

- `symbol`, `short_name`, `exchange`
- `regular_market_price`, `regular_market_change`, `regular_market_change_percent`
- `market_cap`, `volume`, `average_volume`
- `fifty_two_week_high`, `fifty_two_week_low`
- `trailing_pe`, `trailing_eps`, `dividend_yield`

### Corporate events

Convert dividends, splits, or capital gains to DataFrame:

```rust capture-output feature=dataframe
use finance_query::{CapitalGain, Dividend, Split, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    // Dividends
    let dividends = ticker.dividends(TimeRange::OneYear).await?;
    let div_df = Dividend::vec_to_dataframe(&dividends)?;
    // Columns include timestamp and amount
    println!("dividends: {:?}", div_df.shape());

    // Splits
    let splits = ticker.splits(TimeRange::Max).await?;
    let split_df = Split::vec_to_dataframe(&splits)?;
    // Columns include timestamp and ratio
    println!("splits: {:?}", split_df.shape());

    // Capital gains (AAPL is a stock, not a fund, so this is typically empty)
    let gains = ticker.capital_gains(TimeRange::FiveYears).await?;
    let gains_df = CapitalGain::vec_to_dataframe(&gains)?;
    // Columns include timestamp and amount
    println!("capital gains: {:?}", gains_df.shape());
    Ok(())
}
```

```text soothfast-output
dividends: (4, 3)
splits: (5, 5)
capital gains: (0, 3)
```

### Screener results

Convert screener results to DataFrame for analysis:

```rust capture-output feature=dataframe
use finance_query::{Screener, ScreenerOptions, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gainers = finance::screener(Screener::DayGainers, &ScreenerOptions::new().count(50)?).await?;

    // Convert to DataFrame
    let df = gainers.to_dataframe()?;
    println!("{}", df);
    Ok(())
}
```

```text soothfast-output
shape: (50, 59)
┌────────┬────────────┬────────────┬────────────┬───┬───────────┬───────────┬───────────┬──────────┐
│ symbol ┆ short_name ┆ long_name  ┆ display_na ┆ … ┆ earnings_ ┆ earnings_ ┆ earnings_ ┆ currency │
│ ---    ┆ ---        ┆ ---        ┆ me         ┆   ┆ timestamp ┆ timestamp ┆ timestamp ┆ ---      │
│ str    ┆ str        ┆ str        ┆ ---        ┆   ┆ ---       ┆ _start    ┆ _end      ┆ str      │
│        ┆            ┆            ┆ str        ┆   ┆ datetime[ ┆ ---       ┆ ---       ┆          │
│        ┆            ┆            ┆            ┆   ┆ μs, UTC]  ┆ datetime[ ┆ datetime[ ┆          │
│        ┆            ┆            ┆            ┆   ┆           ┆ μs, UTC]  ┆ μs, UTC]  ┆          │
╞════════╪════════════╪════════════╪════════════╪═══╪═══════════╪═══════════╪═══════════╪══════════╡
│ GUNN   ┆ Gunnison   ┆ Gunnison   ┆ Gunnison   ┆ … ┆ null      ┆ null      ┆ null      ┆ USD      │
│        ┆ Copper     ┆ Copper     ┆ Copper     ┆   ┆           ┆           ┆           ┆          │
│        ┆ Corp.      ┆ Corp.      ┆            ┆   ┆           ┆           ┆           ┆          │
│ XP     ┆ XP Inc.    ┆ XP Inc.    ┆ XP         ┆ … ┆ 2026-11-1 ┆ 2027-02-1 ┆ 2027-02-1 ┆ USD      │
│        ┆            ┆            ┆            ┆   ┆ 6         ┆ 1         ┆ 1         ┆          │
│        ┆            ┆            ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ VERA   ┆ Vera Thera ┆ Vera Thera ┆ Vera Thera ┆ … ┆ 2026-11-0 ┆ 2026-11-0 ┆ 2026-11-0 ┆ USD      │
│        ┆ peutics,   ┆ peutics,   ┆ peutics    ┆   ┆ 5         ┆ 5         ┆ 5         ┆          │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ SNDK   ┆ Sandisk    ┆ Sandisk    ┆ Sandisk    ┆ … ┆ 2026-10-2 ┆ 2027-02-1 ┆ 2027-02-1 ┆ USD      │
│        ┆ Corporatio ┆ Corporatio ┆            ┆   ┆ 9         ┆ 5         ┆ 5         ┆          │
│        ┆ n          ┆ n          ┆            ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ AYA    ┆ Aya Gold & ┆ Aya Gold & ┆ Aya Gold & ┆ … ┆ 2026-11-1 ┆ 2026-11-1 ┆ 2026-11-1 ┆ USD      │
│        ┆ Silver     ┆ Silver     ┆ Silver     ┆   ┆ 2         ┆ 2         ┆ 2         ┆          │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 13:30:00  ┆ 13:30:00  ┆ 13:30:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ …      ┆ …          ┆ …          ┆ …          ┆ … ┆ …         ┆ …         ┆ …         ┆ …        │
│ NTSK   ┆ Netskope,  ┆ Netskope,  ┆ Netskope   ┆ … ┆ 2026-12-0 ┆ 2026-12-0 ┆ 2026-12-0 ┆ USD      │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 2         ┆ 2         ┆ 2         ┆          │
│        ┆            ┆            ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ MU     ┆ Micron Tec ┆ Micron Tec ┆ Micron     ┆ … ┆ 2026-12-1 ┆ 2026-12-1 ┆ 2026-12-1 ┆ USD      │
│        ┆ hnology,   ┆ hnology,   ┆            ┆   ┆ 7         ┆ 7         ┆ 7         ┆          │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ NXT    ┆ Nextpower  ┆ Nextpower  ┆ Nextpower  ┆ … ┆ 2026-10-2 ┆ 2027-01-2 ┆ 2027-01-2 ┆ USD      │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 8         ┆ 7         ┆ 7         ┆          │
│        ┆            ┆            ┆            ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ SKHY   ┆ SK hynix   ┆ SK hynix   ┆ SK hynix   ┆ … ┆ 2026-10-2 ┆ 2027-01-2 ┆ 2027-01-2 ┆ USD      │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 7         ┆ 7         ┆ 7         ┆          │
│        ┆            ┆            ┆            ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ AEM    ┆ Agnico     ┆ Agnico     ┆ Agnico     ┆ … ┆ 2026-10-2 ┆ 2027-02-1 ┆ 2027-02-1 ┆ USD      │
│        ┆ Eagle      ┆ Eagle      ┆ Eagle      ┆   ┆ 8         ┆ 1         ┆ 1         ┆          │
│        ┆ Mines      ┆ Mines      ┆ Mines      ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆ Limited    ┆ Limited    ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
└────────┴────────────┴────────────┴────────────┴───┴───────────┴───────────┴───────────┴──────────┘
```

### Indicators

!!! note "Feature flag required"
    The `indicators()` method requires the `indicators` feature flag:
    ```toml
    finance-query = { version = "4.0.0-rc.2", features = ["dataframe", "indicators"] }
    ```

Convert technical indicators to DataFrame:

```rust capture-output feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("TSLA").await?;
    let indicators = ticker
        .indicators(Interval::OneDay, TimeRange::ThreeMonths)
        .await?;

    // Convert to a single-row DataFrame. Composite indicators are flattened
    // into prefixed columns, e.g. `macd` becomes `macd_macd`, `macd_signal`
    // and `macd_histogram`.
    let df = indicators.to_dataframe()?;

    println!("RSI(14): {:?}", df.column("rsi_14")?);
    println!("ADX(14): {:?}", df.column("adx_14")?);
    Ok(())
}
```

```text soothfast-output
RSI(14): Scalar(ScalarColumn { name: "rsi_14", scalar: Scalar { dtype: Float64, value: Float64(50.379332821543464) }, length: 1, materialized: OnceLock(shape: (1,)
Series: 'rsi_14' [f64]
[
	50.379333
]) })
ADX(14): Scalar(ScalarColumn { name: "adx_14", scalar: Scalar { dtype: Float64, value: Float64(11.338209049151558) }, length: 1, materialized: OnceLock(shape: (1,)
Series: 'adx_14' [f64]
[
	11.338209
]) })
```

## Working with Polars

The examples below use the Polars 0.55 lazy API (`finance-query`'s `dataframe`
feature enables `polars/lazy`). For the full expression reference, see the
[Polars Documentation](https://docs.pola.rs/).

### Filtering data

```rust capture-output feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::SixMonths).await?;
    let df = chart.to_dataframe()?;

    // Keep only high-volume days
    let high_volume = df
        .clone()
        .lazy()
        .filter(col("volume").gt(lit(50_000_000.0)))
        .collect()?;

    println!(
        "Total days: {}, high-volume days: {}",
        df.height(),
        high_volume.height()
    );
    Ok(())
}
```

```text soothfast-output
Total days: 127, high-volume days: 44
```

### Computing statistics

```rust capture-output feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::SixMonths).await?;
    let df = chart.to_dataframe()?;

    // Average close, max high, min low in one pass
    let stats = df
        .lazy()
        .select([
            col("close").mean().alias("avg_close"),
            col("high").max().alias("max_high"),
            col("low").min().alias("min_low"),
        ])
        .collect()?;

    let avg_close: f64 = stats.column("avg_close")?.f64()?.get(0).unwrap();
    let max_high: f64 = stats.column("max_high")?.f64()?.get(0).unwrap();
    let min_low: f64 = stats.column("min_low")?.f64()?.get(0).unwrap();
    println!("Average close: ${:.2}", avg_close);
    println!("Range: ${:.2} - ${:.2}", min_low, max_high);
    Ok(())
}
```

```text soothfast-output
Average close: $324.34
Range: $273.75 - $360.83
```

### Adding calculated columns

```rust capture-output feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    let df = chart.to_dataframe()?;

    // Add daily return column
    let df = df
        .lazy()
        .with_column(
            ((col("close") - col("close").shift(lit(1))) / col("close").shift(lit(1))
                * lit(100.0))
            .alias("daily_return_pct"),
        )
        .collect()?;

    println!("{:?}", df.column("daily_return_pct")?);
    Ok(())
}
```

```text soothfast-output
Series(SeriesColumn { inner: shape: (21,)
Series: 'daily_return_pct' [f64]
[
	null
	1.477479
	-1.226677
	-1.830948
	-1.897616
	…
	-0.919285
	-1.904297
	1.903313
	1.429478
	0.426463
], materialized_at: None })
```

### Time-based operations

Chart timestamps are `Datetime(us, UTC)` columns, so type the literal you
compare against. The `dt()` namespace needs the Polars `temporal` feature.

```rust capture-output feature=dataframe
use chrono::{Duration, Utc};
use finance_query::{Interval, Ticker, TimeRange};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneYear).await?;
    let df = chart.to_dataframe()?;
    let total = df.height();

    // Keep the last six months
    let cutoff = lit((Utc::now() - Duration::days(182)).timestamp_micros())
        .cast(DataType::Datetime(TimeUnit::Microseconds, Some(TimeZone::UTC)));
    let recent = df
        .lazy()
        .filter(col("timestamp").gt_eq(cutoff))
        .collect()?;
    println!("Filtered to fewer rows: {}", recent.height() < total);
    Ok(())
}
```

```text soothfast-output
Filtered to fewer rows: true
```

Calendar operations such as `dt().date()`, `dt().year()` and `dt().month()`
work on the column directly.

### Sorting and ranking

```rust capture-output feature=dataframe
use finance_query::{Screener, ScreenerOptions, finance};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gainers = finance::screener(Screener::DayGainers, &ScreenerOptions::new().count(100)?).await?;

    let mut df = gainers.to_dataframe()?;

    // Sort by market cap descending
    df = df.sort(
        ["market_cap"],
        SortMultipleOptions::default().with_order_descending(true),
    )?;

    // Get top 10
    let top_10 = df.head(Some(10));
    println!("{}", top_10);
    Ok(())
}
```

```text soothfast-output
shape: (10, 59)
┌────────┬────────────┬────────────┬────────────┬───┬───────────┬───────────┬───────────┬──────────┐
│ symbol ┆ short_name ┆ long_name  ┆ display_na ┆ … ┆ earnings_ ┆ earnings_ ┆ earnings_ ┆ currency │
│ ---    ┆ ---        ┆ ---        ┆ me         ┆   ┆ timestamp ┆ timestamp ┆ timestamp ┆ ---      │
│ str    ┆ str        ┆ str        ┆ ---        ┆   ┆ ---       ┆ _start    ┆ _end      ┆ str      │
│        ┆            ┆            ┆ str        ┆   ┆ datetime[ ┆ ---       ┆ ---       ┆          │
│        ┆            ┆            ┆            ┆   ┆ μs, UTC]  ┆ datetime[ ┆ datetime[ ┆          │
│        ┆            ┆            ┆            ┆   ┆           ┆ μs, UTC]  ┆ μs, UTC]  ┆          │
╞════════╪════════════╪════════════╪════════════╪═══╪═══════════╪═══════════╪═══════════╪══════════╡
│ ANT    ┆ Anthropic, ┆ Anthropic, ┆ null       ┆ … ┆ null      ┆ null      ┆ null      ┆ USD      │
│        ┆ PBC        ┆ PBC        ┆            ┆   ┆           ┆           ┆           ┆          │
│ SKHY   ┆ SK hynix   ┆ SK hynix   ┆ SK hynix   ┆ … ┆ 2026-10-2 ┆ 2027-01-2 ┆ 2027-01-2 ┆ USD      │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 7         ┆ 7         ┆ 7         ┆          │
│        ┆            ┆            ┆            ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ MU     ┆ Micron Tec ┆ Micron Tec ┆ Micron     ┆ … ┆ 2026-12-1 ┆ 2026-12-1 ┆ 2026-12-1 ┆ USD      │
│        ┆ hnology,   ┆ hnology,   ┆            ┆   ┆ 7         ┆ 7         ┆ 7         ┆          │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ ANET   ┆ Arista     ┆ Arista     ┆ Arista     ┆ … ┆ 2026-11-0 ┆ 2027-02-0 ┆ 2027-02-0 ┆ USD      │
│        ┆ Networks,  ┆ Networks,  ┆ Networks   ┆   ┆ 3         ┆ 9         ┆ 9         ┆          │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ DELL   ┆ Dell Techn ┆ Dell Techn ┆ Dell       ┆ … ┆ 2026-11-2 ┆ 2027-02-2 ┆ 2027-02-2 ┆ USD      │
│        ┆ ologies    ┆ ologies    ┆            ┆   ┆ 4         ┆ 5         ┆ 5         ┆          │
│        ┆ Inc.       ┆ Inc.       ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ QCOM   ┆ QUALCOMM   ┆ QUALCOMM   ┆ QUALCOMM   ┆ … ┆ 2026-11-0 ┆ 2027-02-0 ┆ 2027-02-0 ┆ USD      │
│        ┆ Incorporat ┆ Incorporat ┆            ┆   ┆ 4         ┆ 3         ┆ 3         ┆          │
│        ┆ ed         ┆ ed         ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ MRVL   ┆ Marvell    ┆ Marvell    ┆ Marvell    ┆ … ┆ 2026-12-0 ┆ 2026-12-0 ┆ 2026-12-0 ┆ USD      │
│        ┆ Technology ┆ Technology ┆            ┆   ┆ 1         ┆ 1         ┆ 1         ┆          │
│        ┆ , Inc.     ┆ , Inc.     ┆            ┆   ┆ 21:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ STX    ┆ Seagate    ┆ Seagate    ┆ Seagate    ┆ … ┆ 2026-10-2 ┆ 2027-01-2 ┆ 2027-01-2 ┆ USD      │
│        ┆ Technology ┆ Technology ┆            ┆   ┆ 7         ┆ 6         ┆ 6         ┆          │
│        ┆ Holdings   ┆ Holdings   ┆            ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆ PL…        ┆ pl…        ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ WDC    ┆ Western    ┆ Western    ┆ Western    ┆ … ┆ 2026-10-2 ┆ 2027-01-2 ┆ 2027-01-2 ┆ USD      │
│        ┆ Digital    ┆ Digital    ┆ Digital    ┆   ┆ 2         ┆ 8         ┆ 8         ┆          │
│        ┆ Corporatio ┆ Corporatio ┆            ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆ n          ┆ n          ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
│ SNDK   ┆ Sandisk    ┆ Sandisk    ┆ Sandisk    ┆ … ┆ 2026-10-2 ┆ 2027-02-1 ┆ 2027-02-1 ┆ USD      │
│        ┆ Corporatio ┆ Corporatio ┆            ┆   ┆ 9         ┆ 5         ┆ 5         ┆          │
│        ┆ n          ┆ n          ┆            ┆   ┆ 20:00:00  ┆ 21:00:00  ┆ 21:00:00  ┆          │
│        ┆            ┆            ┆            ┆   ┆ UTC       ┆ UTC       ┆ UTC       ┆          │
└────────┴────────────┴────────────┴────────────┴───┴───────────┴───────────┴───────────┴──────────┘
```

### Aggregations

A lazy `collect()` on a `current_thread` tokio runtime (such as `#[tokio::test]`)
must run inside `tokio::task::spawn_blocking`.

```rust capture-output feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneYear).await?;
    let df = chart.to_dataframe()?;

    // Average close per calendar month
    let monthly = df
        .lazy()
        .with_columns([
            col("timestamp").dt().year().alias("year"),
            col("timestamp").dt().month().alias("month"),
        ])
        .group_by([col("year"), col("month")])
        .agg([col("close").mean().alias("close_mean")])
        .sort(["year", "month"], SortMultipleOptions::default())
        .collect()?;

    println!("{}", monthly);
    Ok(())
}
```

```text soothfast-output
shape: (13, 3)
┌──────┬───────┬────────────┐
│ year ┆ month ┆ close_mean │
│ ---  ┆ ---   ┆ ---        │
│ i32  ┆ i8    ┆ f64        │
╞══════╪═══════╪════════════╡
│ 2025 ┆ 11    ┆ 278.850006 │
│ 2025 ┆ 12    ┆ 276.306362 │
│ 2026 ┆ 1     ┆ 257.649498 │
│ 2026 ┆ 2     ┆ 269.178422 │
│ 2026 ┆ 3     ┆ 254.906363 │
│ …    ┆ …     ┆ …          │
│ 2026 ┆ 7     ┆ 322.288637 │
│ 2026 ┆ 8     ┆ 310.19381  │
│ 2026 ┆ 9     ┆ 331.056665 │
│ 2026 ┆ 10    ┆ 341.167275 │
│ 2026 ┆ 11    ┆ 348.882779 │
└──────┴───────┴────────────┘
```

## Multiple symbols

The batch responses from `Tickers` convert directly. `to_dataframe()` stacks
every symbol into one frame with a leading `symbol` column, in input order.
Symbols that failed are listed in `errors` and left out of the frame.

`Options::to_dataframe()` leads with the underlying `symbol`, and
`Market::grouped_daily()`, `crypto_grouped_daily()` and `forex_grouped_daily()`
return `GroupedBars`, which derefs to the `Vec<(String, Candle)>` of ticker and
bar and converts to a frame with a leading `symbol` column.

```rust capture-output feature=dataframe
use finance_query::{Interval, Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT", "NVDA"]).await?;
    let response = tickers
        .charts(Interval::OneDay, TimeRange::OneMonth)
        .await?;

    let combined = response.to_dataframe()?;
    println!("Combined data: {} rows", combined.height());
    Ok(())
}
```

```text soothfast-output
Combined data: 63 rows
```

`BatchQuotesResponse`, `BatchSparksResponse`, `BatchDividendsResponse`,
`BatchSplitsResponse`, `BatchCapitalGainsResponse`, `BatchNewsResponse`,
`BatchOptionsResponse`, `BatchRecommendationsResponse` and
`BatchFinancialsResponse` have the same method.

## Financial statements

`FinancialStatement::to_dataframe()` returns a long frame with one row per
metric and date. `to_wide_dataframe()` returns one row per date and one
nullable `f64` column per metric:

```rust no_run feature=dataframe
use finance_query::{Frequency, StatementType, Ticker};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let income = ticker
        .financials(StatementType::Income, Frequency::Annual)
        .await?;

    let wide = income.to_wide_dataframe()?;
    println!("{}", wide);
    Ok(())
}
```

The `date` column is a polars `Date` sorted ascending. Metric names are
the same in both frames and in the statement map itself (`income.statement`):
every provider's revenue is `total_revenue`. A metric with no canonical
equivalent keeps the provider's own name in snake_case. Both frames use the
`statement` keys verbatim: canonical for a fetched statement, while a
hand-built or deserialized one keeps whatever keys it holds.

## Units and names

A field or column whose name contains `percent` or `pct`
holds percent points: `6.34` is 6.34%. A fraction (`0.0634`) never carries
`percent` or `pct` in its name. JSON and frames agree, because Yahoo's
fractions are rescaled when the response is parsed. These fields are in
percent points:

- `surprise_percent` on earnings history and `EarningsSurprise`
- `held_percent` and `change_percent` on institution and fund ownership
- `insiders_percent_held`, `institutions_percent_held` and
  `institutions_float_percent_held`
- `held_percent_insiders`, `held_percent_institutions`,
  `short_percent_of_float` and `shares_percent_shares_out`
- `buy_percent_insider_shares`, `sell_percent_insider_shares` and
  `net_percent_insider_shares`
- `holding_percent` on fund holdings
- `ytd_return_percent` and `five_yr_avg_return_percent` on fund and equity performance
- `fifty_two_week_change_percent` and `sp500_fifty_two_week_change_percent`
  (formerly `week_52_change` and `sand_p_52_week_change`)
- `QuarterlyEarnings::surprise_percent`

Risk and backtest metrics (`max_drawdown`, `total_return`, `var_95`) are
fractions, and `ulcer_index_percent` is an index on a 0-100 scale. Other returns and
yields without `percent` in the name (`ytd_return`, `dividend_yield`,
`one_year_total_return`) are fractions. An ETF holding's `weight` is a
fraction of net assets.

Volume, open interest and bid/ask sizes are `f64`
everywhere, as in `Candle`. `SummaryDetail` carries `ytd_return`,
`qtd_return`, `open_interest`, `strike_price`, `circulating_supply`,
`max_supply`, `volume_24h` and `volume_all_currencies` as `f64` columns, and
`QuarterlyEarnings` has numeric `difference` and `surprise_percent`.
`CongressionalTrade` keeps the `amount` text and adds `amount_low` and
`amount_high` in dollars; an open range such as "Over $50,000,000" has a null
`amount_high`. `News` has a `published_at` datetime column, null when the
provider's publication time is not understood.

Quote frame columns use plain English, and the struct
fields carry the same names, so the JSON keys are their camelCase forms
(`averageDailyVolume10d`, `gmtOffsetMs`). This holds for every model: JSON
field names are camelCase, frame columns are snake_case.

| Before | After |
|---|---|
| `average_daily_volume10_day` | `average_daily_volume_10d` |
| `average_daily_volume3_month` | `average_daily_volume_3m` |
| `average_volume10days` | `average_volume_10d` |
| `price_to_sales_trailing12_months` | `price_to_sales_ttm` |
| `week_52_change` | `fifty_two_week_change_percent` |
| `sand_p_52_week_change` | `sp500_fifty_two_week_change_percent` |
| `gmt_off_set_milliseconds` | `gmt_offset_ms` |
| `first_trade_date_epoch_utc` | `first_trade_date` |
| `address1`, `address2`, `address3` | `address_line1`, `address_line2`, `address_line3` |
| `sector_disp`, `industry_disp` | `sector_display`, `industry_display` |
| `volume24_hr` | `volume_24h` |

`BalanceSheetHistory`, `CashflowStatementHistory`,
`IncomeStatementHistory` and their quarterly forms return the same long shape
as `FinancialStatement`: `date`, `metric` and `value`, with canonical metric
names such as `total_revenue` and `pretax_income`, sorted by metric then date.

## Exporting data

File writers live behind Polars' own feature flags, so exporting requires the
matching features (`csv`, `parquet`, `json`) on the `polars` line from the top
of this page.

### CSV export

```rust ignore
use polars::prelude::*;
use std::fs::File;

let mut df = chart.to_dataframe()?;

// Write to CSV (requires the polars `csv` feature)
let mut file = File::create("aapl_prices.csv")?;
CsvWriter::new(&mut file)
    .include_header(true)
    .finish(&mut df)?;
```

CSV has no list type, so `CsvWriter` returns an error for a frame with a list column. Frames from `SearchNews`, `FilingSearchHit`, `ProtocolTvl` and `FundProfile` have such columns (for example `related_tickers`, `ciks`, `chains` and `brokerages`). Drop the column, or cast or join it to a `String`, before writing CSV. Parquet and JSON handle list columns as they are.

### Parquet export

```rust ignore
use polars::prelude::*;
use std::fs::File;

let mut df = chart.to_dataframe()?;

// Write to Parquet (requires the polars `parquet` feature)
let file = File::create("aapl_prices.parquet")?;
ParquetWriter::new(file)
    .finish(&mut df)?;
```

### JSON export

```rust ignore
use polars::prelude::*;
use std::fs::File;

let mut df = chart.to_dataframe()?;

// Write to JSON (requires the polars `json` feature)
let mut file = File::create("aapl_prices.json")?;
JsonWriter::new(&mut file)
    .finish(&mut df)?;
```

## Advanced patterns

### Rolling windows

Rolling aggregations require the Polars `rolling_window` feature in addition
to `lazy`:

```rust ignore
use polars::prelude::*;

let df = chart.to_dataframe()?;

// Calculate 20-day moving average (requires the polars `rolling_window` feature)
let ma20 = df.lazy()
    .select([
        col("timestamp"),
        col("close"),
        col("close")
            .rolling_mean(RollingOptionsFixedWindow::default().window_size(20))
            .alias("ma_20"),
    ])
    .collect()?;

println!("{}", ma20);
```

### Joining DataFrames

Requires the `polars-ops` Polars feature (enabled by default alongside `lazy` in finance-query's own `dataframe` feature).

```rust capture-output feature=dataframe
use finance_query::{Dividend, Interval, Ticker, TimeRange};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let aapl = Ticker::new("AAPL").await?;
    let aapl_chart = aapl.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    let aapl_divs = aapl.dividends(TimeRange::OneMonth).await?;

    let price_df = aapl_chart.to_dataframe()?;
    let div_df = Dividend::vec_to_dataframe(&aapl_divs)?;

    let joined = price_df.left_join(&div_df, ["timestamp"], ["timestamp"])?;
    println!("joined shape: {:?}", joined.shape());
    Ok(())
}
```

```text soothfast-output
joined shape: (21, 10)
```

### Custom analysis

```rust capture-output feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};
use polars::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    let df = chart.to_dataframe()?;

    // Calculate daily price range as percentage
    let range_pct = df
        .lazy()
        .select([
            col("timestamp"),
            ((col("high") - col("low")) / col("close") * lit(100.0)).alias("range_pct"),
        ])
        .collect()?;

    // Find days with highest volatility
    let volatile_days = range_pct
        .sort(
            ["range_pct"],
            SortMultipleOptions::default().with_order_descending(true),
        )?
        .head(Some(10));

    println!("Most volatile days:\n{}", volatile_days);
    Ok(())
}
```

```text soothfast-output
Most volatile days:
shape: (10, 2)
┌─────────────────────────┬───────────┐
│ timestamp               ┆ range_pct │
│ ---                     ┆ ---       │
│ datetime[μs, UTC]       ┆ f64       │
╞═════════════════════════╪═══════════╡
│ 2026-10-30 13:30:00 UTC ┆ 4.306066  │
│ 2026-11-20 14:30:00 UTC ┆ 4.022653  │
│ 2026-11-05 14:30:00 UTC ┆ 3.870182  │
│ 2026-11-04 14:30:00 UTC ┆ 3.865414  │
│ 2026-11-25 14:30:00 UTC ┆ 3.267899  │
│ 2026-11-03 14:30:00 UTC ┆ 2.762884  │
│ 2026-11-19 14:30:00 UTC ┆ 2.522837  │
│ 2026-11-24 14:30:00 UTC ┆ 2.406301  │
│ 2026-11-02 14:30:00 UTC ┆ 2.358708  │
│ 2026-11-06 14:30:00 UTC ┆ 2.187698  │
└─────────────────────────┴───────────┘
```

## Type conversions

### Vec to DataFrame

Many types support converting `Vec<T>` to DataFrame:

```rust capture-output feature=dataframe
use finance_query::{Dividend, SearchOptions, Ticker, TimeRange, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Vec of dividends to DataFrame
    let ticker = Ticker::new("AAPL").await?;
    let dividends = ticker.dividends(TimeRange::FiveYears).await?;
    let df = Dividend::vec_to_dataframe(&dividends)?;
    println!("{} dividend rows", df.height());

    // SearchQuotes wrapper has to_dataframe() method
    let results = finance::search("tech", &SearchOptions::default()).await?;
    let df = results.quotes.to_dataframe()?;
    println!("{} rows", df.height());
    Ok(())
}
```

```text soothfast-output
20 dividend rows
7 rows
```

<!-- soothfast:bind finance_query::Dividend -->
The conversion itself needs no network. Response types are `#[non_exhaustive]`.
Build a `Dividend` with `Dividend::default()`, serde, or `init!` with a `..base`.
This example runs as a real test on a fixture value:

```rust capture-output feature=dataframe covers=finance_query::Dividend
use finance_query::Dividend;

let dividends: Vec<Dividend> = serde_json::from_str(
    r#"[{"timestamp": 1704067200, "amount": 0.24},
        {"timestamp": 1711929600, "amount": 0.25}]"#,
)
.unwrap();

let df = Dividend::vec_to_dataframe(&dividends).unwrap();
assert_eq!(df.height(), 2);
assert!(df.column("timestamp").is_ok());
assert!(df.column("amount").is_ok());
println!("rows = {}", df.height());
println!("columns = {:?}", df.get_column_names());
```

```text soothfast-output
rows = 2
columns = ["timestamp", "amount", "provider_id"]
```
<!-- /soothfast:bind -->

### Vec and slices

`Vec<T>` and `[T]` implement `ToDataFrame` for every `T` that does, so a list of rows converts with method syntax. Import the prelude to bring the trait into scope:

```rust feature=dataframe
use finance_query::Dividend;
use finance_query::prelude::*;

let dividends: Vec<Dividend> = serde_json::from_str(
    r#"[{"timestamp": 1704067200, "amount": 0.24},
        {"timestamp": 1711929600, "amount": 0.25}]"#,
)
.unwrap();

assert_eq!(dividends.to_dataframe().unwrap().height(), 2);
assert_eq!(dividends[..1].to_dataframe().unwrap().height(), 1);
```

An empty list keeps the row type's schema for row types such as `Candle` or `Quote`; types that are already multi-row frames, such as `Chart` or `FinancialStatement`, give an empty frame with no columns. `Vec` and slice frames stack one row per item, so `candles.to_dataframe()` equals `Candle::vec_to_dataframe(&candles)`.

### Single item to DataFrame

Individual structs create single-row DataFrames:

```rust capture-output feature=dataframe
use finance_query::{Ticker, format::Both};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let quote = ticker.quote::<Both>().await?;
    let df = quote.to_dataframe()?; // 1 row, one column per quote field
    println!("{} columns", df.width());
    Ok(())
}
```

```text soothfast-output
154 columns
```

### Nested rows

Types that hold a list of rows, such as the holdings of a fund, keep the parent frame flat so it stays CSV-safe. Each list has its own child frame through a `{field}_dataframe()` method. `to_nested_dataframe()` (and `vec_to_nested_dataframe()` for a slice) instead keeps the rows inside the parent as a `List(Struct)` column.

```rust feature=dataframe
use finance_query::quote::TopHoldings;

let top: TopHoldings = serde_json::from_str(
    r#"{"holdings": [
        {"symbol": "AAPL", "holdingName": "Apple Inc", "holdingPercent": {"raw": 0.07}},
        {"symbol": "MSFT", "holdingName": "Microsoft Corp", "holdingPercent": {"raw": 0.06}}
    ]}"#,
)
.unwrap();

let holdings = top.holdings_dataframe().unwrap();
assert_eq!(holdings.height(), 2);
println!("{:?}", holdings.get_column_names());

let nested = top.to_nested_dataframe().unwrap();
assert_eq!(nested.height(), 1);
println!("{:?}", nested.column("holdings").unwrap().dtype());
```

Nested and list columns cannot be written to CSV. Write the flat parent frame or a child frame instead.

### List columns

A `Vec<String>` field marked as a list becomes a `List(String)` column, and a `Vec<u64>` one a `List(UInt64)` column. EDGAR submissions and full-text search hits use this for `tickers`, `exchanges`, `ciks` and similar fields.

```rust feature=dataframe
use finance_query::FilingSearchHit;

let hit: FilingSearchHit = serde_json::from_str(
    r#"{"form": "10-K", "ciks": [320193], "companyNames": ["Apple Inc. (AAPL)"]}"#,
)
.unwrap();

let df = hit.to_dataframe().unwrap();
println!("{:?}", df.column("ciks").unwrap().dtype());
```

### Enum columns

A column that holds one of a small closed set is a Polars `Enum`, not a `String`. The values are lowercase snake_case, spelled the same in every frame, and the set of values is fixed in the schema, so filters and group-bys compare cheap category ids. An `Enum` column is `String`-compatible: `cast(&DataType::String)` gives the labels, and comparing with a string literal works in expressions.

The dtype never depends on Cargo features. A frame has the same columns and dtypes whichever providers and features are compiled in, and a column whose data needs a feature is null without it: `name` and `release_id` of the `CalendarEvent` frame need `fred`, and the `sentiment_*` columns of the news and transcript frames need `sentiment`.

| Column | Frames | Values |
|--------|--------|--------|
| `provider_id` | `Candle`, `Dividend`, `News` and every other model that records its provider | `yahoo`, `massive`, `fmp`, `alphavantage`, `coingecko`, `fred`, `worldbank`, `fiscaldata`, `bls`, `frankfurter`, `binance`, `kraken`, `finra`, `defillama`, `gdelt`, `cftc`, `nasdaq`, `wikipedia`, `congresstrades`, `edgar`, `local_market_calendar`, `local_exchange` |
| `option_type` | `Options` contracts, `OptionContractUpdate`, `PriceUpdate` | `call`, `put` |
| `quote_type` | `PriceUpdate`, `Quote`, `Price`, `QuoteTypeData`, `MarketSummaryQuote`, search, lookup and screener quotes | `none`, `alt_symbol`, `heartbeat`, `equity`, `index`, `mutual_fund`, `money_market`, `option`, `currency`, `warrant`, `bond`, `future`, `etf`, `commodity`, `ecn_quote`, `cryptocurrency`, `indicator`, `industry`, `unknown` |
| `market_state` | `Quote`, `Price`, `MarketSummaryQuote`, `MarketSnapshot`, `MarketCalendarEntry` | `pre_pre`, `pre`, `regular`, `post`, `post_post`, `closed`, `unknown` |
| `recommendation_key` | `Quote`, `FinancialData` | `strong_buy`, `buy`, `hold`, `underperform`, `sell`, `none`, `unknown` |
| `market_hours` | `PriceUpdate` | `pre_market`, `regular_market`, `post_market`, `extended_hours_market` |
| `condition_kind` | `AlertEvent` | `crosses_above`, `crosses_below`, `price_above`, `price_below`, `percent_change_above`, `percent_change_below`, `volume_above` |
| `asset_class` | `MarketSnapshot` | `stocks`, `options`, `forex`, `crypto`, `futures`, `indices` |
| `statement_type` | `FinancialStatement` | `income`, `balance`, `cashflow` |
| `frequency` | `FinancialStatement` | `annual`, `quarterly` |
| `frequency` | `EconomicSeries` | `daily`, `weekly`, `biweekly`, `monthly`, `quarterly`, `semiannual`, `annual`, `unknown` |
| `security_type` | `TreasuryAuction`, `UpcomingAuction` | `bill`, `note`, `bond`, `cash_management_bill`, `tips`, `frn`, `unknown` |
| `transaction_code` | `InsiderTrade` | `purchase`, `sale`, `voluntary_report`, `award`, `disposition_to_issuer`, `tax_withholding`, `discretionary`, `exercise`, `conversion`, `short_expiration`, `long_expiration`, `out_of_money_exercise`, `in_money_exercise`, `gift`, `small_acquisition`, `inheritance`, `voting_trust`, `other`, `equity_swap`, `tender`, `unknown` |
| `acquired_disposed` | `InsiderTrade` | `acquired`, `disposed`, `unknown` |
| `share_type` | `InstitutionalHolding` | `shares`, `principal`, `unknown` |
| `put_call` | `InstitutionalHolding` | `call`, `put` |
| `trade_type` | `CongressionalTrade` | `purchase`, `sale`, `sale_full`, `sale_partial`, `exchange`, `unknown` |
| `chamber` | `CongressionalTrade` | `house`, `senate`, `unknown` |
| `event_type` | `CalendarEvent` | `earnings`, `ex_dividend`, `dividend_payment`, `options_expiration`, `economic_release` |
| `event_type` | `MarketCalendarEntry` | `earnings`, `ipo`, `dividend`, `split`, `market_holiday`, `economic` |
| `status` | `MarketCalendarEntry` | `closed`, `early_close`, `unknown` |
| `time_of_day` | `MarketCalendarEntry` | `before_open`, `after_close`, `during_market`, `unknown` |
| `actions` | `MarketCalendarEntry` | `filed`, `expected`, `priced`, `withdrawn`, `unknown` |
| `classification` | `FearAndGreed` | `extreme_fear`, `fear`, `neutral`, `greed`, `extreme_greed` |
| `sentiment_label` | `News`, `SearchNews`, transcript paragraphs | `bullish`, `neutral`, `bearish` |
| `side` | `BacktestResult::trades_dataframe()` | `long`, `short` |
| `direction` | `BacktestResult::signals_dataframe()` | `long`, `short`, `exit`, `hold`, `scale_in`, `scale_out` |
| `objective` | `ParetoReport::to_dataframe()` | `total_return`, `sharpe_ratio`, `sortino_ratio`, `calmar_ratio`, `profit_factor`, `win_rate`, `min_drawdown`, `omega_ratio`, `expectancy` |
| `sample` | `WalkForwardReport::to_dataframe()` | `in_sample`, `out_of_sample` |
| `metric` | `MonteCarloResult::to_dataframe()` | `total_return_dist`, `max_drawdown`, `sharpe_ratio`, `profit_factor` |

`provider_id` is the one open set: it is a `Categorical` column, so a provider registered with `Provider::custom` keeps its own id next to the built-in ones.

Read an `Enum` column with `cat8()` (`cat32()` for `provider_id`) or cast it to strings. Cargo unifies the `dtype-categorical` and `dtype-u8` Polars features that `finance-query` enables, so your own `polars` dependency needs no extra feature to use them.

Types that implement `finance_query::FrameEnum` get this treatment from `#[derive(ToDataFrame)]` for plain and `Option` fields. A closed set holds at most 255 values and repeats none, which the compiler checks; a set with `OPEN = true` becomes a `Categorical` column instead. A type that only implements `Display` stays a `String` column.

Portfolio frames list symbols in the order the symbols were passed to the engine, like the other multi-symbol frames. `PortfolioResult::symbols` is an `IndexMap` in that order, and each `AllocationSnapshot` lists its positions in it too.

## Series and streaming frames

Indicator results hold one series per field, so their frames have one row per bar. Series shorter than the longest are padded with trailing nulls. There is no timestamp column, so `hstack` the frame onto the candle frame it was computed from.

```rust feature=dataframe,indicators
use finance_query::indicators::macd;

let closes: Vec<f64> = (1..=40).map(f64::from).collect();
let result = macd(&closes, 12, 26, 9).unwrap();

let df = result.to_dataframe().unwrap();
assert_eq!(df.height(), 40);
println!("{:?}", df.get_column_names());
```

Sparks are long format, one row per point. `Spark::meta_dataframe()` returns the chart metadata as one row, and `BatchSparksResponse::to_dataframe()` stacks every symbol with a leading `symbol` column.

Streaming events convert the same way. `PriceUpdate`, `OrderBookUpdate`, `TradeTick`, `OptionContractUpdate` and `AlertEvent` all have `vec_to_dataframe`, so collect a batch of events and convert it once. An `AlertEvent` frame leads with `symbol` and `previous_price`, carries the other columns of the triggering tick as `update_*`, and ends with a `condition_kind` column.

Every stream frame has a `symbol` key and a `timestamp` column (the `timestamp_ms` field, in Unix milliseconds), and names the option underlying `underlying_symbol` and the expiry `expiration`. Sizes, volumes and open interest are `f64` columns. A `PriceUpdate` column is null exactly where the tick's field is `None`: a field the provider did not send, `price` on a tick without one, `option_type` and `mini_option` on any tick that is not an option, and a zero `open_interest` outside option ticks or a zero `volume_24h` or `volume_all_currencies` outside crypto ticks. `expiration` is a Date column from the tick's `expiration` field.

```rust feature=dataframe
use finance_query::{init, streaming::PriceUpdate};

let ticks: Vec<PriceUpdate> = ["AAPL", "MSFT"]
    .into_iter()
    .map(|symbol| init!(PriceUpdate {
        symbol: symbol.to_string(),
        ..PriceUpdate::default()
    }))
    .collect();

let df = PriceUpdate::vec_to_dataframe(&ticks).unwrap();
assert_eq!(df.height(), 2);
println!("{}", df.width());
```

`FearAndGreed`, `QuoteSummaryResponse` and `DividendAnalytics` also have `to_dataframe()`, each as a single row.

### Company facts

`CompanyFacts::to_dataframe()` and `FactsByTaxonomy::to_dataframe()` return every data point in long format. Columns are `taxonomy` (company facts only), `concept` and `unit`, followed by the fact columns. Rows are sorted by taxonomy, concept and unit.

```rust feature=dataframe
use finance_query::CompanyFacts;

let facts: CompanyFacts = serde_json::from_str(
    r#"{"cik": 320193, "entityName": "Apple Inc.", "facts": {"us-gaap": {
        "Revenues": {"units": {"USD": [
            {"end": "2023-09-30", "val": 383285000000.0, "fy": 2023, "fp": "FY", "form": "10-K"},
            {"end": "2024-09-28", "val": 391035000000.0, "fy": 2024, "fp": "FY", "form": "10-K"}
        ]}}
    }}}"#,
)
.unwrap();

let df = facts.to_dataframe().unwrap();
assert_eq!(df.height(), 2);
println!("{:?}", &df.get_column_names()[..3]);
```

## Error handling

DataFrame conversion can fail due to Polars errors:

```rust capture-output feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;

    match chart.to_dataframe() {
        Ok(df) => {
            println!("DataFrame created: {} rows", df.height());
        }
        Err(e) => {
            eprintln!("DataFrame conversion error: {}", e);
        }
    }
    Ok(())
}
```

```text soothfast-output
DataFrame created: 21 rows
```

## Best practices

!!! tip "Combine with Ticker caching"
    Ticker instances cache data automatically. Fetch once, convert to DataFrame multiple times without additional API calls:

    ```rust no_run feature=dataframe
    use finance_query::{Interval, Ticker, TimeRange};
    use polars::prelude::*;

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        let ticker = Ticker::new("AAPL").await?;
        let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;

        // Convert to DataFrame for analysis
        let df = chart.to_dataframe()?;

        // Reuse the same chart data for different analyses
        let high_volume = df
            .clone()
            .lazy()
            .filter(col("volume").gt(lit(50_000_000.0)))
            .collect()?;
        let recent = df.tail(Some(5));

        // No additional API calls - data is cached in the Ticker
        println!("{} high-volume days, recent:\n{}", high_volume.height(), recent);
        Ok(())
    }
    ```

## Next steps

- [Ticker API](ticker.md) - Methods that return DataFrame-compatible types
- [Technical Indicators](indicators.md) - Convert indicator results to DataFrames for analysis
- [Backtesting](backtesting.md) - Analyze backtest results in DataFrames
- [Finance Module](finance.md) - Market-wide data with DataFrame support
- [Polars Documentation](https://docs.pola.rs/) - Complete Polars guide
