# Filings API reference

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: Filings](https://docs.rs/finance-query/latest/finance_query/struct.Filings.html)

The `Filings` domain handle fetches SEC filings for a given symbol. It is backed by [EDGAR](providers/edgar.md), which needs no API key, with an optional Massive fallback, and is always available with no feature gate.

## Getting a handle

Create a `Filings` handle from a [`Providers`](getting-started.md) instance and call `.get()` to fetch the filing data:

```rust no_run covers=finance_query::ProviderFiling
use finance_query::{Providers, edgar};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // EDGAR is keyless but SEC requires a contact email in the User-Agent.
    // Initialise it once per process (or set the EDGAR_EMAIL env var).
    edgar::init("you@example.com")?;

    let providers = Providers::builder().build().await?;
    let filings = providers.filings("AAPL");
    let result = filings.get().await?;

    for f in result.filings.iter().take(5) {
        println!(
            "{} {}: {}",
            f.filing_date.map_or_else(|| "?".to_string(), |d| d.to_string()),
            f.filing_type.as_deref().unwrap_or("?"),
            f.filing_url.as_deref().unwrap_or("-")
        );
    }
    Ok(())
}
```

<!-- soothfast:claim finance_query::de_edgar_submissions.perfcnt.instructions < 7000000 -->
- Parsing a company's full submissions index (`edgar::submissions` into
  `EdgarSubmissions`, roughly a thousand filings) costs under 7 million
  CPU instructions.

!!! note "EDGAR requires a contact email"
    EDGAR needs no API key, but SEC's fair-access policy requires a contact email
    in the request `User-Agent`. Call `edgar::init("you@example.com")` once before
    fetching, or set the `EDGAR_EMAIL` environment variable.

