# Nasdaq (market calendars)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["nasdaq"] }
    ```

This adapter serves the earnings, IPO, dividend and split calendars of `Capability::CALENDAR` keylessly from `api.nasdaq.com`'s public calendar endpoints, the same undocumented API several third-party calendar wrappers rely on. FMP, Massive, and Alpha Vantage also serve those four, but each needs a key.

## Setup

```rust no_run feature=nasdaq
use finance_query::{Capability, CalendarDetail, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::CALENDAR, [Provider::Nasdaq])
        .build()
        .await?;

    let day: chrono::NaiveDate = "2026-08-24".parse()?;
    let calendar = providers.calendar();
    for entry in calendar.earnings(day, day).await? {
        if let CalendarDetail::Earnings { eps_estimated, time, .. } = entry.detail {
            println!(
                "{}: est. EPS {:?} ({})",
                entry.symbol.as_deref().unwrap_or("?"),
                eps_estimated,
                time.map_or("?", |t| t.as_str())
            );
        }
    }
    Ok(())
}
```

!!! note "Nasdaq serves four calendar kinds only"
    `earnings`, `ipos`, `dividends`, and `splits` are covered. `economic`,
    `holidays`, and `market_status` are `NotSupported` here. Route
    `CALENDAR` to [FRED](fred.md) for economic releases, or rely on the
    always-on local holiday provider and Yahoo for the other two (see
    [Calendar Providers](index.md)).

## Date-range fan-out

Nasdaq's calendar endpoints take no date-range parameter: each of `earnings`, `dividends`, and `splits` is queried one calendar day at a time, and `ipos` one calendar month at a time. A `[from, to]` request fans out into one HTTP call per day (or month) in range internally, so:

- `earnings`/`dividends`/`splits` reject ranges over 92 days with `InvalidParameter`, to keep a broad request from silently issuing hundreds of calls.
- `ipos` rejects ranges over 13 months for the same reason.
- A day (or month) that fails to fetch is dropped from the result rather than failing the whole range. When every day (or month) fails, the first error is returned. A response whose body reports an `rCode` other than 200 counts as a failure and carries Nasdaq's message.

## Field mapping notes

<!-- soothfast:bind finance_query::MarketCalendarEntry -->
Each result is a `MarketCalendarEntry`: an optional `symbol`, `date` (`NaiveDate`) and `time` (epoch seconds, `None` for every Nasdaq entry), plus a `detail` variant (`Earnings`, `Ipo`, `Dividend` or `Split`) that holds the kind-specific fields.
<!-- /soothfast:bind -->

- Earnings: `time` maps Nasdaq's `time-pre-market`/`time-after-hours` classes to `EarningsTime::BeforeOpen`/`AfterClose` (`"bmo"`/`"amc"` in JSON); `time-not-supplied` comes back `None` and any other class `EarningsTime::Unknown`. `revenue`/`revenue_estimated` are always `None`, because Nasdaq's earnings calendar carries no revenue figures. `company`, `estimate_count` and `market_cap` come from the row's `name`, `noOfEsts` and `marketCap`. Which other fields are filled depends on the day: past days carry `eps` and `surprise_percent` (from `surprise`), while upcoming days carry `previous_eps` and `previous_report_date` (from `lastYearEPS` and `lastYearRptDt`, the same quarter a year earlier) instead. Amounts in parentheses, such as `($0.12)`, are negative.
- Dividends/Splits: dates arrive as `M/D/YYYY` and are parsed into `NaiveDate`. Split ratios arrive as `"4 : 1"` and are parsed into separate `numerator`/`denominator` values.
- IPOs: each row is tagged with the deal-status section it came from in `actions`, an `IpoDealStatus` (`Priced`, `Expected`, `Filed` or `Withdrawn`). `date` prefers `priced_date`, falling back through `expected_price_date`, `withdraw_date`, and `filed_date` in that order, using whichever the row carries. `market_cap` is always `None`; Nasdaq's IPO calendar doesn't report it.

## Bot detection

`api.nasdaq.com` drops any request whose `User-Agent` doesn't look like a browser. Even a self-identifying agent gets the connection reset (confirmed against the live API), so this adapter sends a plain browser-shaped `User-Agent` in place of the crate's usual self-identifying one.

## Rate limits

Nasdaq documents no formal quota for these endpoints. The client self-paces at 2 requests/second, conservative given that a single range request can already fan out into dozens of calls.

## Next steps

- [Market Calendars](index.md): `Providers::calendar()` and `Capability::CALENDAR` routing
- [FRED](fred.md): keyed economic-calendar alternative
- [Providers overview](index.md): routing and fallback
