# Custom providers

A crate outside this repository can serve data through the same handles the built-in providers use. It depends on `finance-query` alone and needs no feature flag:

```toml
[dependencies]
finance-query = "4.0.0-rc.4"
```

A provider is a type that implements three things:

| Trait | What it declares |
|-------|------------------|
| `ProviderCore` | The provider's id, from `Provider::custom("your-id")` |
| One capability trait per `Capability` it serves (`QuoteProvider`, `ChartProvider`, `ForexProvider`, ...) | The fetch methods |
| `ProviderAdapter` | Which capability traits it implements, through the `as_*` accessors |

Each capability trait has one required method, except `CorporateProvider`, which requires `fetch_news` and `fetch_events`. Every other method has a default body that returns `FinanceError::NotSupported`, which dispatch skips to try the next provider in the route, so a provider implements only what its data source has.

A custom `QuoteProvider` returns a `QuoteSummaryResponse`, the same module layout Yahoo's quote summary uses, so the `Ticker` accessors read it unchanged. Each accessor reads the module of the same name, so fill every module your source can supply: a module left `None` reads as `None`.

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
            .ok_or_else(|| {
                FinanceError::symbol_not_found(format!("{from}{to}"), "no rate in the table")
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

`with_adapter` registers the provider and `route` puts it in the list for a capability. A custom provider can share a route with built-in ones, in any order: `route(Capability::FOREX, [Provider::custom("fixed-rates"), Provider::Frankfurter])` asks yours first and falls back to Frankfurter. A custom id must not be a built-in provider id or alias, such as `fmp` or `polygon`, even in a build without that provider's feature: `build()` rejects the adapter with `FinanceError::InvalidParameter`.

`ProviderAdapter::capabilities` is derived from the accessors you override, so a provider cannot advertise a capability it does not implement.

## Building response models

Response models are `#[non_exhaustive]`, so a struct literal does not compile outside this crate. Build them with `init!`:

- `init!(ForexQuote { symbol, price, ..ForexQuote::default() })` sets the named fields and takes the rest from the base.
- Without a base, `init!` requires every field, as a struct literal would.

Build `Options` with `Options::from_contracts(symbol, expiration_dates, calls, puts)`, which groups the contracts into one chain per expiration and derives the strikes.

`Dividend` takes `..Dividend::default()` as its base like the other models. `ChartEvents::from_parts(dividends, splits, capital_gains)` wraps the three lists a `CorporateProvider` returns from `fetch_events`. Rows that share a timestamp become one row: dividend and capital gain amounts are summed, a split repeating the same ratio counts once, and differing split ratios are multiplied.

## Reading the builder's options

`ProvidersBuilder::api_key`, `endpoint` and `requests_per_minute` apply to a custom provider by its id, the same as to a built-in one. The provider reads them with `ProviderOptions::current` inside a fetch method:

```rust no_run
use finance_query::{
    FinanceError, ForexProvider, ForexQuote, Provider, ProviderCore, ProviderOptions, Result,
    async_trait, init,
};

struct Desk;

impl ProviderCore for Desk {
    fn id(&self) -> Provider {
        Provider::custom("desk")
    }
}

#[async_trait]
impl ForexProvider for Desk {
    async fn fetch_forex_quote(&self, from: &str, to: &str) -> Result<ForexQuote> {
        let options = ProviderOptions::current(self.id());
        let Some(key) = options.api_key else {
            return Err(FinanceError::authentication_failed("the desk needs an API key")
                .with_provider(self.id()));
        };
        let origin = options.endpoint.as_deref().unwrap_or("https://rates.example");
        // call `{origin}/{from}{to}` with `key`, within `options.requests_per_minute`
        Ok(init!(ForexQuote {
            symbol: format!("{from}{to}"),
            ..ForexQuote::default()
        }))
    }
}
```

The builder rejects an endpoint or budget for a provider whose `ProviderAdapter::accepts_endpoint` or `accepts_request_budget` returns `false`, so override whichever the provider honours. A custom provider needs no API key for an endpoint or budget; the key is `None` when none was set. The library does not enforce the budget: the provider paces its own requests.

`ProviderOptions::current` returns empty options outside a fetch, so read it per call rather than caching it in the adapter. [`examples/custom-provider`](https://github.com/Verdenroz/finance-query/tree/master/examples/custom-provider) has a `RateDesk` provider and tests for each setting.

## What is stable

Within a major version:

- The capability traits, `ProviderAdapter`, `ProviderCore` and every method documented on them keep their names and signatures.
- A minor release may add a method to a trait. It always has a default body, so existing providers keep compiling.
- A minor release may add a field to a response model. Providers that build models with `init!` and a base keep compiling.
- A minor release may add a field to a `FinanceError` variant. Providers that build errors with the constructors, such as `FinanceError::symbol_not_found(symbol, context)`, keep compiling. A transport or parse failure from the provider's own HTTP client or parser is `FinanceError::http(source)` or `FinanceError::json(source)`; chain `with_provider(self.id())` to name the provider.

Methods hidden from the documentation exist for specific built-in providers and can change in any release. So can everything in the `finance-query-*` crates the library is built from: depend on `finance-query` only.

## A complete crate

[`examples/custom-provider`](https://github.com/Verdenroz/finance-query/tree/master/examples/custom-provider) is a standalone crate with its own workspace. CI builds and tests it against the library with no features on every pull request, including a test that implements all fifteen capability traits.
