# Alpha Vantage

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: Provider::AlphaVantage](https://docs.rs/finance-query/latest/finance_query/providers/enum.Provider.html#variant.AlphaVantage)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["alphavantage"] }
    ```

Alpha Vantage serves quotes, daily and intraday charts, fundamentals, news, options, forex, crypto, commodities and US economic indicators. The free tier allows 25 requests per day.

## Setup

Set the API key via environment variable:

```bash
export ALPHAVANTAGE_API_KEY="your-alphavantage-key"
```

The provider reads the key when `Providers::builder().build()` runs. To take the key from application configuration instead, call `alphavantage::init` (or `alphavantage::init_with` for a custom request timeout) before building:

```rust no_run feature=alphavantage
use finance_query::alphavantage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    alphavantage::init("your-alphavantage-key")?;
    Ok(())
}
```

The key is process-wide. Calling `init` again, before or after `build()`, succeeds when the key and timeout match the ones in use, and returns `InvalidParameter` when they differ. A key set with `Providers::builder().api_key(Provider::AlphaVantage, key)` applies to that `Providers` instance only.

## Usage

```rust no_run feature=alphavantage
use finance_query::format::Raw;
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::AlphaVantage, Provider::Yahoo])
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

| Data type | Support | Notes |
|-----------|---------|-------|
| Quote | ✓ | `GLOBAL_QUOTE`; batches use `REALTIME_BULK_QUOTES`, a premium endpoint |
| Chart | ✓ | Intervals 1m, 5m, 15m, 30m, 1h, 1d, 1wk and 1mo |
| Fundamentals | ✓ | Statements, company profile, ETF profile, earnings surprises |
| Corporate | ✓ | News, dividends and splits, earnings call transcripts |
| Options | ✓ | The latest session's chain from `HISTORICAL_OPTIONS` |
| Market | ✓ | Top gainers, losers and most active only |
| Discovery | ✓ | Symbol search, listing status, exchanges |
| Calendar | ✓ | Market open and closed status only |
| Indices | ✗ | |
| Commodities | ✓ | |
| Forex | ✓ | |
| Crypto | ✓ | `DIGITAL_CURRENCY_DAILY`; `volume_24h` is `None` because the series reports volume only in the base asset |
| Futures | ✗ | |
| Economic | ✓ | |
| Filings | ✓ | Insider transactions only; filings fall through to EDGAR |

Other chart intervals return `NotSupported`, so dispatch moves on to the next routed provider. A chart is trimmed to its range counted back from the newest bar, except that intraday and daily `1d` and `5d` keep the last one or five US/Eastern trading dates and `ytd` starts on January 1 of the current US/Eastern date, and ranges longer than 100 bars request the full series, which Alpha Vantage serves only to premium keys and otherwise answers with `NotEntitled`. Intraday charts cover the trailing 30 days, and an explicit window older than that must lie in one US/Eastern month; other intraday requests return `NotSupported`. Intraday bars are US/Eastern wall-clock times converted to UTC timestamps; daily, weekly and monthly bars are stamped at midnight US/Eastern.

Chart bars keep Alpha Vantage's as-traded `close` at every interval, so a stock split shows as a price gap in risk metrics, indicators and backtests, which read `close`. Weekly and monthly bars come from `TIME_SERIES_WEEKLY_ADJUSTED` and `TIME_SERIES_MONTHLY_ADJUSTED` and carry the adjusted close in `adj_close`. Daily bars come from `TIME_SERIES_DAILY` and leave `adj_close` as `None`, because `TIME_SERIES_DAILY_ADJUSTED` is a premium endpoint. Route `Capability::CHART` to Yahoo first when split-adjusted daily prices matter.

`Ticker::options(Some(date))` returns the contracts of the latest session that expire on `date`, `Ticker::options(None)` the nearest expiration, and `expiration_dates` lists every expiration in that session. A `date` the session does not list returns `NotSupported`, so dispatch moves on to the next routed provider.

## Errors

