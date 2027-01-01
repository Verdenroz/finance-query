# Error handling

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: FinanceError](https://docs.rs/finance-query/latest/finance_query/enum.FinanceError.html)

Finance Query uses a single `FinanceError` enum for all error cases. Every library method returns `Result<T, FinanceError>`.

## Error variants

<!-- soothfast:bind finance_query::error::FinanceError -->

| Variant | When it occurs | Retriable |
|---------|---------------|-----------|
| `AuthenticationFailed` | A provider rejected the credential: Yahoo crumb/cookie auth failure, a bad API key, EDGAR init rejected | ✓ (Yahoo only, whose session a new handshake recovers) |
| `NotEntitled` | The key is valid, but the plan doesn't include the data, such as Massive minute bars older than the plan's history | ✗ |
| `ProviderNotConfigured` | A provider was called before it was given its API key or contact email, such as `FRED_API_KEY` or `EDGAR_EMAIL` unset. Names the provider and the environment variable. A key or email that is set but malformed is `InvalidParameter` | ✗ |
| `SymbolNotFound` | Ticker symbol doesn't exist or returned no data | ✗ |
| `RateLimited` | Provider rate limit exceeded | ✓ |
| `Http` | Transport-level HTTP failure (DNS, TLS, connection refused, timeout), or a response body the HTTP client could not decode as JSON. The HTTP client's error is the boxed `source` field | ✓ (not a body decode failure) |
| `Network` | Same, from a provider that authenticates by query string, so the source URL is withheld | ✓ |
| `Json` | Provider returned malformed JSON. The parser's error is the boxed `source` field | ✗ |
| `ResponseStructure` | Missing or malformed response fields | ✗ |
| `InvalidParameter` | Bad input: invalid symbols, unsupported interval/range combo | ✗ |
| `Timeout` | Request timed out | ✓ |
| `Server` | Provider returned 5xx status | ✓ |
| `Internal` | Internal library error | ✗ |
| `Io` | I/O error | ✗ |
| `Indicator` | Indicator calculation failure (`indicators` feature) | ✗ |
| `ExternalApi` | A provider or other service API returned an HTTP error status (any status, unlike `Server`) | ✓ (5xx only) |
| `Provider` | A provider failed in a way no other variant describes, such as a malformed BLS request or a FiscalData query error | ✗ |
| `FeedParse` | RSS/Atom feed parse failure | ✗ |
| `Translation` | Translation backend failure (`translation` feature) | ✗ |
| `Stream` | A streaming connection failed or ended, or the consumer fell behind. `kind` is `Connect`, `Protocol`, `Closed` or `Lagged` | ✗ |
| `NotSupported` | Provider doesn't support the requested operation | ✗ |
| `NoProviderAvailable` | No configured provider serves the requested capability | ✗ |
| `NoProviderSupports` | Several routed providers were tried and each declined the operation. Lists the providers that declined | ✗ |
| `ProviderNotRegistered` | A route names a provider id no adapter was registered for. Raised by `build()`, so a misconfigured route fails at startup rather than on the first request | ✗ |

<!-- /soothfast:bind -->

`AuthenticationFailed`, `NotEntitled`, `SymbolNotFound`, `RateLimited`, `Http`, `Json`, `ResponseStructure`, `Timeout`, `Server` and `ExternalApi` carry a `provider: Option<Provider>`. The library fills it in with the provider that failed, both for calls routed through `Providers`, so a caller can tell which of several routed providers rate limited, and for provider functions called directly, such as `edgar::submissions` or `fred::series`. `openfigi` functions are the exception: OpenFIGI is not a `Provider`, so their errors carry none. A key OpenFIGI rejects with 401 or 403 is `AuthenticationFailed`, a 429 is `RateLimited`, an oversized batch (413) is `InvalidParameter`, and an error status other than 401, 403, 413 or 429 is `ExternalApi` with `OpenFIGI` as its `service`. `Network`, `Provider`, `NotSupported`, `ProviderNotConfigured` and `ProviderNotRegistered` always name their provider. `FinanceError::provider()` returns the provider for any variant that has one, and `with_provider()` sets it on a custom adapter's error when none is set yet. The remaining variants describe input, configuration or local failures and carry no provider.

Every variant with named fields is `#[non_exhaustive]`, so fields can be added in a minor release. Build one with its constructor, the variant name in snake_case, such as `FinanceError::symbol_not_found(symbol, context)` or `FinanceError::invalid_parameter(param, reason)`; the `Provider` variant's constructor is `provider_error`. `FinanceError::not_found(context)` builds a `SymbolNotFound` for a response that does not name the symbol, which `with_symbol()` attaches later. `?` on a `reqwest` request or a `serde_json` parse builds `Http` or `Json` through `From`, with no provider set. An adapter with another HTTP client or parser builds them with `FinanceError::http(source)` and `FinanceError::json(source)`, which take any boxable error. A pattern on one of these variants needs `..`.

## Checking error types

Match on the variant to react to specific failures. This example runs as a real test and needs no network:

```rust covers=finance_query::error::FinanceError
use finance_query::FinanceError;
use std::time::Duration;

let error = FinanceError::rate_limited(Some(Duration::from_secs(2)));

match &error {
    FinanceError::RateLimited { retry_after, .. } => {
        if let Some(delay) = retry_after {
            // In async code, back off before retrying:
            // tokio::time::sleep(*delay).await;
            assert_eq!(*delay, Duration::from_secs(2));
        }
    }
    FinanceError::SymbolNotFound { symbol, .. } => {
        eprintln!("Symbol not found: {:?}", symbol);
    }
    _ => eprintln!("{}", error),
}
```

## Inspecting the source

`Http` and `Json` box the underlying error in their `source` field, which is also what `Error::source()` returns. Downcast it when you need it:

```rust no_run
use finance_query::FinanceError;

fn is_connect_failure(error: &FinanceError) -> bool {
    match error {
        FinanceError::Http { source, .. } => source
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|e| e.is_connect()),
        _ => false,
    }
}
```

## Retry logic

Use `is_retriable()` and `retry_after()` to decide whether and when to retry:

```rust capture-output
use finance_query::FinanceError;

fn should_retry(error: &FinanceError, attempt: u32) -> bool {
    error.is_retriable() && attempt <= 3
}

fn retry_delay(error: &FinanceError) -> std::time::Duration {
    error
        .retry_after()
        .unwrap_or(std::time::Duration::from_secs(1))
}

let rate_limited = FinanceError::rate_limited(Some(std::time::Duration::from_secs(10)));
println!("attempt 1 retriable: {}", should_retry(&rate_limited, 1));
println!("attempt 4 retriable: {}", should_retry(&rate_limited, 4)); // give up after 3 attempts
println!("retry delay: {:?}", retry_delay(&rate_limited));

assert!(should_retry(&rate_limited, 1));
assert!(!should_retry(&rate_limited, 4));
assert_eq!(retry_delay(&rate_limited).as_secs(), 10);
```

```text soothfast-output
attempt 1 retriable: true
attempt 4 retriable: false
retry delay: 10s
```

The built-in retriable variants are `RateLimited`, `Timeout`, `Http`, `Network` and `Server`, plus `ExternalApi` for 5xx statuses and `AuthenticationFailed` from Yahoo, whose expired cookie and crumb session a new handshake recovers. A credential rejected by any other provider fails the same way on retry, so it is not retriable. An `Http` error whose body failed to decode is a parse failure like `Json`, so it is not retriable. `retry_after()` suggests 2 seconds for a `Timeout` and for an `Http` error whose transport error timed out, 5 seconds for a 5xx `Server` error, 1 second for a Yahoo `AuthenticationFailed`, and the provider's own delay for `RateLimited` when it sent one. Other errors return `None`.

## Error categorization

<!-- soothfast:bind finance_query::error::ErrorCategory -->
Use `category()` for logging and metrics. Every variant maps to one of ten
`ErrorCategory` values:

| Category | Variants |
|----------|----------|
| `Auth` | `AuthenticationFailed`, `NotEntitled` |
| `RateLimit` | `RateLimited` |
| `Timeout` | `Timeout`, and `Http` when its transport error timed out |
| `Server` | `Server`, `ExternalApi` |
| `NotFound` | `SymbolNotFound` |
| `Validation` | `InvalidParameter`, `Indicator`, `NotSupported`, `NoProviderSupports`, `NoProviderAvailable`, `ProviderNotConfigured`, `ProviderNotRegistered` |
| `Parsing` | `Json`, `ResponseStructure`, `FeedParse`, and `Http` when the response body failed to decode |
| `Provider` | `Provider` |
| `Network` | `Http` (other transport failures), `Network`, `Stream`, `Io` |
| `Other` | `Internal`, `Translation` |

`ErrorCategory` is `#[non_exhaustive]`, so a `match` on it needs a wildcard arm.
<!-- /soothfast:bind -->

```rust capture-output covers=finance_query::error::ErrorCategory
use finance_query::{ErrorCategory, FinanceError};

let error = FinanceError::rate_limited(None);

let log_line = match error.category() {
    ErrorCategory::Auth => "warn: auth failure",
    ErrorCategory::RateLimit => "warn: rate limited, backing off",
    ErrorCategory::Timeout => "warn: timeout",
    ErrorCategory::Server => "error: upstream server error",
    ErrorCategory::NotFound => "info: symbol not found",
    ErrorCategory::Validation => "warn: invalid input",
    ErrorCategory::Parsing => "error: parse failure",
    ErrorCategory::Network => "warn: network failure",
    ErrorCategory::Other => "error: unclassified failure",
    _ => "error: unrecognised category",
};
assert_eq!(log_line, "warn: rate limited, backing off");
println!("category = {:?}", error.category());
println!("log_line = {log_line:?}");
```

```text soothfast-output
category = RateLimit
log_line = "warn: rate limited, backing off"
```

## Adding context

Enrich errors with symbol and context using the fluent API:

```rust capture-output
use finance_query::FinanceError;

let error = FinanceError::not_found("")
    .with_symbol("AAPL")
    .with_context("from batch quote fetch");

match &error {
    FinanceError::SymbolNotFound { symbol, context, .. } => {
        println!("symbol: {:?}", symbol);
        println!("context: {}", context);
        assert_eq!(symbol.as_deref(), Some("AAPL"));
        assert_eq!(context, "from batch quote fetch");
    }
    _ => unreachable!(),
}
```

```text soothfast-output
symbol: Some("AAPL")
context: from batch quote fetch
```

`with_symbol()` only sets the symbol on `SymbolNotFound` errors. `with_context()` sets context on `AuthenticationFailed`, `SymbolNotFound`, `ResponseStructure`, `Server`, `Provider` and `FeedParse`.

## Batch response errors

When using `Tickers`, per-symbol errors are stored in the response rather than returned as `Result::Err`. Each entry is a `SymbolError` with the failure's `category` (an `ErrorCategory`) and its `message`; it implements `Display` as the message. In JSON the category is the snake_case name, such as `rate_limit` or `network`:

```rust no_run
use finance_query::Tickers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::builder(vec!["AAPL", "MSFT", "NOTREAL"]).build().await?;
    let response = tickers.quotes().await?;

    // The fetch succeeded, but individual symbols may have failed
    for (symbol, error_str) in &response.errors {
        eprintln!("{}: {}", symbol, error_str);
    }

    // Convenience methods
    println!("Success: {}, Failed: {}", response.success_count(), response.error_count());
    if !response.all_successful() {
        eprintln!("Some symbols failed");
    }
    Ok(())
}
```

## Provider-specific errors

When using multiple providers, `NotSupported` and `NoProviderAvailable` help diagnose missing capabilities. Both carry a `candidates` list of other providers that declare the capability:

```rust
use finance_query::{FinanceError, Operation, Provider};

let error = FinanceError::not_supported(Provider::Yahoo, Operation::Quote, Vec::new());

match &error {
    FinanceError::NotSupported { provider, operation, .. } => {
        // e.g. AlphaVantage doesn't do options: expected
        eprintln!("{} does not support {}", provider, operation);
    }
    FinanceError::NoProviderAvailable { capability, .. } => {
        // No configured provider supports this operation
        eprintln!("No provider available for {:?}", capability);
    }
    _ => {}
}
```

When every routed provider fails, the call returns one of their errors. A retriable error such as `RateLimited`, `Timeout` or `Server` is preferred over `SymbolNotFound`, so a caller still retries a symbol another provider could not find. `SymbolNotFound` and other failures are preferred over `NotEntitled`, `ProviderNotConfigured` and an `AuthenticationFailed` from any provider but Yahoo, so an unknown symbol is not reported as a key problem. A Yahoo `AuthenticationFailed` is retriable and ranks with the retriable errors. Among errors these rules do not separate, the last one to arrive wins: the last provider tried under `Fetch::Sequential`, the last to finish under `Fetch::Parallel`.
