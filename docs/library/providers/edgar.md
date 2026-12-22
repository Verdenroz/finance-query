# EDGAR API reference

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: edgar](https://docs.rs/finance-query/latest/finance_query/edgar/index.html)

The EDGAR module provides access to SEC (Securities and Exchange Commission) EDGAR filings and XBRL financial data. All EDGAR APIs are free and public and require only a User-Agent header with a contact email. The module is always available and needs no feature flag.

!!! info "Contact email required"
    SEC EDGAR requires all automated requests to include a User-Agent header with a valid contact email address. Set `EDGAR_EMAIL`, or call `edgar::init(email)` once per process. A call made with neither returns `ProviderNotConfigured`.

## Initialization

### Basic initialization

```rust capture-output
use finance_query::edgar;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Required: Contact email for SEC compliance
    edgar::init("user@example.com")?;
    Ok(())
}
```

```text soothfast-output
```

### Advanced configuration

```rust capture-output
use finance_query::edgar::{self, EdgarOptions};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init_with(
        EdgarOptions::new("user@example.com")
            .app_name("my-financial-app")     // Optional: default is "finance-query"
            .timeout(Duration::from_secs(60)) // Optional: default is 30 seconds
            .requests_per_minute(480),        // Optional: default is SEC's limit, 600
    )?;
    Ok(())
}
```

```text soothfast-output
```

## Rate limiting

The EDGAR client spaces requests evenly at SEC's limit of 10 requests per second, across every call in the process, so you do not need to manage rate limiting yourself. If SEC still pushes back, the refused call returns `RateLimited` with the wait in `retry_after`, and the client pauses and slows down for the calls after it. A pause of up to ten seconds holds later calls. During a longer one, such as SEC's ten-minute block, they return `RateLimited` at once without a request.

Any other 403 from SEC returns `AuthenticationFailed`. It means either that the contact email in the User-Agent was rejected or that the file does not exist, since SEC answers 403 for missing files in parts of its archive.

```rust no_run
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    // These requests are automatically rate-limited
    let cik1 = edgar::resolve_cik("AAPL").await?;
    let cik2 = edgar::resolve_cik("MSFT").await?;
    let cik3 = edgar::resolve_cik("GOOGL").await?;
    // Executed at max 10 req/sec automatically
    Ok(())
}
```

## Ticker to CIK resolution

Convert a stock ticker symbol to its SEC Central Index Key (CIK) number. The ticker-to-CIK mapping is fetched once and cached for the process; a symbol that misses a copy older than 24 hours refetches it once before returning `SymbolNotFound`. Lookups ignore case and share-class separators, so `BRK-B`, `BRK.B` and `BRKB` all resolve. A separator is dropped only to reach a dashed SEC ticker, so `NG.L` does not resolve to `NGL`.

A mutual fund or ETF share class missing from SEC's company list is looked up in its fund list, so `LACAX` resolves too. The CIK is that of the trust that runs the fund, and a trust often runs many funds, so its filings cover all of them.

```rust no_run
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    // Resolve ticker to CIK (cached after first fetch)
    let cik = edgar::resolve_cik("AAPL").await?;
    println!("Apple CIK: {}", cik); // Output: Apple CIK: 320193

    // Subsequent lookups use the cache (no network request)
    let cik2 = edgar::resolve_cik("AAPL").await?; // Instant

    // Case-insensitive lookup
    let cik3 = edgar::resolve_cik("aapl").await?; // Also works
    Ok(())
}
```

### CIK structure

A CIK is a unique identifier of up to 10 digits assigned by the SEC to companies and individuals who file with the commission. Examples:

- Apple Inc.: `320193`
- Microsoft Corp.: `789019`
- Alphabet Inc.: `1652044`

## Filing history (submissions)

Fetch filing history and company metadata from SEC EDGAR. The response holds the most recent ~1000 filings inline, with references to additional history files for older filings.

```rust no_run covers=finance_query::EdgarSubmissions
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    // Get CIK first
    let cik = edgar::resolve_cik("AAPL").await?;

    // Fetch filing history
    let submissions = edgar::submissions(cik).await?;

    // Company information
    if let Some(name) = &submissions.name {
        println!("Company: {}", name);
    }
    if let Some(cik) = &submissions.cik {
        println!("CIK: {}", cik);
    }
    if let Some(sic) = &submissions.sic {
        println!("SIC: {}", sic);
    }
    if let Some(fiscal_year_end) = &submissions.fiscal_year_end {
        println!("Fiscal Year End: {}", fiscal_year_end);
    }

    // Recent filings
    if let Some(filings) = &submissions.filings {
        for filing in filings.recent.iter().take(5) {
            let date = filing.filing_date.map_or_else(|| "?".to_string(), |d| d.to_string());
            println!("{} filed on {}: {}", filing.form, date, filing.accession_number);
            if let Some(description) = &filing.primary_doc_description {
                println!("  {}", description);
            }
        }
    }
    Ok(())
}
```

<!-- soothfast:claim finance_query::de_edgar_submissions.perfcnt.instructions < 7000000 -->
- Parsing a company's full submissions JSON (~1,000 recent filings) into
  `EdgarSubmissions` costs under 7 million CPU
  instructions.

### Submission structure

<!-- soothfast:bind finance_query::EdgarSubmissions -->

The `EdgarSubmissions` response contains:

- Company info: `name`, `cik`, `sic`, `sic_description`, `fiscal_year_end`
- Filings: `filings.recent`, one `EdgarFiling` per recent filing with its form type, dates, accession number and primary document
- Insider flags: `insider_transaction_for_owner_exists` and `insider_transaction_for_issuer_exists` as `Option<bool>`
- History: `filings.files`, references to additional filing history files for older filings, each with its `filing_from` and `filing_to` dates

<!-- /soothfast:bind -->

### Find older filings

`edgar::find_filings(symbol, form, from, to)` returns every filing of one form filed between two dates, both included, newest first. It reads the recent list and then only the older history files those dates touch, so it reaches back to the company's first EDGAR filing.

```rust no_run
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    let filings =
        edgar::find_filings("AAPL", "10-K", "1995-01-01".parse()?, "2000-12-31".parse()?).await?;
    for filing in &filings {
        println!("{:?} {}", filing.filing_date, filing.edgar_url());
    }
    Ok(())
}
```

- `form` is SEC's exact form name, ignoring case. `"10-K"` does not return amendments (`"10-K/A"`) or the older `"10-K405"`.
- `edgar_url()` links the main document. Many filings from the 1990s name none, so it links the filing's full text file.
- A company that no longer trades has no ticker. Call `edgar::find_filings_under(cik, form, from, to)` with its CIK.
- An older history file that cannot be read fails the call, so a returned list is never missing filings without saying so.

### Every filing on a day

`edgar::filings_on(day)` returns every filing SEC received on one day, from every company and person, back to 1994-07-01.

```rust no_run
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    let filings = edgar::filings_on("2026-12-21".parse()?).await?;
    for filing in filings.iter().filter(|f| f.form == "8-K") {
        println!("{:?} {}", filing.company_name, filing.edgar_url());
    }
    Ok(())
}
```

- Each company or person on a filing gets its own row, so a Form 4 appears for both the issuer and the insider. Count distinct `accession_number` values to count filings.
- Weekends and holidays return an empty list.
- SEC publishes a day's list around 10 pm New York time, sometimes days late. Until then the call returns `SymbolNotFound`.
- A weekday without a list counts as a holiday once a later day's list is out. If SEC publishes days out of order, a late day reads as empty until its own list appears.
- The list names no main document, so `edgar_url()` links the filing's full text file.

### Watch for new filings

`edgar::watch_filings(every)` checks SEC's feed of the newest filings at the interval you choose, one second or more. `next` waits until something new appears and returns it, oldest first. The first call returns the 100 newest entries already there.

```rust no_run
use finance_query::edgar;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    let mut watch = edgar::watch_filings(Duration::from_secs(5))?;
    for _ in 0..10 {
        let new = watch.next().await?;
        for filing in &new.filings {
            println!("{} {:?} {}", filing.form, filing.company_name, filing.edgar_url());
        }
        if new.may_have_missed {
            println!("Read today's full list tonight with edgar::filings_on");
        }
    }
    Ok(())
}
```

- `may_have_missed` is true when more filings arrived between two checks than the watch can read back, or when an entry could not be read. SEC's feed can also skip filings without a trace on a busy day, so use `filings_on` when you need every one.
- An error leaves the watch where it was. Call `next` again and it carries on from the last successful check.
- Checks share the request limit of every other EDGAR call.
- Nothing runs in the background. Dropping the watch stops it.

### Common form types

- 10-K: annual report with detailed company information
- 10-Q: quarterly report
- 8-K: current report for major events
- DEF 14A: proxy statement for shareholder meetings
- S-1: registration statement for IPOs
- 4: insider trading report

### Filing index

`edgar::filing_index(accession_number)` lists a filing's documents and their sizes. It reads the folder of the CIK in the accession number's first ten digits, which names whoever submitted the filing. A filing submitted by a filing agent is not served under the agent's CIK and returns `SymbolNotFound`. For those, call `edgar::filing_index_under(cik, accession_number)` with the CIK of a company the filing belongs to: the issuer or reporting owner of a Form 4, the manager of a 13F, the registrant of an 8-K or 10-K.

## Company facts (XBRL data)

Fetch structured XBRL financial data from SEC EDGAR. The response holds every extracted XBRL fact, organized by taxonomy (us-gaap, ifrs, dei), and can be several MB for major companies.

```rust no_run covers=finance_query::CompanyFacts
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    // Get CIK
    let cik = edgar::resolve_cik("AAPL").await?;

    // Fetch company facts
    let facts = edgar::company_facts(cik).await?;

    // Access financial data by taxonomy and concept
    if let Some(us_gaap) = facts.facts.get("us-gaap") {
        // Revenue data (FactsByTaxonomy is a tuple struct, access with .0)
        if let Some(revenue) = us_gaap.0.get("Revenues") {
            if let Some(label) = &revenue.label {
                println!("Revenue concept: {}", label);
            }
            if let Some(description) = &revenue.description {
                println!("Description: {}", description);
            }

            // Access data points by unit (e.g., USD)
            if let Some(usd_data) = revenue.units.get("USD") {
                for point in usd_data.iter().take(5) {
                    if let (Some(fy), Some(val)) = (point.fy, point.val) {
                        println!("FY {}: ${}", fy, val);
                    }
                }
            }
        }

        // Assets data
        if let Some(assets) = us_gaap.0.get("Assets")
            && let Some(usd_data) = assets.units.get("USD")
        {
            for point in usd_data.iter().take(5) {
                if let (Some(fy), Some(val)) = (point.fy, point.val) {
                    println!("FY {}: ${}", fy, val);
                }
            }
        }
    }
    Ok(())
}
```

<!-- soothfast:claim finance_query::de_edgar_facts.perfcnt.instructions < 19000000 -->
- Parsing a complete XBRL company-facts payload (several MB for a large filer)
  into `CompanyFacts` costs under 19 million CPU
  instructions. The call spends most of its time on network transfer and
  little on parsing.

### Available taxonomies

<!-- soothfast:bind finance_query::CompanyFacts -->

The `CompanyFacts` response maps taxonomy names to their extracted concepts:

- us-gaap: US Generally Accepted Accounting Principles (most common)
- ifrs: International Financial Reporting Standards
- dei: Document and Entity Information (metadata)

<!-- /soothfast:bind -->

### Common XBRL concepts

Income statement:
- `Revenues` / `RevenueFromContractWithCustomerExcludingAssessedTax`
- `NetIncomeLoss`
- `OperatingIncomeLoss`
- `GrossProfit`

Balance sheet:
- `Assets`
- `Liabilities`
- `StockholdersEquity`
- `Cash` / `CashAndCashEquivalentsAtCarryingValue`

Cash flow:
- `NetCashProvidedByUsedInOperatingActivities`
- `NetCashProvidedByUsedInInvestingActivities`
- `NetCashProvidedByUsedInFinancingActivities`

## Full-text search

Search SEC EDGAR filings by text content. `FilingSearchFilters` narrows the search by form type (`forms`), filing date range (`from` and `to`) and filer (`cik`), and pages it with `offset` and `limit`. EDGAR serves fixed pages of 100 hits: `limit` defaults to 100, a larger `limit` fetches one page per 100 hits, and a `limit` of 0 or above 10,000 is an `InvalidParameter` error. EDGAR serves only the first 10,000 hits, so an `offset` of 10,000 or more is also an `InvalidParameter` error, and `total` counts every match but stops at 10,000. A page that fails fails the whole search.

```rust no_run
use finance_query::{FilingSearchFilters, edgar};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    // Basic search, no filters
    let results = edgar::search(
        "artificial intelligence",
        &FilingSearchFilters::default(),
    ).await?;

    // Display results
    if let Some(total) = results.total {
        println!("Total hits: {}", total);
    }

    for hit in &results.hits {
        let form = hit.form.as_deref().unwrap_or("Unknown");
        let filed = hit.filed_date.map_or_else(|| "Unknown".to_string(), |d| d.to_string());
        println!("{} filed on {}", form, filed);

        if !hit.company_names.is_empty() {
            println!("  Companies: {:?}", hit.company_names);
        }
    }
    Ok(())
}
```

### Filtered search

```rust no_run
use finance_query::{FilingSearchFilters, edgar};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Search for 10-K filings filed during 2024
    let results = edgar::search(
        "machine learning",
        &FilingSearchFilters::default()
            .forms(["10-K"])
            .from("2024-01-01".parse()?)
            .to("2024-12-31".parse()?),
    ).await?;
    Ok(())
}
```

### Common form filters

```rust no_run
use finance_query::{FilingSearchFilters, edgar};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Annual reports
    edgar::search("query", &FilingSearchFilters::default().forms(["10-K"])).await?;

    // Quarterly reports
    edgar::search("query", &FilingSearchFilters::default().forms(["10-Q"])).await?;

    // Current events
    edgar::search("query", &FilingSearchFilters::default().forms(["8-K"])).await?;

    // Multiple form types
    edgar::search("query", &FilingSearchFilters::default().forms(["10-K", "10-Q", "8-K"])).await?;
    Ok(())
}
```

### Routed search (`Filings` handle)

The same EFTS index is reachable through the `FILINGS` capability, which returns
the same `FilingSearchHit` rows without the total. Each hit carries a direct
archive URL where one can be derived.

```rust,ignore
use finance_query::{FilingSearchFilters, Providers};

let providers = Providers::builder().build().await?;
let sec = providers.filings("AAPL");

// Scoped to AAPL: the handle's symbol is resolved to a CIK filter.
let hits = sec.search(
    "artificial intelligence",
    &FilingSearchFilters::default().forms(["10-K"]).from("2024-01-01".parse()?),
).await?;

// Across every filer.
let all = sec.search_all(
    "artificial intelligence",
    &FilingSearchFilters::default().forms(["10-K"]).limit(50),
).await?;

for hit in hits {
    println!("{:?} {:?} {:?}", hit.form, hit.filed_date, hit.url);
}
```

`limit` and `offset` work the same way on the routed search.

## Ownership (forms 3/4/5 and 13F-HR)

Both are parsed from the filed XML, so the data is primary-source, keyless and
typed.

```rust,ignore
use finance_query::Providers;

let providers = Providers::builder().build().await?;

// Insider transactions from the most recent 10 Form 3/4/5 filings.
for trade in providers.filings("AAPL").insider_trades(10).await? {
    println!(
        "{:?} {:?} {:?} shares @ {:?}",
        trade.insider_name, trade.transaction_code, trade.shares, trade.price_per_share
    );
}

// The latest 13F-HR information table filed by a listed manager.
for position in providers.filings("BRK-B").institutional_holdings().await? {
    println!("{:?} {:?}", position.issuer_name, position.shares);
}
```

Notes:

- `limit` on `insider_trades` caps how many *filings* are read, not how many
  transactions come back, since one Form 4 can report several lines. Each filing
  costs a document fetch, so keep it modest.
- Several people can report one transaction together, such as a fund and its
  manager. It comes back as one row, with all of them in `reporting_owners`; the
  `insider_*` and `is_*` fields describe the first.
- A Form 3 states initial holdings rather than transactions, so it contributes
  no rows; `edgar::initial_insider_holdings` reads those. A missing or unreadable filing is skipped; the call fails if every filing does, and on a rate block, rejected User-Agent or network error.
- `institutional_holdings` treats the handle's symbol as the *filer*, so it is
  only meaningful for listed institutional managers. An issuer that files no
  13F returns an error rather than an empty list.
- `value` on a holding is in dollars. Filings made before 2023-01-03 report
  thousands of dollars and are scaled up.

### What new insiders own

A new director, officer or 10% owner files a Form 3 listing what they already hold. `edgar::initial_insider_holdings(symbol, limit)` reads the newest `limit` of them. Someone who owns nothing is returned with no holdings.

```rust no_run
use finance_query::edgar;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;

    for statement in edgar::initial_insider_holdings("AAPL", 5).await? {
        for owner in &statement.reporting_owners {
            println!("{:?} {:?}", owner.name, owner.officer_title);
        }
        for holding in &statement.holdings {
            // Options report the shares they convert into.
            let shares = holding.shares.or(holding.underlying_shares);
            println!("  {:?} {:?} direct: {:?}", holding.security_title, shares, holding.is_direct);
        }
    }
    Ok(())
}
```

## Routed capabilities

Every provider set includes `Provider::Edgar`, and an unrouted `FILINGS` request tries it first. Routed, it serves:

| Capability | What EDGAR serves |
|------------|-------------------|
| `FILINGS` | Filings, filing sections, risk factors, full-text search, insider trades, institutional holdings, and fails to deliver with the `secftd` feature |
| `CORPORATE` | Press releases from 8-K `EX-99` exhibits, executive compensation, employee count |
| `DISCOVERY` | `listing_status(ListingStatus::Active)` from SEC's ticker files |

News, dividends and splits, symbol search and `listing_status(ListingStatus::Delisted)` return `NotSupported`, so dispatch moves on to the next routed provider.

## Limits

- Filing sections and risk factors come from `Item N` headings in the filing's HTML. When a number appears more than once, as in a table of contents, the heading followed by the most text is used. A filing with unusual headings can still yield missing or merged sections.
- Executive compensation is read from the proxy statement's Summary Compensation Table HTML, so columns a filer names unusually are left empty and a table the parser does not recognise is an error.

## Complete example

This example resolves a CIK, reads filing history and XBRL facts, and runs a full-text search:

```rust no_run
use finance_query::{FilingSearchFilters, edgar};

async fn analyze_company(ticker: &str) -> Result<(), Box<dyn std::error::Error>> {
    // Create EDGAR client
    edgar::init("user@example.com")?;

    // Step 1: Resolve ticker to CIK
    println!("Resolving {} to CIK...", ticker);
    let cik = edgar::resolve_cik(ticker).await?;
    println!("CIK: {}\n", cik);

    // Step 2: Get filing history
    println!("Fetching filing history...");
    let submissions = edgar::submissions(cik).await?;
    if let Some(name) = &submissions.name {
        println!("Company: {}", name);
    }
    if let Some(sic_description) = &submissions.sic_description {
        println!("Industry: {}", sic_description);
    }

    // Show recent 10-K and 10-Q filings
    if let Some(filings) = &submissions.filings {
        println!("\nRecent filings:");
        for filing in filings.recent.iter().take(10) {
            if filing.form == "10-K" || filing.form == "10-Q" {
                let date = filing.filing_date.map_or_else(|| "?".to_string(), |d| d.to_string());
                println!("  {} filed on {}", filing.form, date);
            }
        }
    }

    // Step 3: Get company facts (XBRL data)
    println!("\nFetching XBRL financial data...");
    let facts = edgar::company_facts(cik).await?;

    if let Some(us_gaap) = facts.facts.get("us-gaap") {
        // Show revenue trend (FactsByTaxonomy is a tuple struct, access with .0)
        if let Some(revenue) = us_gaap.0.get("Revenues")
            && let Some(usd) = revenue.units.get("USD")
        {
            println!("\nRevenue Trend:");
            for point in usd.iter().take(5) {
                if let (Some(fy), Some(val)) = (point.fy, point.val) {
                    println!("  FY {}: ${:>15}", fy, val);
                }
            }
        }

        // Show assets
        if let Some(assets) = us_gaap.0.get("Assets")
            && let Some(usd) = assets.units.get("USD")
        {
            println!("\nAssets:");
            for point in usd.iter().take(3) {
                if let (Some(fy), Some(val)) = (point.fy, point.val) {
                    println!("  FY {}: ${:>15}", fy, val);
                }
            }
        }
    }

    // Step 4: Search for AI mentions in recent filings
    println!("\nSearching for 'artificial intelligence' mentions...");
    let search_results = edgar::search(
        "artificial intelligence",
        &FilingSearchFilters::default().forms(["10-K", "10-Q"]).from("2024-01-01".parse()?),
    ).await?;

    if let Some(count) = search_results.total {
        println!("Found {} mentions", count);
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    analyze_company("AAPL").await
}
```

## Best practices

!!! tip "EDGAR API usage"
    - The client handles the 10 req/sec limit, but avoid making thousands of requests in quick succession.
    - Company facts can be several MB. Consider streaming or processing incrementally for large datasets.
    - When searching, use form type filters to reduce result size and improve relevance.
    - Not all companies have complete XBRL data, so check for `None` values.

## Next steps

- [Ticker API](../ticker.md): Yahoo Finance data for real-time quotes and charts
- [Finance module](../finance.md): market-wide data (screeners, trending, news)
- [Configuration](../configuration.md): network and timeout settings
