# Financial Modeling Prep (FMP)

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: Provider::Fmp](https://docs.rs/finance-query/latest/finance_query/providers/enum.Provider.html#variant.Fmp)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["fmp"] }
    ```

Financial Modeling Prep provides quotes, historical prices, fundamentals, analyst data, insider and congressional trades, market data, and screening. Free tier: 250 requests per day.

## Setup

Set the API key via environment variable:

```bash
export FMP_API_KEY="your-fmp-api-key"
```

No init call is needed: the provider reads the key when `Providers::builder().build()` runs.
To supply the key in code, pass it to the builder with `.api_key(Provider::Fmp, key)`, or
call `fmp::init(key)` once at startup. `fmp::init_with(key, options)` also sets the request
timeout. The client is a process-wide singleton: a second `init` or `init_with` call
with the same key and timeout succeeds, and one with a different key or timeout
returns `FinanceError::InvalidParameter`.

```rust no_run feature=fmp
use finance_query::fmp::{self, InitOptions};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fmp::init_with(
        "your-fmp-api-key",
        InitOptions::new().timeout(Duration::from_secs(60)),
    )?;
    Ok(())
}
```

FMP's own error messages map to these errors: "Limit Reach" (the plan's daily
allowance is spent) is `RateLimited` with a 24-hour `retry_after`, an endpoint
or parameter outside the plan (HTTP 402, or 403 without a key error) is
`NotEntitled`, and a rejected key is `AuthenticationFailed`.

## Usage

```rust no_run feature=fmp
use finance_query::format::Raw;
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Fmp, Provider::Yahoo])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let ticker = providers.ticker("AAPL").build().await?;
    let quote = ticker.quote::<Raw>().await?;
    println!("{} quote received", quote.symbol);
    Ok(())
}
```

## Capabilities

<!-- soothfast:bind finance_query::CompanyProfile -->
`Ticker::company_profile()` supports FMP through the FUNDAMENTALS route. It returns the provider symbol, company CIK, and IPO date together. Missing identifiers and dates, including FMP's empty strings, remain absent, and an IPO date that isn't a valid `YYYY-MM-DD` date is dropped; empty, ambiguous or mismatched profiles return errors. The profile is current company information, not a historical listing snapshot.
<!-- /soothfast:bind -->

Pass FMP's symbol spelling, such as `BRK-B`. Applications comparing providers must retain their own canonical symbol and verify the returned identity. The crate does not infer that two symbols represent the same security.

### Delisted companies

`Discovery::listing_status(ListingStatus::Delisted)` reads the first 100 rows of FMP's
`/stable/delisted-companies` list in one request. It returns `SymbolMatch`
records with `ipo_date` and `delisted_date` preserved. Missing dates stay `None`;
reused ticker symbols can have separate records with different dates. The
endpoint does not provide a stable security identifier, so `id` remains `None`.
To read the whole list, use the [resumable pages](#resumable-delisted-pages).

A failed request returns an error and is not cached. A successful result is
cached on the discovery handle.

```rust no_run feature=fmp
use finance_query::{Capability, ListingStatus, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .providers([Provider::Fmp])
        .route(Capability::DISCOVERY, [Provider::Fmp])
        .build()
        .await?;
    let delisted = providers.discovery().listing_status(ListingStatus::Delisted).await?;
    for stock in delisted {
        println!(
            "{}: IPO {:?}, delisted {:?}",
            stock.symbol, stock.ipo_date, stock.delisted_date
        );
    }
    Ok(())
}
```

### Resumable delisted pages

These page operations, the directories and bulk profiles below are library-only;
the REST, GraphQL and MCP servers do not expose them.

`Discovery::delisted_stocks_page(limit, cursor)` returns one `ProviderPage<SymbolMatch>`
of 1 to 100 rows. Persist its records and cursor together, then pass the cursor back
unchanged with the same `limit`. The cursor is bound to FMP, the operation and the
page size, contains no credentials, and resumes after a restart. Continue until
an empty page rather than treating a short page as the end. A repeated page or a
page with no new records is an error, distinct from the empty terminal page.

`Discovery::delisted_stocks_page_at(limit, page)` fetches one independent
zero-based page, below page 10,000 with 1 to 100 rows, and preserves IPO and
delisting dates. Use it for bounded concurrent scans. It has none of the cursor's
progress checks, so callers must track every page, reject repeated records and
confirm the empty end page.

Responses and traversal are bounded, and exceeding a bound returns an error
rather than a truncated list. Provider lists change over time and are not
historical snapshots; keep coverage and source observations in the application.

### Minute and daily stock bars

`Market::stock_bars_page(&request, cursor)` also reads FMP's minute
(`/stable/historical-chart/1min`) and daily (`/stable/historical-price-eod/full`)
history, back to 2004. FMP only serves split-adjusted bars, so requests must use
`PriceAdjustment::SplitAdjusted`. Minute bars cover regular trading hours only.

FMP answers a minute request with just the last three calendar days of its range
and caps daily history at 5,000 rows, so each page requests one window that comes
back whole: three calendar days for minutes, starting and ending on weekdays (two
requests per week), and about 19 years for days. The `next` cursor carries the
following window. FMP reports minutes in New York time; bars carry the matching
UTC timestamp, and daily bars are stamped at midnight New York time, as Massive's
are. FMP has no bars for long-delisted tickers, and it files history under today's
ticker (`META` returns 2012 bars, `FB` returns none).

### Stock directories and bulk profiles

`Discovery::stock_list()` fetches `/stable/stock-list`, the global directory,
including records whose trading status is unknown. `listing_status(ListingStatus::Active)` reads
`/stable/actively-trading-list`. Both can include non-US instruments and funds,
and they commonly provide only the symbol and name, so missing exchange, type and
identity fields stay absent. Use profiles or Massive reference data to classify
the intended stock universe.

`Discovery::company_profiles_bulk(part)` fetches exactly one numbered
`/stable/profile-bulk` part. It accepts CSV (including quoted commas, newlines and
a UTF-8 BOM) or a JSON array and returns `Vec<CompanyProfile>`, mapped like
individual profiles: CIK, CUSIP, ISIN, IPO date, exchange and the active, ETF,
ADR and fund flags are kept when supplied. CIK identifies a company, not a share
class, and these are current profiles, not dated history.

```rust no_run feature=fmp
use finance_query::{Capability, ListingStatus, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .providers([Provider::Fmp])
        .route(Capability::DISCOVERY, [Provider::Fmp])
        .build()
        .await?;
    let directory = providers.discovery().stock_list().await?;
    let active = providers.discovery().listing_status(ListingStatus::Active).await?;
    let profiles = providers.discovery().company_profiles_bulk(0).await?;
    println!("{} listed, {} active, {} profiles", directory.len(), active.len(), profiles.len());
    Ok(())
}
```

Directories and bulk parts are slow downloads, so these calls wait at least two
and ten minutes respectively, or longer if `Providers::builder().timeout(...)`
is set higher. A bulk part is about 30 MB and FMP sends it uncompressed. Large CSV parts parse off the async worker threads. Blank bodies, malformed rows, denied access, rate limits, server and
transport failures are errors, never empty parts. A header-only CSV or `[]` is an
empty part. Bulk results are not cached, no further parts are fetched implicitly,
and an empty part does not prove the dataset is complete.

FMP asks callers to space profile-bulk calls at least 60 seconds apart
([FMP FAQ](https://site.financialmodelingprep.com/faqs)); the crate applies only
the configured account rate. The
[part documentation](https://site.financialmodelingprep.com/it/faqs?code=marketPerformance)
currently describes four parts (0 through 3), so retrieve each part you need
explicitly.

The FMP provider serves these capabilities. Anything it does not serve returns
`NotSupported`, so dispatch falls through to the next routed provider.

| Capability | Served by FMP |
|------------|---------------|
| `QUOTE` | Quotes and batch quotes |
| `CHART` | Charts at 1m (ranges up to three days), 5m, 15m, 30m, 1h and 1d; minute and daily stock bars |
| `FUNDAMENTALS` | Company profile, financial statements, price target consensus and summary, rating consensus, TTM key metrics and ratios, share float, ETF profile, earnings surprises, grading actions |
| `CORPORATE` | News, dividends and splits, similar symbols, press releases, executive compensation, employee count |
| `FILINGS` | Insider trades, congressional trades, fails to deliver |
| `DISCOVERY` | Symbol search, screener, stock list, listing status, delisted pages, bulk profiles |
| `CALENDAR` | Earnings, IPO, dividend, split and economic calendars |
| `MARKET` | Market movers, sector performance and its history, sector and industry P/E |
| `INDICES` | Index quotes; constituents of the S&P 500, Nasdaq 100 and Dow Jones; constituent changes for the S&P 500 |
| `COMMODITIES` | Commodity quotes |
| `FOREX` | Forex quotes and news |
| `CRYPTO` | Crypto quotes and news; a quote's `volume_24h` is FMP's `volume`, which is already in the quote currency |
| `OPTIONS`, `ECONOMIC`, `FUTURES` | Not served |

Weekly, monthly and quarterly charts are not served; FMP has no native bars at
those intervals. FMP returns at most 5,000 daily rows per request, so a daily
chart reads its range in 4,900-day windows, newest first, one request each,
and stops at the first empty window. Daily candles are stamped at midnight New
York time. Forex
quotes carry no bid or ask. A stock, index, forex, commodity or crypto quote
that FMP answers with no rows is `SymbolNotFound`. Raw SEC filings and institutional holdings come
from EDGAR.

## FMP analyst and TTM `Ticker` methods

These route through `Capability::FUNDAMENTALS`. FMP is the only provider that
serves `price_target_summary()`. Yahoo also serves the other four, so put FMP
first in that route to get FMP's figures.

```rust,ignore
let providers = Providers::builder()
    .route(Capability::FUNDAMENTALS, [Provider::Fmp, Provider::Yahoo])
    .build()
    .await?;