| Response | Error |
|----------|-------|
| Daily request quota used up | `RateLimited` with a 24 hour retry hint |
| Premium endpoint or parameter value on a free key | `NotEntitled` |
| Requests sent too quickly | `RateLimited` with a 60 second retry hint |
| Unknown symbol (empty `Global Quote`) | `SymbolNotFound` |
| Unknown symbol or pair on a chart, exchange rate, crypto or commodity quote (`Error Message`) | `SymbolNotFound` |
| Invalid or missing API key reported in `Error Message` | `AuthenticationFailed` |

A `RetryPolicy` waits on a hint only up to its `max_retry_after` (5 minutes by default), so an exhausted quota falls through to the next routed provider at once.

## ETF profile and discovery

The ETF profile routes through `Capability::FUNDAMENTALS`; symbol search and
the listing universe route through `Capability::DISCOVERY`.

<!-- soothfast:bind finance_query::EtfProfile -->
`Ticker::etf_profile()` returns an `EtfProfile`: the fund's name, asset type, net assets, expense ratio, turnover, dividend yield and inception date, plus `holdings`, `sector_weightings` and `country_weightings` lists.
<!-- /soothfast:bind -->

```rust,ignore
use finance_query::{Capability, Provider, Providers};

let providers = Providers::builder()
    .route(Capability::FUNDAMENTALS, [Provider::AlphaVantage, Provider::Yahoo])
    .route(Capability::DISCOVERY, [Provider::AlphaVantage])
    .build()
    .await?;

// Fund profile plus portfolio holdings, heaviest first.
let etf = providers.ticker("QQQ").build().await?.etf_profile().await?;
for h in etf.holdings.iter().take(10) {
    println!("{:?} {:?}", h.symbol, h.weight);
}

let disco = providers.discovery();
let hits = disco.search("tesco", 10).await?;
let listed = disco.listing_status(ListingStatus::Active).await?; // every active listing
let delisted = disco.listing_status(ListingStatus::Delisted).await?;
```

| Method | Returns | Alpha Vantage function |
|--------|---------|------------------------|
| `Ticker::etf_profile()` | `EtfProfile` | `ETF_PROFILE` |
| `Discovery::search(query, limit)` | `Vec<SymbolMatch>` | `SYMBOL_SEARCH` |
| `Discovery::listing_status(status)` | `Vec<SymbolMatch>` | `LISTING_STATUS` |
| `Discovery::exchanges()` | `Vec<ExchangeInfo>` | `LISTING_STATUS` (derived) |

`search` leaves `exchange` unset: Alpha Vantage reports a region, such as
`United Kingdom`, rather than a listing venue.

`listing_status` is an unfiltered dump of the whole universe, thousands of
rows in one response, so prefer `search` when you have a query. Alpha Vantage
has no exchange endpoint, so `exchanges()` derives the distinct venue list from
that same CSV and can only populate `name`.

## Calendars

The earnings and IPO calendars are market-wide and are called directly on the
`alphavantage` module. `earnings_calendar` looks ahead by an `EarningsHorizon`
of three, six or twelve months.

```rust no_run feature=alphavantage
use finance_query::alphavantage::{self, EarningsHorizon};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let earnings = alphavantage::earnings_calendar(EarningsHorizon::SixMonths).await?;
    let ipos = alphavantage::ipo_calendar().await?;
    println!("{} earnings reports, {} IPOs", earnings.len(), ipos.len());
    Ok(())
}
```

| Function | Returns | Alpha Vantage function |
|----------|---------|------------------------|
| `earnings_calendar(horizon)` | `Vec<EarningsCalendarEntry>` | `EARNINGS_CALENDAR` |
| `ipo_calendar()` | `Vec<IpoCalendarEntry>` | `IPO_CALENDAR` |

An IPO whose price range is not yet set has `price_range` of `None`.

## See also

- [Multi-provider architecture](index.md): provider configuration and strategies
- [Ticker API](../ticker.md): single-symbol data access
