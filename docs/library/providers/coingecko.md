# Crypto (CoinGecko)

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: coingecko](https://docs.rs/finance-query/latest/finance_query/coingecko/index.html)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["coingecko"] }
    ```

The `coingecko` module provides cryptocurrency market data via the CoinGecko public API. No API key is required. Rate limiting (30 req/min on the free tier) is handled automatically.

```rust feature=coingecko
use finance_query::coingecko;
```

## Top coins by market cap

```rust no_run feature=coingecko covers=finance_query::de_crypto_coins
use finance_query::coingecko;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Top 10 coins in USD
    let top = coingecko::coins("usd", 10).await?;

    for coin in &top {
        let price   = coin.price.unwrap_or(0.0);
        let change  = coin.change_percent_24h.unwrap_or(0.0);
        let rank    = coin.market_cap_rank.unwrap_or(0);
        println!("#{} {} ({}): ${:.2} ({:+.2}%)", rank, coin.name, coin.symbol, price, change);
    }
    Ok(())
}
```

<!-- soothfast:claim finance_query::de_crypto_coins.perfcnt.instructions < 480000 -->
Each call spends most of its time on the network round trip and little on parsing.

- `vs_currency`: quote currency, such as `"usd"`, `"eur"`, `"btc"` or `"eth"`.
- `limit`: number of coins to return, 1 to 250. Any other value returns `FinanceError::InvalidParameter`.

## Single coin lookup

```rust no_run feature=coingecko covers=finance_query::coingecko::CoinQuote
use finance_query::coingecko;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Look up by CoinGecko ID
    let btc = coingecko::coin("bitcoin", "usd").await?;
    println!("Bitcoin: ${:.2}", btc.price.unwrap_or(0.0));

    let eth = coingecko::coin("ethereum", "usd").await?;
    let mktcap = eth.market_cap.unwrap_or(0.0);
    println!("Ethereum market cap: ${:.2}B", mktcap / 1e9);
    Ok(())
}
```

CoinGecko IDs are lowercase, hyphenated names. Common examples:

| Name | CoinGecko ID |
|------|-------------|
| Bitcoin | `"bitcoin"` |
| Ethereum | `"ethereum"` |
| BNB | `"binancecoin"` |
| Solana | `"solana"` |
| XRP | `"ripple"` |
| USDC | `"usd-coin"` |
| Dogecoin | `"dogecoin"` |

To discover IDs programmatically, call the CoinGecko `/coins/list` endpoint.

## `CoinQuote` fields

<!-- soothfast:bind finance_query::coingecko::CoinQuote -->

| Field | Type | Description |
|-------|------|-------------|
| `id` | `String` | CoinGecko ID (e.g., `"bitcoin"`) |
| `symbol` | `String` | Ticker symbol in uppercase (e.g., `"BTC"`) |
| `name` | `String` | Full coin name (e.g., `"Bitcoin"`) |
| `price` | `Option<f64>` | Current price in the requested currency |
| `market_cap` | `Option<f64>` | Market capitalisation |
| `market_cap_rank` | `Option<u32>` | Market cap rank (1 = largest) |
| `change_percent_24h` | `Option<f64>` | 24-hour price change (%) |
| `volume_24h` | `Option<f64>` | 24-hour trading volume, in the requested quote currency |
| `circulating_supply` | `Option<f64>` | Circulating supply |
| `image` | `Option<String>` | URL to the coin's logo image |

<!-- /soothfast:bind -->

## Routed capabilities

Besides the `coingecko` module functions above, `Provider::CoinGecko` can be
routed for three capabilities:

| Capability | What CoinGecko serves |
|------------|----------------------|
| `CRYPTO` | `providers.crypto(id).quote(vs)` by CoinGecko id, `market().crypto_trending()`, `market().crypto_global()` |
| `CHART` | `CryptoCoin` charts by range or by start and end time, at the intervals below |
| `DISCOVERY` | `discovery().search(query, limit)` over CoinGecko's coin catalog |

## Price history (keyless `CHART` route)

Route `Capability::CHART` to CoinGecko and `CryptoCoin` serves OHLC history by
coin id, without any API key:

```rust,ignore
use finance_query::{Capability, Interval, Provider, Providers, TimeRange};

let providers = Providers::builder()
    .route(Capability::CHART, [Provider::CoinGecko])
    .build()
    .await?;

let chart = providers
    .crypto("bitcoin")
    .chart("usd", Interval::OneDay, TimeRange::OneMonth)
    .await?;
println!("{} candles", chart.candles.len());
```

CoinGecko's public `/ohlc` endpoint picks the bar size from the day span
alone: 30 minutes for 1 day, 4 hours for 7 to 30 days, 4 days beyond that.
It serves no history older than 365 days without a key. So it serves two
intervals:

| Interval | Ranges | Bars |
|---|---|---|
| `ThirtyMinutes` | `OneDay`, or a window starting within the last day | CoinGecko's 30-minute bars |
| `OneDay` | `OneDay`, `FiveDays`, `OneMonth`, `YearToDate` while January 1 is within the last 30 days, or a window starting within the last 30 days | 4-hour bars merged into UTC days, one per day of the range; today's bar is partial |

Daily candles cover complete UTC days plus today's partial bar once its
first 4-hour bar has closed. CoinGecko's 30-day window starts mid-day, so
`OneMonth` returns 29 or 30 candles.

`history(vs, range)` uses the range's default interval, so on a `CHART` route
with only CoinGecko it serves `OneMonth` and an early-January `YearToDate`
and nothing else. Route Binance or Kraken for the other ranges.

Any other interval or a longer range returns `NotSupported`, so sequential
routing falls through to the next `CHART` provider. Put Binance or Kraken
after CoinGecko for everything else.

Candles are stamped with their open time. They have no volume: `/ohlc` does
not report it, so `volume` is `0`, and volume ratio indicators (OBV, VWMA) are
meaningless on these candles.

The handle's id and quote currency are recombined as `"{id}-{vs}"` and split on
the last hyphen, so hyphenated CoinGecko ids (`usd-coin`, `staked-ether`) work.

## Rate limits

The CoinGecko free tier allows 30 requests per minute. The client enforces this: calls that would exceed the limit wait until the window resets.

## Next steps

- [Finance module](../finance.md): market-wide financial data
- [Getting started](../getting-started.md): feature flag setup
