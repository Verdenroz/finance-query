# Kraken (public market data)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["kraken"] }
    ```

Kraken's public endpoints (`api.kraken.com/0/public/*`) need no API key and impose no geo-block. That is why this provider exists alongside [Binance](binance.md), whose data is richer but unavailable to US retail users.

Two exchanges also give `Capability::CRYPTO` a real fallback chain:

```rust no_run feature=full
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::CRYPTO, [Provider::Binance, Provider::Kraken, Provider::CoinGecko])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    Ok(())
}
```

## Capabilities

| Capability | What Kraken serves |
|------------|-------------------|
| `CRYPTO` | 24-hour ticker per spot pair (`CryptoCoin::quote`) |
| `CHART` | OHLCV candles by range or by start and end time, at the [intervals below](#intervals-and-history-depth) |

```rust no_run feature=kraken
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::CRYPTO, [Provider::Kraken])
        .build()
        .await?;

    let btc = providers.crypto("bitcoin");
    let quote = btc.quote("usd").await?;
    println!("BTC {:?}", quote.price);
    Ok(())
}
```

## Kraken's own symbol conventions

Kraken predates most ticker conventions and kept its own:

| Everyone else | Kraken |
|---------------|--------|
| `BTC` | `XBT` |
| `DOGE` | `XDG` |
| `XNO` | `NANO` |
| `BTC/USD` | `XXBTZUSD` (legacy `X`/`Z` asset-class prefixes) |

None of that reaches your call sites. Pass normal tickers, coin ids, or separated pairs and the adapter translates in both directions:

| You pass | Kraken pair |
|----------|-------------|
| `crypto("bitcoin").quote("usd")` | `XBTUSD` |
| `crypto("DOGE").quote("eur")` | `XDGEUR` |
| chart symbol `BTC-USD` | `XBTUSD` |
| chart symbol `SOLUSD` | `SOLUSD` |

Coin ids resolve the same way as on [Binance](binance.md#symbols): about 25 majors by CoinGecko id, other letter-and-digit ids as tickers, and any other id (`usd-coin`) as `NotSupported`.

Kraken also answers with a pair name that differs from the one requested (`XBTUSD` comes back keyed as `XXBTZUSD`), so the adapter reads the response positionally rather than looking up the name it sent.

## Response notes

<!-- soothfast:bind finance_query::CryptoQuote -->
`CryptoQuote`:

- `volume_24h`, `high_24h`, `low_24h` come from the rolling 24-hour half of Kraken's `[today, last 24 hours]` arrays, not today's figures.
- `volume_24h` is in the quote currency, matching Binance and CoinGecko. Kraken reports base-asset volume, so it is multiplied by Kraken's 24-hour volume-weighted average price.
- `change` and `change_percent` are measured against today's opening price (00:00 UTC). Kraken publishes no price from exactly 24 hours ago, so early in the UTC day this is a shorter-window change than a full 24 hours.
- `market_cap` and `circulating_supply` are always `None`. An exchange sees its own trades and has no figure for how much of an asset exists; route `CRYPTO` to CoinGecko for supply-side figures.
- `name` is the full coin name for the recognised majors, and `None` otherwise.
<!-- /soothfast:bind -->

`Chart`:

- Kraken timestamps candles in seconds already, so no conversion is applied.
- `adj_close` mirrors `close`, because crypto has no corporate actions.

## Intervals and history depth

Kraken serves 1, 5, 15 and 30 minute, 1 hour, 1 day and 1 week candles. `TwoMinutes`, `NinetyMinutes`, `FiveDays`, `OneMonth` and `ThreeMonths` return `NotSupported`, so sequential routing falls through. Kraken has no monthly bucket; its longest is 15 days, which no library interval matches.

!!! warning "Roughly 720 candles maximum"
    Kraken's `/OHLC` endpoint returns at most 720 candles ending at the present, and its `since` parameter only moves the window's *start* forward, so there is no way to page further back. A range wider than 720 candles returns the most recent 720, not the full window, and the chart reports `range: None`. A `chart_range` window starting before those 720 candles returns `FinanceError::NotSupported`, so a route with another provider falls through to it. For deep history, route `CHART` to Binance (which is paged automatically) or to a keyed provider.

## Errors

Kraken answers a rejected request with HTTP 200 and a populated `error` array, so the status code alone never means success. An unknown pair surfaces as `FinanceError::SymbolNotFound`. Throttling (`Rate limit`, `EService:Throttled`, `Too many requests`) is `FinanceError::RateLimited`, and `EService:Unavailable` or `EService:Busy` is a retriable `FinanceError::Server` with status 503. Other errors are `FinanceError::Provider` and carry Kraken's own error text.

## Rate limits

Kraken's public counter allows roughly one call per second sustained for unauthenticated clients, and the client paces to match. That is slower than the Binance adapter, so put Binance first in a chain if throughput matters and your region allows it.

## Next steps

- [Binance](binance.md): deeper history, geo-blocked in some regions
- [CoinGecko](coingecko.md): aggregated market caps and supply
- [Crypto Domain](../crypto.md): the `CryptoCoin` handle
