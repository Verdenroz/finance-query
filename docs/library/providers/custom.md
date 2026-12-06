# Custom providers

A crate outside this repository can serve data through the same handles the built-in providers use. It depends on `finance-query` alone and needs no feature flag:

```toml
[dependencies]
finance-query = "4"
```

A provider is a type that implements three things:

| Trait | What it declares |
|-------|------------------|
| `ProviderCore` | The provider's id, from `Provider::custom("your-id")` |
| One capability trait per `Capability` it serves (`QuoteProvider`, `ChartProvider`, `ForexProvider`, ...) | The fetch methods |
| `ProviderAdapter` | Which capability traits it implements, through the `as_*` accessors |

Each capability trait has one required method. Every other method has a default body that returns `FinanceError::NotSupported`, which dispatch skips to try the next provider in the route, so a provider implements only what its data source has.

## A forex provider

```rust no_run
use std::collections::HashMap;
use std::sync::Arc;

use finance_query::{
    Capability, FinanceError, ForexProvider, ForexQuote, Provider, ProviderAdapter, ProviderCore,
    Providers, Result, async_trait, init,
};

#[derive(Default)]
struct FixedRates {
    rates: HashMap<(String, String), f64>,
}

impl ProviderCore for FixedRates {
    fn id(&self) -> Provider {
        Provider::custom("fixed-rates")
    }
}

impl ProviderAdapter for FixedRates {
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }
}

#[async_trait]
impl ForexProvider for FixedRates {
    async fn fetch_forex_quote(&self, from: &str, to: &str) -> Result<ForexQuote> {
        let rate = self
            .rates
            .get(&(from.to_string(), to.to_string()))
            .copied()
            .ok_or_else(|| FinanceError::SymbolNotFound {
                symbol: Some(format!("{from}{to}")),
                context: "no rate in the table".to_string(),
            })?;
        Ok(init!(ForexQuote {
            symbol: format!("{from}{to}"),
            price: Some(rate),
            ..ForexQuote::default()
        }))
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let providers = Providers::builder()
        .with_adapter(Arc::new(FixedRates::default()))
        .route(Capability::FOREX, [Provider::custom("fixed-rates")])
        .build()
        .await?;
    let quote = providers.forex("EUR", "USD").quote().await?;
    println!("{:?}", quote.price);
    Ok(())
}
```

`with_adapter` registers the provider and `route` puts it in the list for a capability. A custom provider can share a route with built-in ones, in any order: `route(Capability::FOREX, [Provider::custom("fixed-rates"), Provider::Frankfurter])` asks yours first and falls back to Frankfurter.

`ProviderAdapter::capabilities` is derived from the accessors you override, so a provider cannot advertise a capability it does not implement.

## Building response models

Response models are `#[non_exhaustive]`, so a struct literal does not compile outside this crate. Build them with `init!`:

- `init!(ForexQuote { symbol, price, ..ForexQuote::default() })` sets the named fields and takes the rest from the base.
- Without a base, `init!` requires every field, as a struct literal would.

`Options` has a constructor in place of public fields: `Options::from_contracts(symbol, expiration_dates, calls, puts)`.

## What is stable

Within a major version:

- The capability traits, `ProviderAdapter`, `ProviderCore` and every method documented on them keep their names and signatures.
- A minor release may add a method to a trait. It always has a default body, so existing providers keep compiling.
- A minor release may add a field to a response model. Providers that build models with `init!` and a base keep compiling.

Methods hidden from the documentation exist for specific built-in providers and can change in any release. So can everything in the `finance-query-*` crates the library is built from: depend on `finance-query` only.

## A complete crate

[`examples/custom-provider`](https://github.com/Verdenroz/finance-query/tree/master/examples/custom-provider) is a standalone crate with its own workspace. CI builds and tests it against the library with no features on every pull request, including a test that implements all fifteen capability traits.
