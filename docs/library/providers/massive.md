# Massive

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: Provider::Massive](https://docs.rs/finance-query/latest/finance_query/providers/enum.Provider.html#variant.Massive)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["massive"] }
    ```

Massive (formerly Polygon.io) provides real-time and historical market data for stocks, options, forex, crypto, indices, and futures.

## Setup

Set the API key via environment variable:

```bash
export MASSIVE_API_KEY="your-massive-api-key"
```

`POLYGON_API_KEY`, the name from before the rename, is read when `MASSIVE_API_KEY` is unset. The `polygon` feature and the `"polygon"` provider id are accepted as aliases of `massive`.

No init call is needed: the provider reads the key when `Providers::builder().build()` runs.

A stream reads the key set with `.api_key(Provider::Massive, key)` when it is built inside `providers.scope(...)`, for example `providers.scope(TradeStream::subscribe(["AAPL"]))`; otherwise it uses the process-wide key.

## Usage

```rust no_run feature=massive
use finance_query::format::Raw;
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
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
| Quote | ✓ | Quotes, batch quotes and cross-market snapshots (`Snapshot::get`) |
| Chart | ✓ | Charts, minute and daily stock bars, grouped daily bars for stocks, crypto and forex |
| Fundamentals | ✓ | Financial statements, short interest, short volume, share float |
| Corporate | ✓ | News, dividends and splits, similar symbols, symbol sentiment from news insights |
| Options | ✓ | |
| Market | ✗ | |
| Discovery | ✓ | Symbol search and details, exchanges, dated listings and details, ticker changes, stock types |
| Indices | ✓ | Index quotes only |
| Commodities | ✗ | |
| Forex | ✓ | Quotes only |
| Crypto | ✓ | Quotes only |
| Futures | ✓ | Quotes only |
| Economic | ✓ | Series `inflation`, `inflation_expectations`, `labor_market` and `treasury_yields` |
| Filings | ✓ | Filings, filing sections and risk factors |
| Calendar | ✓ | Market holidays only |

## Limits

The client paces each API key at 5 requests per second. Paid Massive plans do not meter requests for the asset classes they cover. The free Basic plan allows [5 requests per minute per asset class](https://massive.com/knowledge-base/article/what-is-the-request-limit-for-massives-restful-apis), and requests past that fail with `FinanceError::RateLimited`. With a free key, set the budget on the builder with `.api_key(Provider::Massive, key)` and `.requests_per_minute(Provider::Massive, 5)`; see [Configuration](../configuration.md).

Charts and corporate events read one page per request and do not follow Massive's continuation links:

| Data | Rows per request |
|------|------------------|
| Chart (`chart`, `chart_range`) | 50,000 base aggregates, so 50,000 minute bars for a minute interval |
| Dividends | 1,000 |
| Splits | 1,000 |

A chart window holding more bars than the limit returns its earliest bars and reports no `range`. Chart bars are split-adjusted, and dividend amounts are divided by every split executed after their ex-date to match, so they can be credited against the bars in a backtest. For complete minute or daily history, use `stock_bars_page` below, which pages.

An options chain follows every page, 250 contracts per request, so `expiration_dates` lists every expiration. A chain longer than 10,000 contracts is an error. On the free plan's 5 requests per minute, a large chain such as AAPL's without a `date` can take several minutes or fail with `FinanceError::RateLimited`; pass an expiration date to read one page or a few.

## Historical stock downloads

These operations are library-only; the REST, GraphQL and MCP servers do not expose them.

`discovery().stock_listings_page(&request, cursor)` returns one page of the stock directory as of a date, for `ListingStatus::Active` or `ListingStatus::Delisted` stocks. Rows keep the CIK, composite FIGI, share-class FIGI and listing dates when Massive supplies them, along with Massive's reported status, locale and type. `details_at(symbol, date)` returns dated ticker details, and `stock_types("us")` lists Massive's stock-type codes. `ticker_changes(id)` lists every ticker a security has traded under, oldest first; pass a composite FIGI to follow it through renames (FB from 2012-05-18, then META from 2022-06-09). Bars are filed under the ticker in use at the time, so a download before a rename needs the old ticker.

<!-- soothfast:bind finance_query::StockBar -->
`market().stock_bars_page(&request, cursor)` returns one page of minute or daily bars. `StockBarsRequest::new` takes an explicit `PriceAdjustment`. Bars keep fractional volume and optional transaction counts. Minute bars include pre-market and after-hours trading. How far back they go depends on the plan; older requests fail with `FinanceError::NotEntitled` rather than `AuthenticationFailed`.
<!-- /soothfast:bind -->

Store each page's items and its `next` cursor together, then pass the cursor back with the same request to continue. Cursors serialize with serde, so a download can resume after a restart, but a cursor cannot switch provider or change the request. An empty page with a `next` cursor is not the end. Pages are not cached; the application bounds concurrency, retries and storage. Massive's request id, query count, reported ticker and adjustment flag are in `page.metadata`.

```rust no_run feature=massive
use finance_query::{
    Capability, Interval, ListingStatus, PageCursor, PriceAdjustment, Provider, Providers,
    StockBarsRequest, StockListingRequest,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .providers([Provider::Massive])
        .route(Capability::DISCOVERY, [Provider::Massive])
        .route(Capability::CHART, [Provider::Massive])
        .build()
        .await?;

    let listings = StockListingRequest::new("2020-01-02".parse()?, ListingStatus::Delisted)
        .with_stock_type("CS");
    let mut cursor: Option<PageCursor> = None;
    loop {
        let page = providers
            .discovery()
            .stock_listings_page(&listings, cursor.as_ref())
            .await?;
        // Persist page.items with the serialized cursor before continuing.
        let saved = serde_json::to_string(&page.next)?;
        cursor = serde_json::from_str(&saved)?;
        if cursor.is_none() {
            break;
        }
    }

    let bars = StockBarsRequest::new(
        "AAPL",
        "2020-01-02".parse()?,
        "2020-01-02".parse()?,
        Interval::OneMinute,
        PriceAdjustment::Unadjusted,
    )?;
    let page = providers.market().stock_bars_page(&bars, None).await?;
    println!("{} bars, more pages: {}", page.items.len(), page.next.is_some());

    let details = providers.discovery().details_at("AAPL", "2020-01-02".parse()?).await?;
    let types = providers.discovery().stock_types("us").await?;
    println!("CIK {:?}, {} stock types", details.cik, types.len());
    Ok(())
}
```

## See also

- [Multi-provider architecture](index.md): provider configuration and strategies
- [Ticker API](../ticker.md): single-symbol data access
