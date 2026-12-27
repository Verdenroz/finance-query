# Real-time streaming

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: streaming](https://docs.rs/finance-query/latest/finance_query/streaming/index.html)

Subscribe to live price updates via WebSocket. Every stream handle implements the `Stream` trait from Rust's `futures` ecosystem.

## Quick start

```rust no_run covers=finance_query::streaming::PriceUpdate
use finance_query::streaming::PriceStream;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream = PriceStream::subscribe(["AAPL", "NVDA", "TSLA"]).await?;

    while let Some(price) = stream.next().await {
        let price = price?;
        let Some(last) = price.price else { continue };
        match price.change_percent {
            Some(change) => println!("{}: ${last:.2} ({change:+.2}%)", price.symbol),
            None => println!("{}: ${last:.2}", price.symbol),
        }
    }
    Ok(())
}
```

<!-- soothfast:claim finance_query::stream_serialize.perfcnt.instructions < 17000 -->
<!-- soothfast:claim finance_query::stream_serialize.alloc.allocs <= 5 -->
- Serializing a `PriceUpdate` tick to JSON stays under 17 thousand CPU instructions and makes
  at most 5 allocations, cheap enough to fan out to many consumers on
  every tick.

<!-- soothfast:claim finance_query::stream_deserialize.perfcnt.instructions < 21000 -->
- Decoding a JSON tick back into a `PriceUpdate` also stays under 21 thousand CPU instructions.

<!-- soothfast:claim finance_query::stream_decode_pricing_captured.perfcnt.instructions < 7000 -->
<!-- soothfast:claim finance_query::stream_decode_pricing_captured.alloc.allocs <= 6 -->
- Decoding a base64 protobuf frame captured from Yahoo's WebSocket into a
  `PriceUpdate` takes under 7 thousand CPU instructions and at most 6 allocations.

## Subscribing

### Simple subscribe

```rust no_run
use finance_query::streaming::PriceStream;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream = PriceStream::subscribe(["AAPL", "GOOGL"]).await?;
    Ok(())
}
```

### Builder pattern

```rust no_run
use finance_query::streaming::PriceStreamBuilder;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream = PriceStreamBuilder::new()
        .symbols(["AAPL", "MSFT", "NVDA"])
        .retry(Duration::from_secs(5))
        .build()
        .await?;
    Ok(())
}
```

## Dynamic subscriptions

Add or remove symbols after the stream is created:

```rust no_run
use finance_query::streaming::PriceStream;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stream = PriceStream::subscribe(["AAPL"]).await?;

    // Add more symbols
    stream.add_symbols(["NVDA", "TSLA"]).await;

    // Remove symbols
    stream.remove_symbols(["AAPL"]).await;
    Ok(())
}
```

## Multiple consumers

Use `resubscribe()` to create additional receivers sharing the same WebSocket connection:

```rust no_run
use finance_query::streaming::PriceStream;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream1 = PriceStream::subscribe(["AAPL", "NVDA"]).await?;
    let mut stream2 = stream1.resubscribe();

    // Both streams receive the same updates
    tokio::spawn(async move {
        while let Some(price) = stream2.next().await {
            match price {
                Ok(price) => println!("Consumer 2: {} {:?}", price.symbol, price.price),
                Err(e) => eprintln!("Consumer 2 stopped: {e}"),
            }
        }
    });

    while let Some(price) = stream1.next().await {
        let price = price?;
        println!("Consumer 1: {} {:?}", price.symbol, price.price);
    }
    Ok(())
}
```

## PriceUpdate fields

Each update yielded by the stream contains:

<!-- soothfast:bind finance_query::streaming::PriceUpdate -->

| Field | Type | Description |
|-------|------|-------------|
| `symbol` | `String` | Ticker symbol (e.g., `"AAPL"`) |
| `price` | `Option<f64>` | Last traded price (on Massive, the quote midpoint until the symbol's first trade), `None` on a tick that carries no price |
| `change` | `Option<f64>` | Price change from previous close |
| `change_percent` | `Option<f64>` | Percent change from previous close |
| `day_high` | `Option<f64>` | Day's high price |
| `day_low` | `Option<f64>` | Day's low price |
| `day_volume` | `Option<f64>` | Day's trading volume |
| `open_price` | `Option<f64>` | Opening price |
| `previous_close` | `Option<f64>` | Previous close price |
| `short_name` | `Option<String>` | Short name/description |
| `currency` | `Option<String>` | Currency code (e.g., `"USD"`) |
| `exchange` | `Option<String>` | Exchange code (e.g., `"NMS"`) |
| `quote_type` | `QuoteType` | Asset type (Equity, Etf, Cryptocurrency, etc.), the same enum `Quote.quote_type` holds |
| `market_hours` | `Option<MarketHoursType>` | Session (PreMarket, RegularMarket, PostMarket, ExtendedHoursMarket) |
| `timestamp_ms` | `Option<i64>` | Unix timestamp in milliseconds, the `timestamp` (`Datetime(us, UTC)`) column in frames |

<!-- /soothfast:bind -->

A field the stream's provider does not send is `None`, and the JSON leaves it out, except `timestamp_ms`, which is `null`. `price` is `None` on a Yahoo tick whose price is zero. `option_type` and `mini_option` are set only on option ticks. `volume_24h`, set on Yahoo crypto ticks, is 24-hour volume in the quote currency named by `currency`, not in the base asset.

On Massive streams a non-finite price carries no value, and neither does a price of exactly 0 on stocks, options, crypto and forex. On futures and indices 0 is a real price, since spreads and index values pass through zero, and a negative price is real on every class. A trade without a price is skipped, with no update to any field, and a quote side whose price carries no value sets that side's price and size to `None`. On stocks a quote that omits a side does the same, since that cluster omits a side with no bid or offer; other classes keep an omitted side's last value. `price` is `None` until the first priced trade, aggregate close, index value or two-sided quote for the symbol. Each Massive asset class fills these `PriceUpdate` fields:

| Asset class | Fields |
|-------------|--------|
| Stocks, options, futures, crypto | `price` (the midpoint of each two-sided quote until the symbol's first trade, then the last trade), `last_size`, `exchange`, `bid`, `bid_size`, `ask`, `ask_size`, `currency`, `timestamp_ms` |
| Forex | `price` (quote midpoint, or the per-minute aggregate close), `bid`, `ask`, `day_high` and `day_low` (the range of the aggregates received since subscribing), `currency`, `timestamp_ms` |
| Indices | `price`, `currency`, `timestamp_ms` |

No Massive price stream sets `day_volume`, `open_price`, `change`, `change_percent`, `previous_close`, `market_hours` or `price_hint`. A forex quote with one side missing keeps the previous `price`.

## Filtering updates

```rust no_run
use finance_query::streaming::{MarketHoursType, PriceStream};
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream = PriceStream::subscribe(["AAPL", "MSFT", "GOOGL"]).await?;

    while let Some(price) = stream.next().await {
        let price = price?;
        // Only process regular market updates
        if price.market_hours == Some(MarketHoursType::RegularMarket)
            && let Some(last) = price.price
        {
            println!("{}: ${last:.2}", price.symbol);
        }
    }
    Ok(())
}
```

## Errors

Every stream yields `Result` items. Problems the stream recovers from by itself stay internal: a dropped or server-closed connection that reconnects, a frame that cannot be decoded and is skipped, a poll that fails and is retried on the next interval. When the stream cannot continue, it yields one `Err` and then ends:

| Stream | Ends with |
|--------|-----------|
| `PriceStream`, `TradeStream`, `DepthStream`, `OptionsChainStream` | `FinanceError::Stream` of kind `Connect` once `max_reconnect_attempts` reconnects have failed, or `FinanceError::AuthenticationFailed` when Massive rejects the key on a reconnect. A connection the server closes is reconnected like a dropped one |
| `NewsStream` | `FinanceError::Stream` of kind `Connect` when no HTTP client can be built for polling. A source that fails to load is skipped for that poll |
| `EconomicStream` | The error of a poll FRED rejects for credentials or plan (`AuthenticationFailed`, `NotEntitled`, `ProviderNotConfigured`). Other failed polls are retried on the next interval |
| `FilingStream` | `FinanceError::AuthenticationFailed` when SEC rejects the client. Other failed polls are retried on the next interval |

A stream ended by `close()` ends without an error. A lag does not end the stream. A consumer that falls more than the channel capacity behind skips the updates it missed, and the stream yields `FinanceError::Stream` of kind `Lagged` in their place, with the number skipped in its context. The next item is the oldest update still buffered. A loop that returns on every `Err` stops at a lag, so match `StreamErrorKind::Lagged` and continue when a gap is acceptable.

## Closing the stream

```rust no_run
use finance_query::streaming::PriceStream;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stream = PriceStream::subscribe(["AAPL"]).await?;

    // ... use stream ...

    stream.close().await;
    Ok(())
}
```

!!! info "Notes"
    - The stream automatically reconnects with a 3-second backoff on connection loss.
    - Subscriptions are refreshed every 15 seconds to keep the connection alive.
    - Updates are sent during pre-market, regular, and post-market sessions.
    - Not all fields are populated for every update, because Yahoo only sends changed values.

## News streaming

<!-- soothfast:bind finance_query::streaming::NewsStream -->
`NewsStream` gives RSS/Atom feeds (see [Feeds](feeds.md)) the same `Stream` interface as `PriceStream`. Since RSS/Atom has no server push, it polls the configured sources on an interval instead of holding a WebSocket connection. It yields an initial batch of entries on subscribe, then only newly seen ones (deduplicated by URL) on each subsequent poll.
<!-- /soothfast:bind -->

```rust no_run covers=finance_query::streaming::NewsStream
use finance_query::streaming::NewsStream;
use finance_query::feeds::FeedSource;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream =
        NewsStream::subscribe([FeedSource::Bloomberg, FeedSource::MarketWatch]).await?;

    while let Some(entry) = stream.next().await {
        let entry = entry?;
        println!("[{}] {}", entry.source, entry.title);
    }
    Ok(())
}
```

### Custom poll interval

Building a stream never blocks on the network by itself (the poll loop runs in
the background), so this example runs as a real test:

```rust
use finance_query::streaming::NewsStreamBuilder;
use finance_query::feeds::FeedSource;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stream = NewsStreamBuilder::new()
        .sources(vec![FeedSource::FederalReserve, FeedSource::SecPressReleases])
        .poll_interval(Duration::from_secs(60))
        .build()
        .await?;

    // ... consume stream.next() as in the examples above ...

    stream.close().await;
    Ok(())
}
```

The default poll interval is 5 minutes.

### Dynamic sources and multiple consumers

`add_sources`, `remove_sources`, `resubscribe`, and `close` work the same way as on `PriceStream`:

```rust no_run
use finance_query::streaming::NewsStream;
use finance_query::feeds::FeedSource;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stream = NewsStream::subscribe([FeedSource::Bloomberg]).await?;

    stream.add_sources([FeedSource::WsjMarkets]).await;
    stream.remove_sources([FeedSource::Bloomberg]).await;

    let other_consumer = stream.resubscribe();

    stream.close().await;
    Ok(())
}
```

## Alerts

`AlertExt::alerts` wraps any `PriceStream` (or any `Stream<Item = Result<PriceUpdate>>`) and yields an `AlertEvent` only when a rule fires, so you stop filtering every tick by hand. Each `AlertRule` pairs a symbol with an `AlertCondition`; a rule fires once unless you call `repeating()`, which re-arms it whenever the condition stops holding.

```rust no_run covers=finance_query::streaming::AlertEvent
use finance_query::streaming::{AlertCondition, AlertExt, AlertRule, PriceStream};
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut alerts = PriceStream::subscribe(["AAPL", "NVDA"])
        .await?
        .alerts([
            AlertRule::new("AAPL", AlertCondition::CrossesAbove(200.0)),
            AlertRule::new("NVDA", AlertCondition::PercentChangeBelow(-3.0)).repeating(),
        ]);

    while let Some(alert) = alerts.next().await {
        let alert = alert?;
        println!("{} at {:?}", alert.update.symbol, alert.update.price);
    }
    Ok(())
}
```

The conditions are `CrossesAbove`, `CrossesBelow`, `PriceAbove`, `PriceBelow`, `PercentChangeAbove`, `PercentChangeBelow` and `VolumeAbove`. The crossing conditions compare against the last price seen for the symbol, so they never fire on a symbol's first tick. A price condition skips a tick whose `price` is `None`, and that tick does not count as the last price.

If you already own a stream, `AlertEvaluator` applies the same rules to one tick at a time:

<!-- soothfast:claim finance_query::alerts_evaluate.perfcnt.instructions < 58000 -->
- Evaluating 32 ticks against five rules stays under 58 thousand CPU instructions, so the check is cheap enough to run on every tick.

<!-- soothfast:bind finance_query::streaming::AlertEvent -->

| Field | Type | Description |
|-------|------|-------------|
| `condition` | `AlertCondition` | The condition that fired |
| `previous_price` | `Option<f64>` | Last price seen before this tick, if any |
| `update` | `PriceUpdate` | The full tick that triggered the alert |

<!-- /soothfast:bind -->

## Order book streaming

`DepthStream` pushes level-2 order-book depth: the full ladder of price levels on each side, where `PriceUpdate` carries only the top of book. It is backed by Massive's crypto level-2 feed, so pairs are crypto pairs such as `"BTC-USD"`. It needs the `massive` feature and `MASSIVE_API_KEY` in the environment.

```rust no_run feature=massive covers=finance_query::streaming::OrderBookUpdate
use finance_query::streaming::DepthStream;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut books = DepthStream::subscribe(["BTC-USD"]).await?;

    while let Some(book) = books.next().await {
        let book = book?;
        println!("{} spread {:?} mid {:?}", book.symbol, book.spread(), book.mid());
    }
    Ok(())
}
```

`DepthStreamBuilder` sets the reconnect delay and attempt limit, and `add_pairs` / `remove_pairs` change the subscription after the stream starts.

<!-- soothfast:bind finance_query::streaming::OrderBookUpdate -->

| Field | Type | Description |
|-------|------|-------------|
| `symbol` | `String` | Symbol or pair the book belongs to |
| `bids` | `Vec<BookLevel>` | Bid levels, highest price first |
| `asks` | `Vec<BookLevel>` | Ask levels, lowest price first |
| `exchange` | `Option<i32>` | Exchange identifier, where the venue reports one |
| `timestamp_ms` | `Option<i64>` | Update timestamp in Unix milliseconds, the `timestamp` column in frames |

<!-- /soothfast:bind -->

Each `BookLevel` has a `price` and the total `size` resting at it. `best_bid`, `best_ask`, `spread`, `mid` and `depth` read the top of book and the total size per side.

## Trade streaming

`TradeStream` pushes every executed trade print for the symbols you subscribe to, where `PriceStream` coalesces activity into a last-price tick. Use it for execution-quality and microstructure work. It needs the `massive` feature and `MASSIVE_API_KEY`.

```rust no_run feature=massive covers=finance_query::streaming::TradeTick
use finance_query::streaming::TradeStream;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut trades = TradeStream::subscribe(["AAPL"]).await?;

    while let Some(trade) = trades.next().await {
        let trade = trade?;
        println!("{} {:?} @ {} (notional {:?})",
            trade.symbol, trade.size, trade.price, trade.notional());
    }
    Ok(())
}
```

`TradeStreamBuilder::asset_class` switches the feed to another `AssetClass`, and `add_symbols` / `remove_symbols` change the subscription after the stream starts. A print with a missing or non-finite price is skipped, and so is a zero price except on futures; a negative price is kept.

<!-- soothfast:bind finance_query::streaming::TradeTick -->

| Field | Type | Description |
|-------|------|-------------|
| `symbol` | `String` | Symbol or pair the trade executed on |
| `price` | `f64` | Execution price |
| `size` | `Option<f64>` | Executed size (shares, contracts, or base-asset units), `None` when the print carries no size |
| `exchange` | `Option<i32>` | Exchange identifier, where the venue reports one |
| `conditions` | `Vec<i32>` | Trade condition codes |
| `trade_id` | `Option<String>` | Provider trade identifier, where one is supplied |
| `timestamp_ms` | `Option<i64>` | Execution timestamp in Unix milliseconds, the `timestamp` column in frames |

<!-- /soothfast:bind -->

## Options chain streaming

`OptionsChainStream` follows live options quotes. Subscribe by underlying (`"AAPL"`) to follow the whole chain, or by OCC symbol (`"O:AAPL250117C00150000"`) to follow single contracts. Bid, ask and last come from the WebSocket; greeks and open interest come from a REST snapshot refreshed every 60 seconds by default. A trade without a price, zero included, is skipped, and a quote or snapshot side priced at 0 sets that price and its size to `None`. It needs the `massive` feature and `MASSIVE_API_KEY`.

```rust no_run feature=massive covers=finance_query::streaming::OptionContractUpdate
use finance_query::streaming::OptionsChainStream;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream = OptionsChainStream::subscribe(["AAPL"]).await?;

    while let Some(contract) = stream.next().await {
        let contract = contract?;
        println!("{} {:?}/{:?}", contract.symbol, contract.bid, contract.ask);
    }
    Ok(())
}
```

`OptionsChainStreamBuilder::greeks_refresh` changes the snapshot interval, and `None` turns the snapshot off so only WebSocket fields arrive.

<!-- soothfast:bind finance_query::streaming::OptionContractUpdate -->

| Field | Type | Description |
|-------|------|-------------|
| `symbol` | `String` | OCC contract symbol |
| `underlying_symbol` | `String` | Underlying symbol |
| `expiration` | `Option<NaiveDate>` | Expiration date |
| `strike` | `Option<f64>` | Strike price |
| `option_type` | `Option<OptionType>` | Call or put |
| `bid` | `Option<f64>` | Best bid |
| `bid_size` | `Option<f64>` | Size at the best bid |
| `ask` | `Option<f64>` | Best ask |
| `ask_size` | `Option<f64>` | Size at the best ask |
| `last_price` | `Option<f64>` | Last trade price |
| `last_size` | `Option<f64>` | Last trade size |
| `volume` | `Option<f64>` | Day volume |
| `open_interest` | `Option<f64>` | Open interest |
| `implied_volatility` | `Option<f64>` | Implied volatility |
| `greeks` | `Option<Greeks>` | Delta, gamma, theta and vega |
| `timestamp_ms` | `Option<i64>` | Update timestamp in Unix milliseconds, the `timestamp` column in frames |

<!-- /soothfast:bind -->

## Economic series streaming

`EconomicStream` polls FRED series on an interval (15 minutes by default) and yields a `SeriesUpdate` only when a series' latest observation is new or revised. Macro data has no push transport, so this is a poll loop. It needs the `fred` feature and [`fred::init`](providers/fred.md) or `FRED_API_KEY`; without a key, `subscribe` and `build` return `ProviderNotConfigured`.

```rust no_run feature=fred covers=finance_query::streaming::SeriesUpdate
use finance_query::streaming::EconomicStream;
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stream = EconomicStream::subscribe(["FEDFUNDS", "CPIAUCSL"]).await?;

    while let Some(release) = stream.next().await {
        let release = release?;
        println!("{} = {:?} ({})", release.series_id, release.value, release.date);
    }
    Ok(())
}
```

`EconomicStreamBuilder::poll_interval` changes the interval, and `add_series` / `remove_series` change the subscription after the stream starts.

<!-- soothfast:bind finance_query::streaming::SeriesUpdate -->

| Field | Type | Description |
|-------|------|-------------|
| `series_id` | `String` | Series identifier (e.g., `"FEDFUNDS"`) |
| `date` | `NaiveDate` | Observation date |
| `value` | `Option<f64>` | Newly published value, or `None` when the source reports a gap |
| `previous_value` | `Option<f64>` | Value this release replaced |
| `revision` | `bool` | `true` when the same observation date was re-published with a new value |
| `observed_at` | `i64` | Unix timestamp in seconds at which the release was observed |

<!-- /soothfast:bind -->

## Filing streaming

<!-- soothfast:bind finance_query::streaming::FilingStream -->
`FilingStream` yields new SEC filings from every company and person as an `EdgarFiling` each. SEC has no server push, so it polls the feed of the latest filings on an interval (5 seconds by default). It yields the 100 newest entries on subscribe, then only new ones, oldest first. It needs no feature flag, only [`edgar::init`](providers/edgar.md) or `EDGAR_EMAIL`; without a contact email, `subscribe` and `build` return `ProviderNotConfigured`.
<!-- /soothfast:bind -->

```rust no_run covers=finance_query::streaming::FilingStream
use finance_query::edgar;
use finance_query::streaming::FilingStream;
use finance_query::{FinanceError, StreamErrorKind};
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    edgar::init("user@example.com")?;
    let mut stream = FilingStream::subscribe().await?;

    while let Some(filing) = stream.next().await {
        match filing {
            Ok(filing) => println!("{} {:?} {}", filing.form, filing.company_name, filing.edgar_url()),
            Err(FinanceError::Stream { kind: StreamErrorKind::Lagged, .. }) => {
                println!("Some filings were missed");
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
```

- A filing comes back once for each company or person on it, so a Form 4 yields both the issuer and the insider.
- `Lagged` means some filings may have passed unseen: more arrived between two polls than the stream can read back, or an entry could not be read. The stream carries on after it.
- SEC's feed can also leave filings out on a busy day. [`edgar::filings_on`](providers/edgar.md#every-filing-on-a-day) has the complete list that night.
- Polls share the request limit of every other EDGAR call.

`FilingStreamBuilder::poll_interval` changes the interval.

## Next steps

- [Ticker API](ticker.md): Fetch snapshot quotes and historical data for the same symbols
- [Feeds](feeds.md): The one-shot `fetch`/`fetch_all` API that `NewsStream` polls under the hood
- [Finance Module](finance.md): Market summary, trending tickers, and sector data
- [Configuration](configuration.md): Proxy and timeout settings that apply to the WebSocket connection