let ticker = providers.ticker("AAPL").build().await?;

let target = ticker.price_target_consensus().await?;  // high / low / mean / median
let activity = ticker.price_target_summary().await?;  // targets published per window
let rating = ticker.rating_consensus().await?;        // grade distribution + label

let metrics = ticker.key_metrics_ttm().await?;        // current TTM valuation/returns
let ratios = ticker.ratios_ttm().await?;              // current TTM margins/per-share
```

| Method | Returns | FMP endpoint |
|--------|---------|--------------|
| `price_target_consensus()` | `PriceTargetConsensus` | `/stable/price-target-consensus` |
| `price_target_summary()` | `PriceTargetSummary` | `/stable/price-target-summary` |
| `rating_consensus()` | `RatingConsensus` | `/stable/grades-consensus` |
| `key_metrics_ttm()` | `KeyMetricsTtm` | `/stable/key-metrics-ttm` |
| `ratios_ttm()` | `FinancialRatiosTtm` | `/stable/ratios-ttm` |
| `executive_compensation()` | `Vec<ExecutiveCompensation>` | `/stable/governance-executive-compensation` |
| `employee_count()` | `Vec<EmployeeCount>` | `/stable/historical-employee-count` |

Per-share TTM metrics are served by `ratios_ttm()`, not `key_metrics_ttm()`:
FMP's stable tier moved them between the two endpoints.

`executive_compensation()` and `employee_count()` route through
`Capability::CORPORATE` instead, which EDGAR also serves. FMP also serves `share_float()`, which the
default Yahoo route already covers; routing `FUNDAMENTALS` to FMP only changes
which source answers it.

The TTM snapshots are single always-current rollups; `financials(..)` remains the
period-indexed series. FMP computes the trailing window server-side, so partial
periods and restatements are handled there rather than by summing four quarters
client-side.

## FMP-only functions

`finance_query::fmp` also exposes two calls no routed capability covers.
`fmp::analyst_estimates(symbol, frequency, limit)` returns up to `limit`
`AnalystEstimate` rows, one per annual or quarterly period; a `limit` of 0 is
`InvalidParameter`. `fmp::analyst_recommendations(symbol)` returns the dated
history of `AnalystRecommendation` counts.

## Insider trades

FMP's insider-trading feed is served through the FILINGS route. Route
`Capability::FILINGS` to FMP and call `providers.filings(symbol).insider_trades(limit)`,
which returns the same `InsiderTrade` records as EDGAR, including the insider's
CIK and the filing date. FMP has no form type or accession number, so those
stay `None`.

## See also

- [Multi-provider architecture](index.md): provider configuration and strategies
- [Ticker API](../ticker.md): single-symbol data access
