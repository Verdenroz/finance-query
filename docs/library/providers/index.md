# Multi-provider architecture

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: providers](https://docs.rs/finance-query/latest/finance_query/providers/index.html)

Finance Query has a provider abstraction layer that lets you route each data capability (quotes, charts, fundamentals, etc.) to a different provider through one builder API. When a provider fails, the next one in the list is tried.

## Why multiple providers?

- If one provider fails or rate-limits you, the next one takes over.
- Each data type can go to the provider that covers it best.
- You can pick providers by rate limit, data quality and budget.

## Available providers

Yahoo Finance is always available with no configuration. Most other providers are opt-in via feature flags:

<!-- soothfast:bind finance_query::Provider -->

| Provider | Feature flag | Free tier | Env var |
|----------|-------------|-----------|---------|
| Yahoo Finance | *(always available)* | Keyless | *(keyless)* |
| Massive | `massive` | 5 req/min per asset class | `MASSIVE_API_KEY` (or `POLYGON_API_KEY`) |
| FMP | `fmp` | 250 req/day | `FMP_API_KEY` |
| Alpha Vantage | `alphavantage` | 25 req/day | `ALPHAVANTAGE_API_KEY` |
| CoinGecko | `coingecko` | 30 req/min | *(keyless)* |
| FRED | `fred` | 120 req/min | `FRED_API_KEY` |
| World Bank | `worldbank` | Keyless | *(keyless)* |
| US Treasury FiscalData | `fiscaldata` | Keyless | *(keyless)* |
| BLS | `bls` | Keyless 25/day, keyed 500/day | `BLS_API_KEY` *(optional)* |
| Frankfurter | `frankfurter` | Keyless | *(keyless)* |
| Binance | `binance` | Keyless | *(keyless)* |
| Kraken | `kraken` | Keyless | *(keyless)* |
| FINRA | `finra` | Keyless (non-commercial) | *(keyless)* |
| OpenFIGI *(not provider-routed)* | `openfigi` | Keyless 25 req/min | `OPENFIGI_API_KEY` *(optional)* |
| DefiLlama | `defillama` | Keyless | *(keyless)* |
| GDELT DOC 2.0 | `gdelt` | Keyless (~1 req/5s) | *(keyless)* |
| CFTC | `cftc` | Keyless | *(keyless)* |
| Congressional Trades (House/Senate) | `housetrades` and/or `senatetrades` | Keyless | *(keyless)* |
| Nasdaq | `nasdaq` | Keyless (~2 req/s) | *(keyless)* |
| Wikipedia | `wikipedia` | Keyless (~1 req/s) | *(keyless)* |
| SEC EDGAR | *(always available)* | Keyless | `EDGAR_EMAIL` (or `edgar::init`) |
| Local Market Calendar | *(always available)* | Keyless, no network call | *(keyless)* |
| Local Exchange | *(always available)* | Keyless, no network call | *(keyless)* |
| [Custom](custom.md) | *(your own adapter)* | n/a | *(yours)* |

<!-- /soothfast:bind -->

```toml
[dependencies]
finance-query = { version = "4.0.0-rc.3", features = ["massive", "fmp"] }
```

## Provider initialization

`build()` reads API keys from environment variables, so no init calls are needed:

```bash
export MASSIVE_API_KEY="your-massive-key"
export FMP_API_KEY="your-fmp-key"
export ALPHAVANTAGE_API_KEY="your-av-key"
export FRED_API_KEY="your-fred-key"
```

!!! info "EDGAR requires a contact email"
    SEC policy requires contact info for rate limiting, so EDGAR reads its email from `EDGAR_EMAIL`, or from `edgar::init("user@example.com")?` called once per process. See [EDGAR](edgar.md).

## Capability routing

Use `.route(Capability, &[Provider])` on `Providers::builder()` to assign providers to specific data capabilities, then create handles via `providers.ticker()`. Providers are tried in order and the first success wins.

```rust no_run feature=full
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        // Route quotes to Massive first, Yahoo as fallback
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
        // Route fundamentals to FMP first, Yahoo as fallback
        .route(Capability::FUNDAMENTALS, [Provider::Fmp, Provider::Yahoo])
        // Route corporate (news, events, similar symbols) to Massive only
        .route(Capability::CORPORATE, [Provider::Massive])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let ticker = providers.ticker("AAPL").build().await?;
    Ok(())
}
```

If no `.route()` is set for a capability, Yahoo Finance is used by default. Every provider set includes EDGAR, and an unrouted `FILINGS` request tries EDGAR, then Yahoo.

An unrouted `CALENDAR` request tries Yahoo, then the keyless local market calendar, so `providers.calendar().holidays()` returns NYSE and NASDAQ holidays and early closes with no configuration. A set without Yahoo gets neither, and a `CALENDAR` route replaces both.

### Available capabilities

<!-- soothfast:bind finance_query::Capability -->

| Capability | Constant | Description |
|------------|----------|-------------|
| Quote | `Capability::QUOTE` | Price, volume, market cap |
| Chart | `Capability::CHART` | Historical OHLCV data |
| Fundamentals | `Capability::FUNDAMENTALS` | Financial statements, company and ETF profiles, analyst targets and ratings, TTM metrics, short interest and short volume |
| Corporate | `Capability::CORPORATE` | News, dividends and splits, similar symbols, press releases, earnings transcripts, executive compensation |
| Options | `Capability::OPTIONS` | Options chains |
| Discovery | `Capability::DISCOVERY` | Symbol search, screeners, exchange reference data |
| Crypto | `Capability::CRYPTO` | Cryptocurrency quotes, DeFi protocol TVL, trending coins, crypto news |
| Economic | `Capability::ECONOMIC` | Macro series (GDP, CPI, etc.), series catalog, Treasury auctions |
| Calendar | `Capability::CALENDAR` | Market-wide earnings, IPO, dividend, split and economic calendars, market holidays, market status |
| Forex | `Capability::FOREX` | FX currency pair rates, forex news |
| Indices | `Capability::INDICES` | Market index quotes, constituents and constituent changes |
| Futures | `Capability::FUTURES` | Futures contract quotes, Commitments of Traders positioning |
| Commodities | `Capability::COMMODITIES` | Commodity price quotes |
| Market | `Capability::MARKET` | Sector and industry performance, market movers |
| Filings | `Capability::FILINGS` | SEC filings and their sections, insider trades, institutional holdings, congressional trades, fails to deliver |

<!-- /soothfast:bind -->

Capabilities are bitflags: compose them with `|` and test membership with `contains`. This example runs as a test and needs no network:

```rust capture-output covers=finance_query::Capability
use finance_query::Capability;

let market_data = Capability::QUOTE | Capability::CHART;
assert!(market_data.contains(Capability::QUOTE));
assert!(market_data.contains(Capability::CHART));
assert!(!market_data.contains(Capability::OPTIONS));
assert_eq!(Capability::QUOTE.name(), "quote");
println!("market_data = {market_data:?}");
println!("QUOTE.name() = {:?}", Capability::QUOTE.name());
```

```text soothfast-output
market_data = Capability(3)
QUOTE.name() = "quote"
```

## Fetch strategies

`Fetch` controls how the provider list is queried:

<!-- soothfast:bind finance_query::Fetch -->

| Strategy | Behavior | Best for |
|----------|----------|----------|
| `Fetch::Sequential` | Try in priority order; first success wins (default) | Respecting rate limits, minimizing API calls |
| `Fetch::Parallel` | Fire all concurrently; first success wins | Lowest latency for real-time data |

<!-- /soothfast:bind -->

`Fetch` and `Provider` are plain enums, and constructing them never touches the network:

```rust capture-output covers=finance_query::Provider
use finance_query::{Fetch, Provider};

let strategy = Fetch::Sequential;
assert_eq!(strategy, Fetch::Sequential);
assert_ne!(Fetch::Parallel, Fetch::Sequential);

// Yahoo is the default provider; EDGAR is likewise always compiled in.
assert_eq!(Provider::default(), Provider::Yahoo);
assert_eq!(Provider::Edgar.as_str(), "edgar");
println!("default provider = {:?}", Provider::default());
println!("Edgar.as_str()   = {:?}", Provider::Edgar.as_str());
```

```text soothfast-output
default provider = Yahoo
Edgar.as_str()   = "edgar"
```

```rust no_run feature=massive covers=finance_query::Fetch
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Sequential: try Massive, then Yahoo if Massive fails
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let ticker = providers.ticker("AAPL").build().await?;

    // Parallel: race Massive against Yahoo, use whichever responds first
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
        .fetch(Fetch::Parallel)
        .build()
        .await?;
    let ticker = providers.ticker("AAPL").build().await?;
    Ok(())
}
```

## Provider capabilities matrix

Dispatch skips any provider that does not support the requested capability.

<!-- soothfast:claim finance_query::dispatch_select.alloc.allocs <= 0 -->
<!-- soothfast:claim finance_query::dispatch_select.perfcnt.instructions < 100 -->
- Filtering a registry of capability bitflags for one capability makes zero
  allocations and costs under 100 CPU instructions. It measures only that
  filter over a local list, not a dispatch.

<!-- soothfast:claim finance_query::dispatch_fallthrough.alloc.allocs <= 9 -->
<!-- soothfast:claim finance_query::dispatch_fallthrough.perfcnt.instructions < 90000 -->
<!-- soothfast:claim finance_query::dispatch_fallthrough_polls.asyncexec.polls <= 1 -->
- A quote whose first provider lacks the capability falls through to the next
  one in under 90,000 CPU instructions with at most 9 allocations,
  and the future completes in a single poll.

The program below prints this table from `Provider::capabilities()`, so it
cannot fall behind the code.

```rust capture-output covers=finance_query::Provider
use finance_query::{Capability, Provider};

println!("| Provider | Capabilities |");
println!("|----------|--------------|");
for provider in Provider::all() {
    let declared: Vec<&str> = Capability::all()
        .filter(|c| provider.capabilities().contains(*c))
        .map(Capability::name)
        .collect();
    let declared = match declared.is_empty() {
        true => "none".to_string(),
        false => declared.join(", "),
    };
    println!("| `{}` | {declared} |", provider.as_str());
}
```

```text soothfast-output
| Provider | Capabilities |
|----------|--------------|
| `yahoo` | quote, chart, fundamentals, corporate, options, discovery, calendar, market, indices, futures, commodities |
| `massive` | quote, chart, fundamentals, corporate, options, discovery, crypto, economic, calendar, forex, indices, futures, filings |
| `fmp` | quote, chart, fundamentals, corporate, discovery, crypto, calendar, market, forex, indices, commodities, filings |
| `alphavantage` | quote, chart, fundamentals, corporate, options, discovery, crypto, economic, calendar, market, forex, commodities, filings |
| `coingecko` | chart, discovery, crypto |
| `fred` | economic, calendar |
| `worldbank` | economic |
| `fiscaldata` | economic |
| `bls` | economic |
| `frankfurter` | forex |
| `binance` | chart, crypto |
| `kraken` | chart, crypto |
| `finra` | fundamentals |
| `defillama` | crypto |
| `gdelt` | corporate, crypto, forex |
| `cftc` | futures |
| `nasdaq` | calendar |
| `wikipedia` | indices |
| `congresstrades` | filings |
| `edgar` | corporate, discovery, filings |
| `local_market_calendar` | calendar |
| `local_exchange` | discovery |
```

## Providers factory (shared connections)

For non-equity asset classes, use the `Providers` factory to create domain handles that share the same provider connections and configuration:

```rust no_run feature=full
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::FOREX, [Provider::AlphaVantage])
        .route(Capability::ECONOMIC, [Provider::Fred])
        .route(Capability::CRYPTO, [Provider::CoinGecko])
        .fetch(Fetch::Sequential)
        .build()
        .await?;

    // All handles share the same provider connections
    let aapl  = providers.ticker("AAPL").logo().build().await?;   // → Ticker
    let pair  = providers.forex("USD", "EUR");                    // → ForexPair
    let btc   = providers.crypto("bitcoin");                      // → CryptoCoin
    let gdp   = providers.economic("REAL_GDP");                   // → EconomicIndicator
    let spy   = providers.index("SPY");                           // → Index
    let cl    = providers.futures("CL=F");                        // → FuturesContract
    let wheat = providers.commodity("WHEAT");                     // → Commodity
    let sec   = providers.filings("AAPL");                        // → Filings
    Ok(())
}
```

Five handles are market-wide, so their factories take no argument. All five
factories are always available, and Yahoo serves movers keylessly from its
screeners. `economic_catalog()` returns data only with `fred` (series search and browsing) or `fiscaldata` (Treasury auctions) enabled:

```rust,ignore
let disco = providers.discovery();   // → Discovery: symbol search, reference data, screeners
let cal   = providers.calendar();    // → MarketCalendar: earnings/IPO/dividend/split/economic calendars
let mkt   = providers.market();      // → Market: sector performance, movers
let snap  = providers.snapshot();    // → Snapshot: cross-market watchlist snapshots
let cat   = providers.economic_catalog(); // → EconomicCatalog: find macro series, Treasury auctions (needs fred/fiscaldata)
```

### Domain handle methods

| Handle | Method | Returns |
|--------|--------|---------|
| `ForexPair` | `.quote()` · `.chart(interval, range)` · `.history(range)` | `ForexQuote` · `Chart` |
| `CryptoCoin` | `.quote(vs_currency)` · `.chart(vs_currency, interval, range)` · `.history(vs_currency, range)` · `.tvl()` · `.tvl_history()` | `CryptoQuote` · `Chart` · `ProtocolTvl` · `Vec<TvlPoint>` |
| `EconomicIndicator` | `.series()` · `.as_of(date)` | `EconomicSeries` |
| `EconomicCatalog` | `.search(query, limit)` · `.categories(parent_id)` · `.releases()` · `.treasury_auctions(query)` · `.upcoming_auctions()` | `Vec<EconomicSeriesMatch>` · `Vec<EconomicCategory>` · `Vec<EconomicRelease>` · `Vec<TreasuryAuction>` · `Vec<UpcomingAuction>` |
| `Index` | `.quote()` · `.chart(interval, range)` · `.history(range)` · `.constituents()` · `.constituent_changes()` | `IndexQuote` · `Chart` · `Vec<IndexConstituent>` · `Vec<IndexConstituentChange>` |
| `FuturesContract` | `.quote()` · `.chart(interval, range)` · `.history(range)` · `.commitments_of_traders(range)` | `FuturesQuote` · `Chart` · `CommitmentsOfTraders` |
| `Commodity` | `.quote()` · `.chart(interval, range)` · `.history(range)` | `CommodityQuote` · `Chart` |
| `Filings` | `.get()` · `.search(query, filters)` · `.search_all(query, filters)` · `.insider_trades(limit)` · `.institutional_holdings()` · `.sections(accession, form)` · `.risk_factors()` · `.congressional_trades()` · `.fails_to_deliver()` | `ProviderFilings` · `Vec<FilingSearchHit>` · `Vec<InsiderTrade>` · `Vec<InstitutionalHolding>` · `Vec<FilingSection>` · `Vec<RiskFactor>` · `Vec<CongressionalTrade>` · `Vec<FailToDeliver>` |
| `Discovery` | `.search(query, limit)` · `.details(symbol)` · `.exchanges()` · `.listing_status(status)` · `.screener(criteria)` | `Vec<SymbolMatch>` · `SymbolDetails` · `Vec<ExchangeInfo>` · `Vec<SymbolMatch>` · `ScreenResults` |
| `MarketCalendar` | `.earnings(from, to)` · `.ipos(..)` · `.dividends(..)` · `.splits(..)` · `.economic(..)` · `.holidays()` · `.market_status()` | `Vec<MarketCalendarEntry>` |
| `Market` | `.sector_performance()` · `.sector_performance_history(limit)` · `.sector_pe()` · `.industry_pe()` · `.gainers()` · `.losers()` · `.most_active()` | `Vec<SectorPerformance>` · `Vec<SectorPerformanceHistory>` · `Vec<SectorPe>` · `Vec<IndustryPe>` · `Vec<MoverQuote>` |
| `Snapshot` | `.get(symbols)` | `Vec<MarketSnapshot>` |

`Snapshot::get` takes provider-spelled symbols from any market in one list
(`"AAPL"`, `"X:BTCUSD"`, `"I:SPX"`, `"C:EURUSD"`, `"O:NCLH221014C00005000"`) and
answers them in a single request, which costs one rate-limit unit where
separate calls would cost one per asset class. Symbols the provider cannot resolve come back as rows with `error` set,
so the result stays aligned with the request. Massive (max 250 symbols) is
currently the only provider whose snapshot endpoint spans markets.

All chart-capable handles route through `Capability::CHART` (Yahoo by default) and cache per `(symbol, interval, range)` when `.cache(ttl)` is set. `history(range)` is sugar for `chart(range.default_interval(), range)`. The handle's identifier is passed to the chart route as-is, so it must be a chart-route symbol (e.g. `^GSPC`, `NQ=F`, `GC=F`); `CryptoCoin` builds `"{ID}-{VS}"` (e.g. `"BTC-USD"`), which resolves on Yahoo only for ticker-style ids.

### Technical indicators & risk on domain handles

With the `indicators` / `risk` features, every chart-capable handle also exposes the same analytics as `Ticker`, computed over its cached chart:

| Method | Feature | Returns |
|--------|---------|---------|
| `.indicators(interval, range)` | `indicators` | `IndicatorsSummary` |
| `.indicator(Indicator, interval, range)` | `indicators` | `IndicatorResult` |
| `.risk(interval, range)` | `risk` | `RiskSummary` |

`CryptoCoin` takes a leading `vs_currency` argument on all three (e.g. `coin.indicator(Indicator::rsi(14), "USD", interval, range)`), matching its `chart()`.

`risk()` annualizes with the handle's asset-class trading calendar: 252 days of 6.5 hours for indices, 252 days of 23 hours for futures and commodities, ~260 for forex, 365 for crypto (24/7). Intraday intervals scale by session length, so Sharpe/Sortino/Calmar are correct across asset classes and intervals. `beta` is always `None` on domain handles (no benchmark is fetched).

## Tickers and providers

[`Tickers`](../tickers.md) supports the same multi-provider configuration as `Ticker`. Routing is configured through `Providers::builder()` and passed to `Tickers` via `providers.tickers()`:

```rust no_run feature=massive
use finance_query::{Capability, Fetch, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Massive, Provider::Yahoo])
        .fetch(Fetch::Sequential)
        .build()
        .await?;
    let tickers = providers.tickers(["AAPL", "NVDA"]).build().await?;
    Ok(())
}
```

!!! note "Spark is Yahoo-only"
    `sparks()` is dispatched under the `CHART` capability, and Yahoo is the only built-in provider with a batch spark endpoint. Keep Yahoo in the `CHART` route if you call `sparks()`.

Yahoo spells a preferred share with a dash and an uppercase `P` (`T-PC`, `ABR-PD`). A symbol with a lowercase `p` between an uppercase root and an optional uppercase series (`TpC`, `ABRpD`, `ABRp`) is sent to Yahoo as `T-PC`, `ABR-PD` or `ABR-P`, and its quotes, sparks, charts, options chains, financial statements and stream updates keep the spelling you passed.

## Provider pages

| Provider | Documentation |
|----------|--------------|
| Massive | [Massive](massive.md) |
| FMP | [Financial Modeling Prep](fmp.md) |
| Alpha Vantage | [Alpha Vantage](alphavantage.md) |
| CoinGecko | [Crypto (CoinGecko)](coingecko.md) |
| FRED | [FRED & Treasury](fred.md) |
| World Bank | [World Bank Open Data](worldbank.md) |
| US Treasury FiscalData | [US Treasury FiscalData](fiscaldata.md) |
| BLS | [BLS (Bureau of Labor Statistics)](bls.md) |
| Frankfurter | [Frankfurter (ECB reference rates)](frankfurter.md) |
| Binance | [Binance (public market data)](binance.md) |
| Kraken | [Kraken (public market data)](kraken.md) |
| FINRA | [FINRA (short sale volume)](finra.md) |
| OpenFIGI | [OpenFIGI (identifier mapping)](openfigi.md) |
| DefiLlama | [DefiLlama (DeFi TVL)](defillama.md) |
| GDELT DOC 2.0 | [GDELT (global news)](gdelt.md) |
| CFTC | [CFTC (Commitments of Traders)](cftc.md) |
| House PTR | [House PTR (congressional trades)](housetrades.md) |
| Senate PTR | [Senate PTR (congressional trades)](senatetrades.md) |
| Nasdaq | [Nasdaq (market calendars)](nasdaq.md) |
| Wikipedia | [Wikipedia (index constituents)](wikipedia.md) |
| SEC EDGAR | [EDGAR SEC Filings](edgar.md) |
