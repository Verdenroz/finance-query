# US Treasury FiscalData

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["fiscaldata"] }
    ```

[FiscalData](https://fiscaldata.treasury.gov/) is the US Treasury's own publishing platform for federal debt, interest rates, and the Daily Treasury Statement. It is keyless: there is no registration, API key or environment variable.

FRED mirrors part of this data with a lag and needs a key; FiscalData is the primary source.

## Setup

```rust no_run feature=fiscaldata
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::FiscalData])
        .build()
        .await?;

    let debt = providers.economic("DEBT_TO_PENNY").series().await?;
    println!("{}", debt.title.unwrap_or_default());  // "Total Public Debt Outstanding"

    if let Some(latest) = debt.observations.last() {
        println!("{}: {:?}", latest.date, latest.value);
    }
    Ok(())
}
```

## Curated series

FiscalData organises its data as ~50 datasets with dozens of columns each, so the adapter names the common single-value series directly:

| Series id | Dataset | Column | Units | Frequency |
|-----------|---------|--------|-------|-----------|
| `DEBT_TO_PENNY` | `v2/accounting/od/debt_to_penny` | `tot_pub_debt_out_amt` | US Dollars | Daily |
| `DEBT_HELD_BY_PUBLIC` | `v2/accounting/od/debt_to_penny` | `debt_held_public_amt` | US Dollars | Daily |
| `INTRAGOVERNMENTAL_HOLDINGS` | `v2/accounting/od/debt_to_penny` | `intragov_hold_amt` | US Dollars | Daily |
| `AVG_INTEREST_RATE` | `v2/accounting/od/avg_interest_rates` | `avg_interest_rate_amt` | Percent | Monthly |
| `AVG_INTEREST_RATE_MARKETABLE` | `v2/accounting/od/avg_interest_rates` | `avg_interest_rate_amt` | Percent | Monthly |
| `OPERATING_CASH_BALANCE` | `v1/accounting/dts/operating_cash_balance` | `open_today_bal` | Millions of US Dollars | Daily |

Series ids are matched case-insensitively.

The two `AVG_INTEREST_RATE*` entries read the same column with different row filters (`Total Interest-bearing Debt` and `Total Marketable` respectively), because that dataset stacks one series per security type.

!!! warning "Units differ per dataset"
    FiscalData's own metadata reports only `CURRENCY` / `PERCENTAGE`, which cannot distinguish dollars from millions of dollars. The curated table above states the real unit; Daily Treasury Statement figures (`OPERATING_CASH_BALANCE`) are in millions. `OPERATING_CASH_BALANCE` is the Treasury General Account closing balance of each day and starts on 2022-04-18, when the statement began reporting that row; earlier statements report a Federal Reserve Account balance instead.

## Any other dataset

Anything outside the curated list is reachable with the passthrough form `"<dataset path>:<value column>"`:

```rust no_run feature=fiscaldata
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::FiscalData])
        .build()
        .await?;

    let series = providers
        .economic("v2/accounting/od/debt_to_penny:debt_held_public_amt")
        .series()
        .await?;
    Ok(())
}
```

Dataset paths and column names come from the [FiscalData dataset catalogue](https://fiscaldata.treasury.gov/datasets/). Passthrough series report `units` from the column's declared type and leave `frequency` as `None`, since the adapter does not guess it.

Passing anything that is neither a curated id nor a `dataset:column` pair returns `FinanceError::InvalidParameter` listing the curated catalogue. A passthrough of a dataset that stacks several series per date (more than one row per `record_date`, as in `avg_interest_rates`) also returns `FinanceError::InvalidParameter`, since one column does not pick out a single series.

## Treasury auctions

Auction records and the forward schedule come from [TreasuryDirect](https://www.treasurydirect.gov/), under the same provider and feature. They hang off the [`EconomicCatalog`](../economic.md) handle rather than a series id, since neither is a single value per date.

```rust no_run feature=fiscaldata
use finance_query::{Capability, Provider, Providers, TreasuryAuctionQuery, TreasurySecurityType};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::FiscalData])
        .build()
        .await?;

    let query = TreasuryAuctionQuery::new()
        .security_types([TreasurySecurityType::Note])
        .from("2025-01-01".parse()?)
        .to("2025-03-31".parse()?)
        .limit(50);

    for auction in providers.economic_catalog().treasury_auctions(&query).await? {
        println!(
            "{} {} {}: bid-to-cover {:?}, high yield {:?}",
            auction.auction_date,
            auction.security_term,
            auction.cusip,
            auction.bid_to_cover_ratio,
            auction.high_yield,
        );
    }
    Ok(())
}
```

```rust no_run feature=fiscaldata
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::ECONOMIC, [Provider::FiscalData])
        .build()
        .await?;

    for auction in providers.economic_catalog().upcoming_auctions().await? {
        println!(
            "{}: {} {} (announced {})",
            auction.auction_date,
            auction.security_term,
            auction.security_type,
            auction.announcement_date,
        );
    }
    Ok(())
}
```

Auctions come back newest first; the schedule comes back soonest first.

Every filter on `TreasuryAuctionQuery` is optional, and `limit` caps how many auctions are fetched from Treasury (default 100, maximum 1,000). `from` and `to` bound the auction date, inclusive. `security_term` is rejected with `FinanceError::InvalidParameter` if it carries a `,`, which TreasuryDirect cannot take. `security_types` takes any number of `TreasurySecurityType` values; an `Unknown` one is rejected the same way. `Bill`, `Note` and `Bond` exclude cash management bills, TIPS and FRNs, which have their own classes.

!!! warning "Result fields are empty until an auction settles"
    TreasuryDirect lists an auction from the moment it is announced, so the most recent rows have terms (`offering_amount`, `maturity_date`) but no results yet. Bills price off `high_discount_rate` and `high_investment_rate` and leave `high_yield` unset; notes and bonds do the reverse.

`upcoming_auctions()` returns every auction on TreasuryDirect's upcoming list dated today or later in US Eastern time. `cusip` is empty and `offering_amount` is `None` until Treasury announces them.

## Response shape

<!-- soothfast:bind finance_query::EconomicSeries -->
Results come back as the provider-neutral [`EconomicSeries`](../economic.md):

| Field | Value from FiscalData |
|-------|----------------------|
| `series_id` | The string you passed in |
| `title` | The column's human label from the response metadata |
| `units` | From the curated table, or the column type for passthrough series |
| `frequency` | From the curated table; `None` for passthrough series |
| `observations` | Chronological (oldest first), keyed by `record_date` |
<!-- /soothfast:bind -->

FiscalData encodes every column as a string, including numbers, and marks a missing figure with the literal string `"null"`. Both are normalised, so `value` is a real `Option<f64>`.

## Pagination

Series are fetched newest first at the API's maximum page size (10,000 rows) and pagination is followed automatically, capped at 5 pages. A dataset larger than that keeps its newest 50,000 rows, drops the oldest, and logs a warning.

Auction queries ask TreasuryDirect for pages of `limit` rows (at least 100), one search per security type, and read further pages only while a filter leaves fewer than `limit` matches.

## Rate limits

Neither service publishes a documented quota. The client paces itself at 5 requests/second, and a `429` surfaces as [`FinanceError::RateLimited`](../error-handling.md).

## Next steps

- [FRED](fred.md): 800k+ US macro series, including Treasury yield curves
- [World Bank](worldbank.md): keyless global macro indicators
- [Providers overview](index.md): routing and fallback
