# Contributing

Contributions to FinanceQuery are welcome.

!!! warning "V1 (Python) is not maintained"

    The legacy Python implementation in `/v1` is no longer actively maintained. All development focuses on the Rust library and server. The v1 source code, workflow, and documentation remain available for reference.

## Setup and workflow

Environment setup, the `make` and `prek` commands, the CI-form lint and test commands, commit message format, and the pull request process live in [CONTRIBUTING.md](https://github.com/Verdenroz/finance-query/blob/master/CONTRIBUTING.md). This page covers code standards and common tasks.

The library is split across workspace crates. The `finance-query` facade in `src/` owns the handles (`Ticker`, `Tickers`), the `finance` functions, the stream handles and the default provider registry (`src/providers/registry.rs`). `crates/base/` owns the models, the capability traits, dispatch (`ProviderSet`, `Routes`, health, retry), the shared provider kit and the two offline local providers. Every data source is its own crate under `crates/`, including Yahoo (`crates/yahoo/`), EDGAR and FRED, and no provider crate depends on another. The facade composes them where needed, as with the EDGAR lookup behind Yahoo symbol details. The server is in `server/src/` and the MCP server in `mcp/`.

## Code standards

### Write idiomatic Rust

Use standard patterns and avoid unnecessary complexity:

```rust ignore
// Good - simple and clear
pub async fn quote(&self) -> Result<Quote> {
    self.get_quote_data().await
}

// Bad - over-engineered
pub async fn quote(&self) -> Result<Quote, Box<dyn std::error::Error>> {
    match self.get_quote_data().await {
        Ok(data) => Ok(data),
        Err(e) => Err(Box::new(e)),
    }
}
```

### Document public APIs

Add doc comments to public items:

```rust ignore
/// Fetches the latest quote for the ticker.
///
/// # Example
///
/// ```no_run
/// use finance_query::{Raw, Ticker};
///
/// let ticker = Ticker::builder("AAPL").logo().build().await?;
/// let quote = ticker.quote::<Raw>().await?;
/// println!("Price: ${:.2}", quote.regular_market_price.unwrap_or(0.0));
/// ```
pub async fn quote(&self) -> Result<Quote> {
    // ...
}
```

## Testing guidelines

### Unit tests

Keep tests focused and fast:

```rust ignore
#[tokio::test]
async fn test_ticker_builder() {
    let ticker = Ticker::builder("AAPL")
        .region(Region::UnitedStates)
        .build()
        .await
        .unwrap();

    assert_eq!(ticker.symbol(), "AAPL");
}
```

### Integration tests

Mark network tests with `#[ignore]`:

```rust ignore
use finance_query::format::Raw;

#[tokio::test]
#[ignore = "requires network access"]
async fn test_real_quote() {
    let ticker = Ticker::builder("AAPL").logo().build().await.unwrap();
    let quote = ticker.quote::<Raw>().await.unwrap();
    assert!(!quote.symbol.is_empty());
}
```

### Doc tests

Use `no_run` for examples that require network access:

```rust ignore
/// # Example
///
/// ```no_run
/// # use finance_query::{Raw, Ticker};
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let ticker = Ticker::builder("AAPL").logo().build().await?;
/// let quote = ticker.quote::<Raw>().await?;
/// # Ok(())
/// # }
/// ```
```

## Common tasks

### Adding a new endpoint

Library side:

1. Add endpoint URL in `crates/yahoo/src/adapters/yahoo/endpoints.rs`:

    ```rust ignore
    // crates/yahoo/src/adapters/yahoo/endpoints.rs
    pub fn options_chain(symbol: &str) -> String {
        format!("{}/v7/finance/options/{}", BASE_URL, symbol)
    }
    ```

2. Define model in `crates/base/src/models/`:

    ```rust ignore
    // crates/base/src/models/options/
    #[derive(Debug, Clone, Deserialize)]
    pub struct OptionsChain {
        pub symbol: String,
        pub expiration_dates: Vec<NaiveDate>,
        // ...
    }
    ```

3. Add method to `Ticker`:

    ```rust ignore
    // src/ticker/
    pub async fn options(&self) -> Result<OptionsChain> {
        let url = endpoints::options_chain(&self.symbol);
        self.client.fetch_json(&url).await
    }
    ```

Server side, the handler does not call the library. It builds a GraphQL selection and runs it through `handlers/gql_bridge.rs`. The resolver in `server/src/graphql/` calls a service in `server/src/services/`, which holds the cache key, the TTL and the library call. Add the route to the manifest in `server/spec/routes.rs` as well, since the OpenAPI spec is generated from it.

```rust ignore
// server/src/handlers/options.rs
pub(crate) async fn get_options(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(symbol): Path<String>,
    Query(params): Query<OptionsQuery>,
) -> impl IntoResponse {
    let selection = build_options_selection(
        params.fields.as_deref(),
        params.limit,
        params.cursor.as_deref(),
    );
    let query = format!(
        "query GetOpts($symbol: String!) {{ ticker(symbol: $symbol) {{ options {selection} }} }}"
    );
    // Run `query` against `schema` through handlers/gql_bridge.rs
}

// Register route in server/src/handlers/mod.rs
.route("/options/{symbol}", get(options::get_options))
```

### Adding a provider

Each provider is its own crate under `crates/<name>/`, holding the HTTP adapter (`src/adapters/<name>/`) and the bridge that implements the capability traits (`src/providers/<name>.rs`). The root `finance-query` only wires it in.

1. Copy the closest existing crate (for example `crates/fmp` for a keyed API or `crates/nasdaq` for a keyless one) and rename it. `crates/*` is a workspace glob, so the crate needs no member entry.
2. Add the `Provider` variant in `crates/types/src/provider.rs`, gated on a `<name>` feature that you also declare in `finance-query-types` and `crates/base`.
3. Add the root wiring in `Cargo.toml`: a `finance-query-<name>` entry under `[workspace.dependencies]`, an optional dependency, and a feature.

    ```toml
    <name> = ["dep:finance-query-<name>", "finance-query-types/<name>", "finance-query-base/<name>"]
    ```

    Add the feature to `full` and to `[package.metadata.docs.rs]`.
4. Add the bridge to `REGISTRY` in `src/providers/registry.rs`, naming it by crate path: `finance_query_<name>::providers::<name>::<Name>Provider`.
5. If the provider has public configuration (`init`, `init_with`) or free functions, expose them from a `pub mod <name>` in `src/lib.rs` as a re-export from `finance_query_<name>::adapters::<name>`.
6. Add a page under `docs/library/providers/` and list it in the nav in `soothfast.toml`.

### Updating dependencies

Check for outdated dependencies:

```bash
cargo outdated
cargo update
make test-all  # Ensure everything still works
```

## Getting help

- Questions: open a GitHub Discussion
- Bugs: open a GitHub Issue with reproduction steps
- Security: report through GitHub Private Vulnerability Reporting, as described in [SECURITY.md](https://github.com/Verdenroz/finance-query/blob/master/SECURITY.md) (not public issues)

## License

By contributing, you agree that your contributions will be licensed under the MIT License.
