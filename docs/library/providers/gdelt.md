# GDELT (global news)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["gdelt"] }
    ```

[GDELT](https://www.gdeltproject.org/)'s DOC 2.0 API indexes worldwide online news across 65 languages, updated roughly every 15 minutes, and needs no key. Of the other news sources for `Capability::CORPORATE`, Yahoo is a scraper that is fragile to page changes, and Massive, FMP and Alpha Vantage need a key.

## Setup

```rust no_run feature=gdelt
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::CORPORATE, [Provider::Gdelt])
        .build()
        .await?;

    let ticker = providers.ticker("GOOGL").build().await?;
    for article in ticker.news().await? {
        println!("{:?}: {}", article.published_at, article.title);
    }
    Ok(())
}
```

!!! note "GDELT serves news only"
    GDELT has no concept of a corporate calendar (earnings/dividends/splits), so a `CORPORATE` route that includes GDELT should also include a provider that serves `fetch_events` if the calendar is needed.

    Routed to `CRYPTO` or `FOREX`, GDELT also serves `market().crypto_news(limit)` and `market().forex_news(limit)` from a fixed topic query over the last two weeks. It has no crypto or forex prices, so those routes need a quoting provider as well.

## Query derivation

GDELT has no ticker vocabulary of its own, so `Ticker::news()` searches GDELT for the ticker symbol itself, quoted for an exact phrase match (e.g. `"GOOGL"`). This favors precision over recall. It finds articles that print the ticker verbatim, which is common in financial press (e.g. `"(NASDAQ: GOOGL)"`), and misses articles that only name the company; matching those would need a symbol-to-company-name lookup this adapter doesn't perform.

!!! warning "Short tickers are rejected"
    GDELT rejects phrase queries under 5 characters, so symbols shorter than that (`AAPL`, `TSLA`, `AMD`, `F`, and so on) fail with `InvalidParameter` and dispatch falls through to the next `CORPORATE` provider. GDELT serves longer tickers and non-US symbols well in practice; route a keyed or scraped provider ahead of it if you need coverage for short US tickers.

## What the fields mean

<!-- soothfast:bind finance_query::News -->
| `News` field | Source |
|--------------|--------|
| `title` | Article headline |
| `link` | Article URL |
| `source` | Publishing domain (e.g. `"reuters.com"`), `None` when GDELT omits it |
| `image` | `socialimage`, `None` when GDELT has no thumbnail for the article |
| `published_at` | `seendate`, GDELT's own first-indexed timestamp, as epoch seconds (UTC); `None` when it is missing or unparseable |
| `provider_id` | Always `Provider::Gdelt` |
<!-- /soothfast:bind -->

For older or thinly indexed sources GDELT sometimes omits a field entirely. An article without a title is skipped; any other missing field becomes `None`.

## History depth

Each request searches the last two weeks (GDELT's `timespan` parameter) and returns up to 50 articles. That covers a busy news day without paging; the DOC API caps at 250 records per call.

## Rate limits

GDELT documents no formal quota for the DOC API but asks callers to keep requests to roughly one every 5 seconds. The client paces itself to that rate. A throttled response still maps to `RateLimited` (GDELT states the retry interval in a plain-text body rather than a `Retry-After` header).

## Next steps

- [Alpha Vantage](alphavantage.md): keyed news alternative with sentiment scoring
- [Providers overview](index.md): routing and fallback
