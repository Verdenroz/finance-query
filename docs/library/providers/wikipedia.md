# Wikipedia (index constituents)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["wikipedia"] }
    ```

This adapter scrapes the table in ["List of S&P 500 companies"](https://en.wikipedia.org/wiki/List_of_S%26P_500_companies) for the S&P 500's member list, with no key. The other provider for `Capability::INDICES`' `IndexConstituents` operation, FMP, is keyed.

## Scope

Only `MajorIndex::Sp500` is served. The Nasdaq-100 and Dow Jones Wikipedia articles list their components only inside a navbox template at the bottom of the page (ticker links grouped by sector, no headquarters/CIK/founding-year columns). That is a much thinner shape, and this adapter has no parser for it. Both return `NotSupported` on this provider; route to [FMP](fmp.md) for those two instead.

For `IndexConstituentChanges`, the adapter reads the S&P 500's additions and removals from the changes table in ["Historical components of the S&P 500"](https://en.wikipedia.org/wiki/Historical_components_of_the_S%26P_500). The Nasdaq-100 and Dow Jones report `NotSupported` for it, as they do for constituents.

`fetch_index_quote` also reports `NotSupported`: Wikipedia has no price data at all, so an `INDICES` route that includes it should also include a quoting provider (Yahoo, the default, already covers this).

## Setup

```rust no_run feature=wikipedia
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::INDICES, [Provider::Wikipedia])
        .build()
        .await?;

    let spx = providers.index("^GSPC");
    for member in spx.constituents().await?.iter().take(5) {
        println!(
            "{}: {} ({})",
            member.symbol,
            member.name.as_deref().unwrap_or("?"),
            member.sector.as_deref().unwrap_or("?")
        );
    }
    Ok(())
}
```

## What the fields mean

<!-- soothfast:bind finance_query::IndexConstituent -->
`IndexConstituent`'s eight columns come straight off the Wikipedia table's eight columns, in order: symbol, company name, GICS sector, GICS sub-industry, headquarters location, date added, CIK, and founding year. See [Indices](../indices.md#indexconstituent-fields) for the full field table.
<!-- /soothfast:bind -->

## Rate limits

Wikipedia documents no formal quota for article fetches. The pages are static and rarely change, and the client paces itself at 1 request/second.

## Next steps

- [Indices](../indices.md): the `Index` handle, `.constituents()`, and the full field reference
- [FMP Provider](fmp.md): keyed alternative covering constituents of all three major indices and the S&P 500's constituent-change history
- [Providers overview](index.md): routing and fallback
