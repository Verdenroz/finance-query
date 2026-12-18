# World Bank Open Data

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["worldbank"] }
    ```

[World Bank Open Data](https://data.worldbank.org/) serves roughly 1,600 development and macro-economic indicators across 200+ economies. It is keyless: there is no registration, API key or environment variable.

It complements [FRED](fred.md), which is US-centric and needs a key: when you want GDP, inflation, population, or trade figures for economies outside the United States, route `Capability::ECONOMIC` here.

## Setup

```rust no_run feature=worldbank
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::WorldBank])
        .build()
        .await?;
    Ok(())
}
```

## Series identifiers

The `ECONOMIC` capability addresses a series with a single string, so a World Bank series is written as `"<COUNTRY>/<INDICATOR>"`:

```rust no_run feature=worldbank
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::WorldBank])
        .build()
        .await?;

    let gdp = providers.economic("USA/NY.GDP.MKTP.CD").series().await?;

    println!("{}", gdp.title.unwrap_or_default());   // "GDP (current US$) — United States"
    for obs in &gdp.observations {
        println!("{} {:?}", obs.date, obs.value);    // "1960-01-01" Some(543300000000.0)
    }
    Ok(())
}
```

- Country: an ISO-2 (`US`) or ISO-3 (`USA`) code, or a World Bank aggregate (`WLD`, `EMU`, `OED`). `all` and `;`-joined lists return `FinanceError::InvalidParameter`, since one series holds one country.
- Indicator: a World Bank indicator code such as `NY.GDP.MKTP.CD`. Browse them at [data.worldbank.org/indicator](https://data.worldbank.org/indicator).

Omitting the country resolves against the world aggregate:

```rust no_run feature=worldbank
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::WorldBank])
        .build()
        .await?;

    // Equivalent to "WLD/SP.POP.TOTL", world population
    let world_pop = providers.economic("SP.POP.TOTL").series().await?;
    Ok(())
}
```

### Common indicators

| Indicator code | Description |
|----------------|-------------|
| `NY.GDP.MKTP.CD` | GDP (current US$) |
| `NY.GDP.MKTP.KD.ZG` | GDP growth (annual %) |
| `NY.GDP.PCAP.CD` | GDP per capita (current US$) |
| `FP.CPI.TOTL.ZG` | Inflation, consumer prices (annual %) |
| `SL.UEM.TOTL.ZS` | Unemployment (% of total labour force) |
| `SP.POP.TOTL` | Population, total |
| `NE.EXP.GNFS.ZS` | Exports of goods and services (% of GDP) |
| `GC.DOD.TOTL.GD.ZS` | Central government debt (% of GDP) |

## Response shape

<!-- soothfast:bind finance_query::EconomicSeries -->
Results come back as the provider-neutral [`EconomicSeries`](../economic.md), the same type FRED, Alpha Vantage, and Massive return:

| Field | Value from World Bank |
|-------|----------------------|
| `series_id` | The string you passed in |
| `title` | Indicator name and country, e.g. `"GDP (current US$) — United States"` |
| `units` | The API's `unit` field when it is populated (usually empty; most indicators state their unit in the title) |
| `frequency` | `Annual`, `Quarterly`, or `Monthly`, inferred from the period labels |
| `observations` | Chronological (oldest first), with `value: None` for periods the World Bank has no figure for |
<!-- /soothfast:bind -->

World Bank period labels (`2023`, `2023Q1`, `2023M04`) are normalised to the `YYYY-MM-DD` start of the period so dates sort and parse like every other provider's.

## Fallback chains

Because it is keyless, World Bank makes a good last resort behind a keyed provider:

```rust no_run feature=full
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::Fred, Provider::WorldBank])
        .build()
        .await?;
    Ok(())
}
```

Dispatch passes the same series id to each provider in turn, and the two use different identifier schemes. A FRED id such as `GDP` that FRED fails to serve reaches the World Bank as an indicator code and fails there too, so the chain helps only for an id the World Bank also reads.

## Rate limits

The World Bank publishes no documented quota. The client paces itself at 5 requests/second, and a `429` surfaces as [`FinanceError::RateLimited`](../error-handling.md).

## Next steps

- [FRED](fred.md): 800k+ US macro series
- [Economic Domain](../economic.md): the `EconomicIndicator` handle
- [Providers overview](index.md): routing and fallback
