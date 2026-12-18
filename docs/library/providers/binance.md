# Binance (public market data)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["binance"] }
    ```

Binance's public market-data endpoints need no API key. The adapter talks to `data-api.binance.vision`, the market-data-only host. It serves the same public endpoints as `api.binance.com` but carries no account or trading routes, so there is no key to configure and none to leak.

Binance gives keyless, exchange-grade crypto data, where CoinGecko is aggregated and coarse and the keyed providers charge for OHLCV.

!!! warning "Geo-blocked in some regions"
    Binance restricts some regions (notably US retail) and answers with HTTP 451. That surfaces as a `FinanceError::Provider` naming [Kraken](kraken.md) and CoinGecko as the alternatives. Chain the two if you need coverage everywhere.

## Capabilities

| Capability | What Binance serves |
|------------|--------------------|
| `CRYPTO` | Rolling 24-hour quote per spot market (`CryptoCoin::quote`) |
| `CHART` | OHLCV klines by range or by start and end time, at the [intervals below](#intervals) |

```rust no_run feature=binance
use finance_query::{Capability, Interval, Provider, Providers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::CRYPTO, [Provider::Binance])
        .route(Capability::CHART, [Provider::Binance])
        .build()
        .await?;

    let btc = providers.crypto("bitcoin");
    let quote = btc.quote("usd").await?;
    println!("BTC {:?} ({:+.2?}%)", quote.price, quote.change_percent);

    let chart = btc.chart("usd", Interval::OneHour, TimeRange::OneMonth).await?;
    println!("{} hourly candles", chart.candles.len());
    Ok(())
}
```

!!! note "Routing `CHART` is global"
    `Capability::CHART` is one route for the whole library. Pointing it at Binance sends equity charts there too. Binance answers a symbol it cannot map to a spot market with `NotSupported`, so under `Fetch::Sequential` list Yahoo after it:
    `.route(Capability::CHART, [Provider::Binance, Provider::Yahoo])`

## Symbols

Binance names a market as one concatenated string with no separator (`BTCUSDT`). Every spelling the library uses is accepted:

| You pass | Binance market |
|----------|---------------|
| `crypto("bitcoin").quote("usd")` | `BTCUSDT` |
| `crypto("BTC").quote("eur")` | `BTCEUR` |
| chart symbol `BTC-USD` | `BTCUSDT` |
| chart symbol `BTCUSDT` | `BTCUSDT` |
| chart symbol `ETH/BTC` | `ETHBTC` |

CoinGecko-style coin ids are recognised for about 25 majors, hyphenated ones such as `avalanche-2` included, so a route swap between CoinGecko and Binance does not change your call sites. Anything else made only of letters and digits is treated as a ticker, which is usually right. Any other id (`usd-coin`) returns `NotSupported`, so sequential routing falls through to the next provider.

!!! warning "USD means USDT"
    Binance spot lists no USD markets: dollar pairs are quoted in the USDT stablecoin, so `"usd"` is mapped to `USDT`. That is what callers mean in practice, but USDT is not the US dollar and can trade off its peg.

## Response notes

<!-- soothfast:bind finance_query::CryptoQuote -->
`CryptoQuote`:

- `volume_24h` is the quote-asset volume (dollars for a `*USDT` market), the unit the field is defined in. Binance also returns the base-asset volume, which is not used here.
- `market_cap` and `circulating_supply` are always `None`. An exchange sees its own trades and has no figure for how much of an asset exists; route `CRYPTO` to CoinGecko for supply-side figures.
- `name` is the full coin name for the recognised majors, and `None` otherwise.
<!-- /soothfast:bind -->

`Chart`:

- Binance timestamps candles in milliseconds; they are converted to the library's seconds.
- `adj_close` mirrors `close`, because crypto has no corporate actions to adjust for.
- `volume` is the base-asset volume, with its fractional part kept.

## Intervals

Binance serves 1, 5, 15 and 30 minute, 1 hour, 1 day, 1 week and calendar-month klines. `TwoMinutes`, `NinetyMinutes`, `FiveDays` and `ThreeMonths` have no Binance kline code and return `NotSupported`, so sequential routing falls through to the next provider.

Binance caps a single kline response at 1000 candles. Longer windows are walked forward automatically, up to 10 requests (10,000 candles) per chart, which is enough for five years of daily or a year of hourly data. A window that needs more keeps the newest 10,000 candles, oldest first, and a `TimeRange` chart then reports `range: None`, since it covers less than the range asked for.

## Rate limits

Binance meters by request weight (6000 per minute per IP); the endpoints used here are weight 1 to 2. The client paces at 10 requests/second, well inside that. A `429` or a `418` (Binance's "you ignored a 429" ban) surfaces as [`FinanceError::RateLimited`](../error-handling.md).

## Next steps

- [Kraken](kraken.md): the US-accessible sibling
- [CoinGecko](coingecko.md): aggregated market caps and supply
- [Crypto Domain](../crypto.md): the `CryptoCoin` handle