<!-- soothfast:bind finance_query::ProviderFilings -->
The returned [`ProviderFilings`](https://docs.rs/finance-query/latest/finance_query/models/filings/struct.ProviderFilings.html) value contains the ticker symbol (`symbol`) and a list of individual filing entries (`filings`).
<!-- /soothfast:bind -->

Each entry is a `ProviderFiling`:

<!-- soothfast:bind finance_query::ProviderFiling -->

| Field | Type | Description |
|-------|------|-------------|
| `accession_number` | `Option<String>` | SEC accession number (unique filing ID) |
| `filing_date` | `Option<NaiveDate>` | Filing date |
| `filing_type` | `Option<String>` | Filing type (e.g., `"10-K"`, `"10-Q"`, `"8-K"`) |
| `filing_url` | `Option<String>` | URL to the filing document |
| `company_name` | `Option<String>` | Company name at time of filing |
| `cik` | `Option<u64>` | SEC Central Index Key |

<!-- /soothfast:bind -->

## Congressional trades

Call `.congressional_trades()` to fetch legislator stock-trade disclosures naming this symbol, filed under the STOCK Act as Periodic Transaction Reports (PTRs):

```rust no_run feature=housetrades,senatetrades covers=finance_query::CongressionalTrade
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::FILINGS, [Provider::CongressTrades, Provider::Edgar])
        .build()
        .await?;

    let filings = providers.filings("AAPL");
    for trade in filings.congressional_trades().await? {
        println!(
            "{} {}: {} {} on {}",
            trade.office.as_deref().unwrap_or("?"),
            trade.last_name.as_deref().unwrap_or("?"),
            trade.trade_type.map_or("?", |t| t.as_str()),
            trade.amount.as_deref().unwrap_or("?"),
            trade.transaction_date.map_or_else(|| "?".to_string(), |d| d.to_string())
        );
    }
    Ok(())
}
```

Two keyless sources feed this: the [House Clerk](providers/housetrades.md) (`housetrades` feature) and the [Senate eFD system](providers/senatetrades.md) (`senatetrades` feature), merged by `Provider::CongressTrades` when both are compiled in. Each result row's `chamber` field says which chamber it came from, `Chamber::House` or `Chamber::Senate`. If either source fails (a network error, or Akamai bot protection blocking the Senate request; see the Senate PTR page for why that happens), the merge drops that source's rows and returns the other's, even when the other had none, and the call still succeeds. The call returns an error only when both sources fail (or when the single compiled source fails, if just one is enabled).

<!-- soothfast:bind finance_query::CongressionalTrade -->

| Field | Type | Description |
|-------|------|-------------|
| `symbol` | `Option<String>` | Ticker symbol traded |
| `first_name` | `Option<String>` | Legislator's first name |
| `last_name` | `Option<String>` | Legislator's last name |
| `office` | `Option<String>` | Office text as the source reports it: `"House"` or `"Senate"` from the disclosure sites, the filer's office from FMP |
| `chamber` | `Option<Chamber>` | `House` or `Senate`, when the source says |
| `district` | `Option<String>` | District, for House members; always `None` for Senate rows |
| `trade_type` | `Option<TradeType>` | Transaction type (e.g. `Purchase`, `Sale`) |
| `amount` | `Option<String>` | Reported transaction amount range (e.g. `"$1,001 - $15,000"`) |
| `amount_low` | `Option<f64>` | Lower bound of `amount` in dollars |
| `amount_high` | `Option<f64>` | Upper bound of `amount` in dollars; `None` for an open range such as `"Over $50,000,000"` |
| `asset_description` | `Option<String>` | Description of the asset traded |
| `transaction_date` | `Option<NaiveDate>` | Date the transaction occurred |
| `disclosure_date` | `Option<NaiveDate>` | Date the transaction was publicly disclosed |
| `link` | `Option<String>` | Link to the source disclosure filing |

<!-- /soothfast:bind -->

## Filing sections

Call `.sections(accession_number, form)` to fetch the sectioned text of one filing (10-K, 10-Q or 8-K), split into `FilingSection`s by item heading:

```rust no_run covers=finance_query::FilingSection
use finance_query::{FilingSectionForm, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder().build().await?;
    let filings = providers.filings("AAPL");

    let submissions = filings.get().await?;
    let latest_10k = submissions
        .filings
        .iter()
        .find(|f| f.filing_type.as_deref() == Some("10-K"))
        .and_then(|f| f.accession_number.as_deref())
        .unwrap_or_default();

    for section in filings.sections(latest_10k, FilingSectionForm::TenK).await? {
        println!(
            "{}: {} chars",
            section.section.as_deref().unwrap_or("?"),
            section.content.as_deref().unwrap_or("").len()
        );
    }
    Ok(())
}
```

Keyless EDGAR (best-effort heading detection over the filing's own HTML; see the recall caveat under [risk factors](#risk-factors)) or Massive serves this, whichever the `FILINGS` route resolves to first. The default route already puts EDGAR first, so no explicit `.route()` call is required. EDGAR reads the filing from the folder of the CIK in the accession number. A filing submitted by a filing agent is not served there, so EDGAR then reads it from the folder of the handle's symbol; if neither folder has it, the call returns the first `SymbolNotFound`.

Both parts of a 10-Q start again at Item 1, so its section keys name the part: `part_1_item_2` is the management discussion and `part_2_item_1a` the risk factors. An item found under no part heading is keyed `item_<n>`. Only EDGAR serves 10-Q sections (`FilingSectionForm::TenQ`).

EDGAR sections follow the item headings in the report itself. An item without one is left out, and a filer that lists its items only as page numbers, as Intel does, yields no sections. An item that points at another part of the report comes back as that short pointer.

Massive returns its parsed 10-K sections (such as `risk_factors`, `business` and `mda`) or an 8-K's Items text as a single `items` section. Massive indexes this text by issuer rather than accession number, so Massive searches the handle's symbol first and then the CIK in the accession number, which covers filings submitted by a filing agent as long as the handle names the issuer.

<!-- soothfast:bind finance_query::FilingSection -->

| Field | Type | Description |
|-------|------|-------------|
| `section` | `Option<String>` | Section key: `"risk_factors"` and `"mdna"` for 10-K Items 1A and 7, `item_<n>` for other 10-K items, `part_<p>_item_<n>` for 10-Q items and `item_<n>_<nn>` for 8-K items from EDGAR, Massive's own names otherwise |
| `content` | `Option<String>` | Section text content |

<!-- /soothfast:bind -->

## Risk factors

Call `.risk_factors()` for this symbol's risk factors, extracted from its most recent 10-K:

```rust no_run covers=finance_query::RiskFactor
use finance_query::Providers;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder().build().await?;
    let filings = providers.filings("AAPL");

    for factor in filings.risk_factors().await?.iter().take(5) {
        println!("{}", factor.title.as_deref().unwrap_or("?"));
    }
    Ok(())
}
```

<!-- soothfast:bind finance_query::RiskFactor -->

| Field | Type | Description |
|-------|------|-------------|
| `title` | `Option<String>` | Risk factor title |
| `text` | `Option<String>` | Risk factor text |
| `category` | `Option<String>` | Risk category |
| `filing_date` | `Option<NaiveDate>` | Date of the filing the factor was extracted from |

<!-- /soothfast:bind -->

Massive classifies each factor with its own risk taxonomy: `category` is the broadest category, `title` the most specific one, and `text` the supporting quote from the filing.

!!! note "Recall caveat"
    EDGAR's section and risk-factor extraction is heuristic: it detects `Item N` headings in the filing's raw HTML, with no structured index to rely on, so malformed or unusually formatted filings can yield partial or empty results. Those filings return best-effort output and no error. A symbol with no 10-K on EDGAR is a `SymbolNotFound` error.

## Fails to deliver

Call `.fails_to_deliver()` for this symbol's SEC fails-to-deliver history, the settlement-date record of shares that a broker-dealer failed to deliver on time:

```rust no_run feature=secftd covers=finance_query::FailToDeliver
use finance_query::{Providers, edgar};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("you@example.com")?;

    let providers = Providers::builder().build().await?;
    let filings = providers.filings("AAPL");

    for row in filings.fails_to_deliver().await? {
        println!(
            "{}: {:?} shares of {:?}",
            row.date.map_or_else(|| "?".to_string(), |d| d.to_string()),
            row.quantity,
            row.description
        );
    }
    Ok(())
}
```

Keyless EDGAR (`secftd` feature) serves this, and the default `FILINGS` route already puts EDGAR ahead of Yahoo, so no explicit `.route()` call is required once `secftd` is compiled in. FMP also serves this operation for callers who route `Capability::FILINGS` to it.

<!-- soothfast:bind finance_query::FailToDeliver -->

| Field | Type | Description |
|-------|------|-------------|
| `symbol` | `Option<String>` | Ticker symbol |
| `date` | `Option<NaiveDate>` | Settlement date |
| `quantity` | `Option<f64>` | Number of shares that failed to deliver |
| `price` | `Option<f64>` | Closing price on the settlement date |
| `name` | `Option<String>` | Security name, when the provider reports one apart from `description` (SEC data has none) |
| `description` | `Option<String>` | Security description as reported (SEC data gives issuer and class, e.g. `APPLE INC;COM NPV`) |

<!-- /soothfast:bind -->

## See also

- [EDGAR Provider Reference](providers/edgar.md): low-level EDGAR API (CIK resolution, submissions, XBRL company facts, full-text search)
- [House PTR](providers/housetrades.md): House-side congressional trades source
- [Senate PTR](providers/senatetrades.md): Senate-side congressional trades source
- [Getting started](getting-started.md): building a `Providers` instance
